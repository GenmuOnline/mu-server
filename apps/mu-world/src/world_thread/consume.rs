//! What the world knows before an item is spent, and what a potion does once it was.

use game::recovery::Potion;
use game::{MonsterTarget, PlayerId};
use protocol::Packet;
use tokio::sync::oneshot;

use super::{Attachment, Client, NpcInteraction, Simulation, ToWorld, WorldGone, WorldHandle, reply_if_present};
use crate::combat::resource_word;

/// Whether a character can spend an item now.
#[derive(Debug, Clone, Copy)]
pub struct Readiness {
    pub alive: bool,
    /// A trade or the vault holds the inventory; an open shop does not.
    pub busy: bool,
    /// Life in wire units, which a refusal repeats to the client.
    pub life: u16,
}

pub enum ConsumeRequest {
    Ready {
        player: PlayerId,
        player_index: u16,
        reply: oneshot::Sender<Readiness>,
    },
    /// The monster a shot names, asked before its ammunition is spent.
    Sight {
        player: PlayerId,
        number: u16,
        reply: oneshot::Sender<MonsterTarget>,
    },
    /// The unit is already gone from storage; `item` tells the client so.
    Drink {
        player: PlayerId,
        potion: Potion,
        level: u16,
        item: Packet,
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

    /// Nothing unless that number is a living monster on the player's screen.
    pub(crate) async fn sight(&self, player: PlayerId, number: u16) -> Option<MonsterTarget> {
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
                reply_if_present(reply, self.world.living_monster_in_view(player, number));
            }
            ConsumeRequest::Drink {
                player,
                potion,
                level,
                item,
            } => self.drink(player, (potion, level), item),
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
        Some(Readiness {
            alive: combat.life() > 0.0,
            busy: vault || self.trades.participants(player).is_some(),
            life: resource_word(combat.life()),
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

    /// Detached players recover too: they are still in the world.
    pub(super) fn recover_players(&mut self) {
        let world = &self.world;
        for (&player, client) in &mut self.clients {
            recover(client, self.now, world.is_in_a_safe_zone(player));
        }
    }
}

fn recover(client: &mut Client, now: std::time::Duration, safe_zone: bool) {
    let Some(combat) = client.combat.as_mut() else {
        return;
    };
    match combat.advance(now, safe_zone) {
        Ok(packets) if packets.is_empty() => {}
        Ok(packets) => {
            if let Some(connection) = client.connection() {
                let _ = connection.outbox.push_all(packets);
            }
        }
        Err(error) => tracing::warn!(%error, "cannot send recovered values"),
    }
}
