//! What the world knows before an item is spent, and what a potion does once it was.

use game::recovery::{Amount, FullResources, Potion};
use game::skills::{SkillBook, SkillPlace};
use game::{PlayerId, Target};
use protocol::Packet;
use tokio::sync::oneshot;

use super::{Attachment, Client, NpcInteraction, Simulation, ToWorld, WorldGone, WorldHandle, reply_if_present};
use crate::combat::resource_word;
use crate::profile::skills::SkillPacketError;

/// Whether a character can spend an item now.
#[derive(Debug, Clone, Copy)]
pub struct Readiness {
    pub alive: bool,
    /// A trade or the vault holds the inventory; an open shop does not.
    pub busy: bool,
    /// Life in wire units, which a refusal repeats to the client.
    pub life: u16,
    pub full: FullResources,
}

pub enum ConsumeRequest {
    Ready {
        player: PlayerId,
        player_index: u16,
        reply: oneshot::Sender<Readiness>,
    },
    /// The opponent a shot names, asked before its ammunition is spent.
    Sight {
        player: PlayerId,
        number: u16,
        reply: oneshot::Sender<Target>,
    },
    /// The unit is already gone from storage; `item` tells the client so.
    Drink {
        player: PlayerId,
        potion: Potion,
        level: u16,
        item: Packet,
    },
    /// What the character already knows, asked before a scroll or an orb is spent.
    Book {
        player: PlayerId,
        reply: oneshot::Sender<SkillBook>,
    },
    /// The item is gone and the skill saved; answers whether the place could be listed.
    Learn {
        player: PlayerId,
        place: SkillPlace,
        item: Packet,
        reply: oneshot::Sender<bool>,
    },
    /// The saved skills again, for a list that no longer matched them; answers whether they were installed.
    Relist {
        player: PlayerId,
        saved: Vec<SkillPlace>,
        item: Option<Packet>,
        reply: oneshot::Sender<bool>,
    },
}

impl WorldHandle {
    pub(crate) fn consume(&self, request: ConsumeRequest) -> Result<(), WorldGone> {
        self.send(ToWorld::Consume(request))
    }

    /// Nothing for a connection that is no longer the player's.
    pub(crate) async fn readiness(&self, player: PlayerId, player_index: u16) -> Option<Readiness> {
        let (reply, answered) = oneshot::channel();
        let request = ConsumeRequest::Ready {
            player,
            player_index,
            reply,
        };
        self.consume(request).ok()?;
        answered.await.ok()
    }

    pub(crate) async fn skill_book(&self, player: PlayerId) -> Option<SkillBook> {
        let (reply, answered) = oneshot::channel();
        self.consume(ConsumeRequest::Book { player, reply }).ok()?;
        answered.await.ok()
    }

    /// Nothing when the world is gone; `false` asks for the saved list again.
    pub(crate) async fn learn(&self, player: PlayerId, place: SkillPlace, item: Packet) -> Option<bool> {
        let (reply, answered) = oneshot::channel();
        let request = ConsumeRequest::Learn {
            player,
            place,
            item,
            reply,
        };
        self.consume(request).ok()?;
        answered.await.ok()
    }

    /// Nothing when the world is gone; `false` when no character was there to take the list.
    pub(crate) async fn relist(&self, player: PlayerId, saved: Vec<SkillPlace>, item: Option<Packet>) -> Option<bool> {
        let (reply, answered) = oneshot::channel();
        let request = ConsumeRequest::Relist {
            player,
            saved,
            item,
            reply,
        };
        self.consume(request).ok()?;
        answered.await.ok()
    }

    /// Binds a living opponent the player can see.
    pub(crate) async fn sight(&self, player: PlayerId, number: u16) -> Option<Target> {
        let (reply, answered) = oneshot::channel();
        let request = ConsumeRequest::Sight { player, number, reply };
        self.consume(request).ok()?;
        answered.await.ok()
    }
}

impl Simulation {
    pub(super) fn handle_consume(&mut self, request: ConsumeRequest) {
        match request {
            ConsumeRequest::Ready {
                player,
                player_index,
                reply,
            } => reply_if_present(reply, self.readiness(player, player_index)),
            ConsumeRequest::Sight { player, number, reply } => {
                let target = match self.world.target_at(player, number) {
                    sighted @ Some(Target::Player(_) | Target::Summon(_)) => sighted,
                    Some(Target::Monster(_)) => self.world.living_monster_in_view(player, number).map(Target::Monster),
                    None => None,
                };
                reply_if_present(reply, target);
            }
            ConsumeRequest::Drink {
                player,
                potion,
                level,
                item,
            } => self.drink(player, (potion, level), item),
            ConsumeRequest::Book { player, reply } => {
                let combat = self.clients.get(&player).and_then(|client| client.combat.as_ref());
                if let Some(combat) = combat {
                    reply_if_present(reply, Some(combat.skill_book()));
                }
            }
            ConsumeRequest::Learn {
                player,
                place,
                item,
                reply,
            } => reply_if_present(reply, Some(self.learn(player, place, item))),
            ConsumeRequest::Relist {
                player,
                saved,
                item,
                reply,
            } => reply_if_present(reply, Some(self.relist(player, saved, item))),
        }
    }

    fn readiness(&self, player: PlayerId, index: u16) -> Option<Readiness> {
        let client = self.clients.get(&player)?;
        let Attachment::Online(connection) = &client.attachment else {
            return None;
        };
        let combat = client.combat.as_ref()?;
        if connection.index != index {
            return None;
        }
        let vault = connection.vault_selecting
            || matches!(
                connection.interaction,
                Some(NpcInteraction::VaultOpening { .. } | NpcInteraction::VaultOpen(_))
            );
        let vitals = combat.vitals();
        let attributes = combat.attributes();
        Some(Readiness {
            alive: combat.life() > 0.0,
            busy: vault || self.trades.participants(player).is_some(),
            life: resource_word(combat.life()),
            full: FullResources::from_vitals(
                vitals,
                Amount::from_single(attributes.max_health),
                Amount::from_single(attributes.max_mana),
            ),
        })
    }

    /// A character who died meanwhile still loses the unit but gets nothing from it.
    fn drink(&mut self, player: PlayerId, (potion, level): (Potion, u16), item: Packet) {
        let Some(client) = self.clients.get_mut(&player) else {
            return;
        };
        let restored = client.combat.as_mut().map(|combat| combat.drink(potion, level));
        let mut packets = match restored {
            Some(Ok(packets)) => packets,
            Some(Err(error)) => {
                tracing::warn!(%error, "cannot tell what the potion restored");
                Vec::new()
            }
            None => Vec::new(),
        };
        packets.push(item);
        if let Some(connection) = client.connection() {
            let _ = connection.outbox.push_all(packets);
        }
    }

    /// A detached player learns too, and hears the list on return.
    fn learn(&mut self, player: PlayerId, place: SkillPlace, item: Packet) -> bool {
        let Some(client) = self.clients.get_mut(&player) else {
            return false;
        };
        let added = client.combat.as_mut().and_then(|combat| combat.learned(place));
        let Some(added) = added else {
            return false;
        };
        send_skills(client, added, item);
        true
    }

    fn relist(&mut self, player: PlayerId, saved: Vec<SkillPlace>, item: Option<Packet>) -> bool {
        let Some(client) = self.clients.get_mut(&player) else {
            return false;
        };
        let Some(combat) = client.combat.as_mut() else {
            return false;
        };
        let changed = combat.reload_skills(saved);
        let list = combat.skill_list();
        match item {
            Some(item) => send_skills(client, list, item),
            // A detached player hears the whole list on return.
            None if changed => send_list(client, list),
            None => {}
        }
        true
    }

    /// Detached players recover too: they are still in the world.
    pub(super) fn recover_players(&mut self) {
        let world = &self.world;
        for (&player, client) in &mut self.clients {
            recover(client, self.now, world.is_in_a_safe_zone(player), |index| {
                world.summon_level_at(index)
            });
        }
    }
}

/// The skills first: the item's packet is what frees the client's inventory.
fn send_skills(client: &mut Client, skills: Result<Packet, SkillPacketError>, item: Packet) {
    let packets = match skills {
        Ok(skills) => vec![skills, item],
        Err(error) => {
            tracing::warn!(%error, "cannot tell what was learned");
            vec![item]
        }
    };
    if let Some(connection) = client.connection() {
        let _ = connection.outbox.push_all(packets);
    }
}

fn send_list(client: &mut Client, skills: Result<Packet, SkillPacketError>) {
    match skills {
        Ok(skills) => {
            if let Some(connection) = client.connection() {
                let _ = connection.outbox.push_all(vec![skills]);
            }
        }
        Err(error) => tracing::warn!(%error, "cannot show the saved skills"),
    }
}

fn recover(client: &mut Client, now: std::time::Duration, safe_zone: bool, summon_level: impl Fn(u16) -> Option<u16>) {
    let Some(combat) = client.combat.as_mut() else {
        return;
    };
    match combat.advance_with_summons(now, safe_zone, summon_level) {
        Ok(packets) if packets.is_empty() => {}
        Ok(packets) => {
            if let Some(connection) = client.connection() {
                let _ = connection.outbox.push_all(packets);
            }
        }
        Err(error) => tracing::warn!(%error, "cannot send recovered values"),
    }
}
