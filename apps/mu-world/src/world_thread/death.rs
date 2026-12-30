//! Kills and brings back characters. Monster and player attacks reach it through `damage_player`.

use std::time::{Duration, Instant};

use game::{DeathRules, Location, PlayerId};
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{ItemRemoved, Life, ObjectDied, Respawn, ZenBalance};
use storage::{CharacterCondition, DeathSave};

use super::combat::Softened;
use super::{Attachment, Client, PlayerPosition, Simulation, ToWorld};
use crate::combat::resource_word;
use crate::death::{DeathCause, DeathFacts, DeathHandle, DeathInbox};
use crate::profile::direction_byte;

#[cfg(test)]
mod tests;

const CURRENT_LIFE: u8 = 0xff;

/// What one hit did to a player, so that the attacker announces only the hits it must.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageOutcome {
    /// Unknown, already fallen, leaving or without combat values.
    Ignored,
    /// Still alive; the life packet is the caller's to send.
    Hurt { life: u16 },
    /// Fallen; the death was already announced.
    Killed,
}

/// The life change already applied, before any messages from the blow.
pub(super) struct AppliedHit {
    killed: bool,
    paid: Result<Vec<Packet>, WriteError>,
}

/// The death of a player who has not come back yet.
#[derive(Clone, Copy)]
pub(super) struct Fallen {
    respawn_at: Duration,
    pub(super) destination: PlayerPosition,
}

impl Simulation {
    pub(super) fn handle_death_message(&mut self, message: ToWorld) {
        match message {
            ToWorld::ZenChanged { player, zen } => self.show_zen(player, zen),
            ToWorld::ItemLost { player, slot } => self.show_item_lost(player, slot),
            ToWorld::DeathDropUnconfirmed { player } => {
                if let Some(connection) = self.clients.get(&player).and_then(Client::connection) {
                    connection.outbox.close();
                }
            }
            ToWorld::ChooseDeathItem { player, serial, reply } => {
                let choice = self
                    .clients
                    .get(&player)
                    .and_then(|client| client.death.as_ref())
                    .and_then(|death| death.inbox.item_choice(serial));
                let decision = if choice == Some(None) {
                    self.choose_death_item(player, serial)
                } else {
                    Some(choice.flatten())
                };
                let _ = reply.send(decision);
            }
            ToWorld::Damage {
                player,
                amount,
                cause,
                outcome,
            } => {
                let _ = outcome.send(self.damage_player(player, amount, cause));
            }
            _ => {}
        }
    }

    pub(super) fn is_dead(&self, player: PlayerId) -> bool {
        self.clients.get(&player).is_some_and(|client| client.fallen.is_some())
    }

    /// The only place that lowers life, so that no hit is taken twice.
    pub(super) fn damage_player(&mut self, player: PlayerId, amount: u32, cause: DeathCause) -> DamageOutcome {
        let softened = self.soften(player, amount);
        self.damage_softened(player, softened, cause)
    }

    /// For a blow already softened, so that what was shown is what is taken.
    pub(super) fn damage_softened(&mut self, player: PlayerId, blow: Softened, cause: DeathCause) -> DamageOutcome {
        match self.apply_softened(player, blow) {
            Some(applied) => self.confirm_hit(player, applied, cause),
            None => DamageOutcome::Ignored,
        }
    }

    pub(super) fn apply_softened(&mut self, player: PlayerId, blow: Softened) -> Option<AppliedHit> {
        let client = self.clients.get_mut(&player)?;
        if matches!(client.attachment, Attachment::Leaving(_)) || client.fallen.is_some() || client.death.is_none() {
            return None;
        }
        let combat = client.combat.as_mut()?;
        let paid = blow.mana.map_or_else(|| Ok(Vec::new()), |mana| combat.keep_mana(mana));
        let killed = combat.damage(blow.amount);
        Some(AppliedHit { killed, paid })
    }

    pub(super) fn confirm_hit(&mut self, player: PlayerId, applied: AppliedHit, cause: DeathCause) -> DamageOutcome {
        self.send_values(player, applied.paid);
        if applied.killed {
            self.kill(player, cause);
            return DamageOutcome::Killed;
        }
        let Some(combat) = self.combat_of(player) else {
            return DamageOutcome::Ignored;
        };
        DamageOutcome::Hurt {
            life: resource_word(combat.life()),
        }
    }

    fn kill(&mut self, player: PlayerId, cause: DeathCause) {
        let Some(position) = self.position(player) else {
            return;
        };
        let Some(death) = self.clients.get(&player).and_then(|client| client.death.clone()) else {
            return;
        };
        let cause = self.classify_death(player, cause);
        let rank_at_death = death.reputation();
        let destination = self.respawn_destination(position, &death.rules);
        self.next_death += 1;
        let serial = self.next_death;
        let Some(client) = self.clients.get_mut(&player) else {
            return;
        };
        self.world.set_fallen(player, true);
        client.fallen = Some(Fallen {
            respawn_at: death.rules.respawn_at(self.now),
            destination,
        });
        // Taken here, on the live values and behind the fallen mark, so it happens once per death.
        if cause == DeathCause::Monster
            && let Some(combat) = client.combat.as_mut()
        {
            combat.lose_experience(|experience| death.experience_after_death(experience, rank_at_death));
        }
        death.inbox.mark_dead();
        let mut facts = DeathFacts {
            serial,
            cause,
            rank_at_death: Some(rank_at_death),
            map: position.map,
            cell: position.cell,
            save: self.save_death(player, death.level()),
            level: death.level(),
            item: None,
        };
        self.cancel_trade(player);
        self.prepare_death_item(player, &mut facts, &death);
        self.record_player_kill(cause, rank_at_death, death.level());
        self.close_windows(player);
        self.stop_reserved_walk(player);
        death.inbox.push(facts);
        self.announce_death(player);
        if let Some(client) = self.clients.get_mut(&player) {
            client.concealed_aid.clear();
        }
        // The world dropped the supports of the fallen.
        self.refresh_aid(player);
        self.retire_summon(player);
    }

    fn save_death(&self, player: PlayerId, level: u16) -> Option<DeathSave> {
        let (position, condition) = self.fallen_snapshot(player)?;
        let stat_points = self.gear.get(&player).and_then(|gear| gear.inventory.live.unsaved());
        Some(DeathSave {
            position: position.stored(),
            condition,
            level,
            stat_points,
        })
    }

    pub(super) fn fallen_snapshot(&self, player: PlayerId) -> Option<(PlayerPosition, CharacterCondition)> {
        let client = self.clients.get(&player)?;
        Some((client.fallen?.destination, client.combat.as_ref()?.respawn_condition()))
    }

    fn prepare_death_item(&mut self, player: PlayerId, facts: &mut DeathFacts, death: &DeathHandle) {
        let rank = facts.rank_at_death.unwrap_or_else(|| death.reputation());
        match facts.cause {
            DeathCause::Monster if death.rules.penalty(rank).item_drop.is_none() => return,
            DeathCause::Monster => {}
            DeathCause::Player(killer) | DeathCause::Retaliation(killer) => {
                let Some(killer) = self.clients.get(&killer).and_then(|client| client.death.as_ref()) else {
                    return;
                };
                if !self.world.pvp_enabled() {
                    return;
                }
                let Some(drop) = death
                    .rules
                    .roll_pvp_item(facts.map, rank, killer.reputation(), &mut self.dice)
                else {
                    return;
                };
                let Some(gear) = self.gear.get(&player) else {
                    return;
                };
                if !death.inbox.capture_pvp_item_choice(facts.serial, drop, &gear.inventory) {
                    return;
                }
            }
        }
        self.capture_death_item(player, facts, &death.inbox);
    }

    fn capture_death_item(&mut self, player: PlayerId, facts: &mut DeathFacts, inbox: &DeathInbox) {
        if facts.cause == DeathCause::Monster {
            inbox.defer_item_choice(facts.serial, facts.rank_at_death.unwrap_or(game::Reputation::Commoner));
        }
        if let Some(item) = self.choose_death_item(player, facts.serial) {
            facts.item = item;
        }
    }

    fn choose_death_item(&mut self, player: PlayerId, serial: u64) -> Option<Option<storage::ItemId>> {
        let death = self.clients.get(&player)?.death.as_ref()?;
        let Some(gear) = self.gear.get(&player) else {
            death.inbox.item_settled(serial);
            return Some(None);
        };
        death.choose_item(serial, &gear.inventory, &mut self.dice)
    }

    fn close_windows(&mut self, player: PlayerId) {
        let vault = self.has_open_vault(player);
        self.clear_npc_interaction(player);
        if vault
            && let Ok(response) = Packet::short(0x82, &[])
            && let Some(connection) = self.clients.get(&player).and_then(Client::connection)
        {
            let _ = connection.outbox.push_all(vec![response]);
        }
    }

    /// What the fallen player's own client is told, also when it returns.
    pub(super) fn show_own_death(&self, player: PlayerId) {
        let Some(client) = self.clients.get(&player) else {
            return;
        };
        let Some(connection) = client.connection() else {
            return;
        };
        let died = ObjectDied {
            key: client.index.number(),
        }
        .write();
        let life = Life {
            slot: CURRENT_LIFE,
            amount: 0,
        }
        .write();
        if let (Ok(died), Ok(life)) = (died, life) {
            let _ = connection.outbox.push_all(vec![died, life]);
        }
    }

    fn announce_death(&self, player: PlayerId) {
        let Some(client) = self.clients.get(&player) else {
            return;
        };
        let key = client.index.number();
        let died = match (ObjectDied { key }).write() {
            Ok(died) => died,
            Err(error) => {
                tracing::warn!(%error, "cannot announce a death");
                return;
            }
        };
        for observer in self.world.player_observers(player) {
            if let Some(connection) = self.clients.get(&observer).and_then(Client::connection) {
                let _ = connection.outbox.push_all(vec![died.clone()]);
            }
        }
        self.show_own_death(player);
    }

    pub(super) fn respawn_due(&mut self) {
        let due: Vec<_> = self
            .clients
            .iter()
            .filter(|(_, client)| client.fallen.is_some_and(|fallen| self.now >= fallen.respawn_at))
            .map(|(&player, _)| player)
            .collect();
        for player in due {
            self.respawn(player);
        }
    }

    /// Brings the player back with full life and mana, or leaves them fallen to try again.
    fn respawn(&mut self, player: PlayerId) {
        let Some(death) = self.clients.get(&player).and_then(|client| client.death.as_ref()) else {
            return;
        };
        // The client overwrites its balance with this one, so a busy inventory is waited out.
        if let Some(zen) = (death.carried_zen)() {
            self.stand_up(player, Some(zen));
        }
    }

    /// Without a balance nothing is sent: the client is leaving and only its saved position matters.
    pub(super) fn stand_up(&mut self, player: PlayerId, zen: Option<u32>) {
        let Some((death, fallen, mut combat)) = self.fallen_player(player) else {
            return;
        };
        let at = fallen.destination;
        let destination = Location {
            map: at.map,
            cell: at.cell,
            facing: at.facing,
        };
        combat.revive();
        let mut facts = Vec::new();
        if let Err(problem) = self.world.relocate(player, destination, &mut facts) {
            tracing::error!(?player, %problem, "cannot bring a player back");
            return;
        }
        self.world.set_fallen(player, false);
        if let Some(zen) = zen {
            self.clear_respawned_aggression(player);
            self.send_respawn(player, respawn_packet(destination, &combat, zen));
        }
        if let Some(client) = self.clients.get_mut(&player) {
            client.combat = Some(combat);
            client.fallen = None;
            if let Attachment::Online(connection) = &mut client.attachment {
                connection.renewed = Instant::now();
            }
        }
        death.inbox.revived();
        self.send_facts(facts, None);
    }

    pub(super) fn show_zen(&self, player: PlayerId, zen: u32) {
        let connection = self.clients.get(&player).and_then(Client::connection);
        if let (Ok(packet), Some(connection)) = ((ZenBalance { zen }).write(), connection) {
            let _ = connection.outbox.push_all(vec![packet]);
        }
    }

    pub(super) fn show_item_lost(&self, player: PlayerId, slot: u8) {
        let connection = self.clients.get(&player).and_then(Client::connection);
        if let (Ok(packet), Some(connection)) = ((ItemRemoved { slot, flag: 1 }).write(), connection) {
            let _ = connection.outbox.push_all(vec![packet]);
        }
    }

    fn send_respawn(&self, player: PlayerId, packet: Result<Packet, WriteError>) {
        match (packet, self.clients.get(&player).and_then(Client::connection)) {
            (Ok(packet), Some(connection)) => {
                let _ = connection.outbox.push_all(vec![packet]);
            }
            (Err(error), _) => tracing::warn!(%error, "cannot send a respawn"),
            (Ok(_), None) => {}
        }
    }

    fn fallen_player(&self, player: PlayerId) -> Option<(DeathHandle, Fallen, super::PlayerCombat)> {
        let client = self.clients.get(&player)?;
        Some((client.death.clone()?, client.fallen?, client.combat.clone()?))
    }

    fn respawn_destination(&mut self, mut position: PlayerPosition, rules: &DeathRules) -> PlayerPosition {
        if let Some(terrain) = self.world.terrain(position.map) {
            position.cell = rules.respawn_cell(position.map, terrain, position.cell, &mut self.respawn_dice);
        }
        position
    }
}

fn respawn_packet(destination: Location, combat: &super::PlayerCombat, zen: u32) -> Result<Packet, WriteError> {
    let experience = combat.experience().unwrap_or_default();
    Respawn {
        x: destination.cell.x,
        y: destination.cell.y,
        map: destination.map.0,
        facing: direction_byte(destination.facing),
        life: resource_word(combat.life()),
        mana: resource_word(combat.mana()),
        ability_points: crate::combat::ag_word(combat.ag()),
        experience: u32::try_from(experience).unwrap_or(u32::MAX),
        zen,
    }
    .write()
}
