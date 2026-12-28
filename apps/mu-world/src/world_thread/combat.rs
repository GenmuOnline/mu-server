//! Keeps each player's combat values in step with what they wear and the supports on them.

use std::time::{Duration, Instant};

use game::recovery::Amount;
use game::skills::SkillKey;
use game::{CombatAttributes, PlayerId};
use protocol::Packet;
use protocol::profiles::WriteError;

use super::attack::Loaded;
use super::movement::Movement;
use super::{Client, Deliveries, PlayerCombat, PlayerPosition, Simulation};
use crate::wear::WeaponItems;

/// What a confirmed change of equipment means for the player and for those who see them.
pub struct EquipmentChange {
    pub equipment: [u8; 17],
    pub changes: Vec<[u8; 7]>,
    pub attributes: CombatAttributes,
    /// Key and level of each skill the worn items give.
    pub skills: Vec<(SkillKey, u8)>,
}

/// A blow once the supports took their share.
#[derive(Clone, Copy)]
pub(super) struct Softened {
    pub(super) amount: u32,
    /// The mana left, absent when nothing could have charged it.
    pub(super) mana: Option<Amount>,
}

/// What the world kept of a player who is coming back.
pub struct Reentry {
    pub position: PlayerPosition,
    /// Absent for a player who entered without a character session.
    pub combat: Option<PlayerCombat>,
}

impl Simulation {
    pub(super) fn change_equipment(&mut self, player: PlayerId, change: EquipmentChange) {
        // The session may have calculated them before a level or a spent point reached it.
        let (attributes, items) = self.current_gear(player).unwrap_or((change.attributes, [None; 2]));
        self.set_weapon_items(player, items);
        self.refit_player(player, attributes);
        self.wear_skills(player, &change.skills);
        self.show_equipment(player, change.equipment, change.changes);
    }

    fn wear_skills(&mut self, player: PlayerId, worn: &[(SkillKey, u8)]) {
        let Some(client) = self.clients.get_mut(&player) else {
            return;
        };
        let Some(combat) = client.combat.as_mut() else {
            return;
        };
        match combat.wear_skills(worn) {
            Ok(packets) => {
                if let Some(connection) = client.connection() {
                    let _ = connection.outbox.push_all(packets);
                }
            }
            Err(error) => tracing::warn!(%error, "cannot send the new skills"),
        }
    }

    /// Applies the change at once, and returns the loaded equipment for the shots already paid.
    pub(super) fn empty_hand(&mut self, player: PlayerId, change: EquipmentChange) -> Option<Loaded> {
        let armed = self.combat_of(player).map(Loaded::worn);
        self.change_equipment(player, change);
        let armed = armed?.with_revision(self.combat_of(player)?.revision());
        for queued in self.pending.get_mut(&player).into_iter().flatten() {
            if let Movement::Attack(queued) = queued {
                queued.keep(armed);
            }
        }
        Some(armed)
    }

    pub(super) fn combat_of(&self, player: PlayerId) -> Option<&PlayerCombat> {
        self.clients.get(&player)?.combat.as_ref()
    }

    pub(super) fn set_weapon_items(&mut self, player: PlayerId, items: WeaponItems) {
        if let Some(combat) = self.clients.get_mut(&player).and_then(Client::combat_mut) {
            combat.set_weapon_items(items);
        }
    }

    /// A detached player is refitted too, so that the return shows the current values.
    pub(super) fn refit_player(&mut self, player: PlayerId, attributes: CombatAttributes) {
        let Some(combat) = self.combat_of(player) else {
            return;
        };
        let speed = combat.attributes().attack_interval_speed;
        let oldest = self.pending.get(&player).and_then(|queue| {
            queue.iter().find_map(|movement| match movement {
                Movement::Attack(swing) => Some(swing.received),
                Movement::Cast(queued) => Some(queued.received),
                Movement::Area(queued) => Some(queued.received),
                _ => None,
            })
        });
        self.attacks.before_refit(player, speed, oldest);
        self.apply_refit(player, attributes);
    }

    pub(super) fn refit_after_weapon_wear(&mut self, player: PlayerId, attributes: CombatAttributes) {
        let Some(combat) = self.combat_of(player) else {
            return;
        };
        let revision = combat.revision();
        self.attacks
            .before_weapon_wear(player, combat.attributes().attack_interval_speed);
        self.apply_refit(player, attributes);
        if let Some(worn) = self.combat_of(player).map(Loaded::worn) {
            self.attacks.wear_loaded(player, revision, worn);
        }
    }

    fn apply_refit(&mut self, player: PlayerId, attributes: CombatAttributes) {
        let Some(combat) = self.clients.get_mut(&player).and_then(Client::combat_mut) else {
            return;
        };
        self.attacks.retime(player, &attributes, Instant::now());
        let packets = combat.refit(attributes);
        self.send_values(player, packets);
    }

    /// Follows the supports the world has on the player now.
    pub(super) fn refresh_aid(&mut self, player: PlayerId) {
        let Some(aid) = self.world.buffs(player).cloned() else {
            return;
        };
        let Some(combat) = self.clients.get_mut(&player).and_then(|client| client.combat.as_mut()) else {
            return;
        };
        let packets = combat.take_aid(aid);
        self.send_values(player, packets);
    }

    /// Ends the supports that are over at `now`.
    pub(super) fn expire_aid(&mut self, now: Duration) {
        let players: Vec<_> = self.clients.keys().copied().collect();
        for player in players {
            let ended = self.world.expire_buffs(player, now);
            if ended.is_empty() {
                continue;
            }
            self.refresh_aid(player);
            self.tell_aid_ended(player, ended);
        }
    }

    // The end of the effect is told after the values it leaves.
    fn tell_aid_ended(&mut self, player: PlayerId, ended: Vec<SkillKey>) {
        let Some(client) = self.clients.get_mut(&player) else {
            return;
        };
        let mut concealed = Vec::new();
        let mut ordinary = ended;
        ordinary.retain(|skill| {
            let Some(cast) = client.concealed_aid.remove(skill) else {
                return true;
            };
            concealed.push((skill.clone(), cast));
            false
        });
        let mut deliveries = Deliveries::new(
            &self.clients,
            &self.ground_items,
            self.limits.text_encoding,
            self.skills(),
        );
        if !ordinary.is_empty() {
            deliveries.aid_ended(&self.world, player, &ordinary);
        }
        for (skill, (caster, outbox)) in concealed {
            if self.sees(caster, player)
                && self
                    .clients
                    .get(&caster)
                    .and_then(super::Client::connection)
                    .is_some_and(|active| active.outbox.same_connection(&outbox))
            {
                deliveries.aid_ended_to(player, caster, &[skill]);
            }
        }
    }

    /// What a blow takes through the supports; nothing is paid until it lands.
    pub(super) fn soften(&self, player: PlayerId, amount: u32) -> Softened {
        let through = self.combat_of(player).zip(self.world.buffs(player));
        match through.map(|(combat, buffs)| buffs.soften(amount, combat.vitals().mana)) {
            Some((amount, mana)) => Softened {
                amount,
                mana: Some(mana),
            },
            None => Softened { amount, mana: None },
        }
    }

    pub(super) fn send_values(&self, player: PlayerId, packets: Result<Vec<Packet>, WriteError>) {
        match packets {
            Ok(packets) => {
                if let Some(connection) = self.clients.get(&player).and_then(super::Client::connection) {
                    let _ = connection.outbox.push_all(packets);
                }
            }
            Err(error) => tracing::warn!(%error, "cannot send the new combat values"),
        }
    }
}
