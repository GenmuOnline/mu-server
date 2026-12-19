use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use content::{ShopEntry, ShopStock};
use game::{NpcKind, PlayerId};
use protocol::Packet;
use tokio::sync::oneshot;

use super::{Attachment, Simulation, ToWorld, WorldGone, WorldHandle};

pub(crate) struct ShopSnapshot {
    pub(crate) stock: ShopStock,
    pub(crate) packet: Packet,
}

pub(super) struct ActiveShop {
    pub(super) npc: u16,
    pub(super) revision: Arc<ShopSnapshot>,
    pub(super) valid: Arc<AtomicBool>,
}

impl Drop for ActiveShop {
    fn drop(&mut self) {
        self.valid.store(false, Ordering::Release);
    }
}

pub struct ShopLease {
    pub(crate) movement: u64,
    pub(crate) valid: Arc<AtomicBool>,
    pub(crate) entry: Option<ShopEntry>,
}

pub enum ShopCommand {
    Reserve {
        player: PlayerId,
        index: u16,
        slot: Option<u8>,
        reply: oneshot::Sender<ShopLease>,
    },
}

impl WorldHandle {
    pub(crate) async fn reserve_shop(&self, player: PlayerId, index: u16, slot: Option<u8>) -> Option<ShopLease> {
        let (reply, received) = oneshot::channel();
        self.send(ToWorld::Shop(ShopCommand::Reserve {
            player,
            index,
            slot,
            reply,
        }))
        .ok()?;
        received.await.ok()
    }

    pub(crate) fn release_shop_movement(&self, player: PlayerId, ticket: u64) -> Result<(), WorldGone> {
        self.release_ground_movement(player, ticket)
    }
}

impl Simulation {
    pub(super) fn reserve_shop(
        &mut self,
        player: PlayerId,
        index: u16,
        slot: Option<u8>,
        reply: oneshot::Sender<ShopLease>,
    ) {
        if reply.is_closed() {
            return;
        }
        if self.pending.contains_key(&player) {
            return;
        }
        let Some(position) = self.position(player) else { return };
        let Some(client) = self.clients.get(&player) else {
            return;
        };
        let Attachment::Online(connection) = &client.attachment else {
            return;
        };
        let Some(active) = &connection.interaction else { return };
        let Some(npc) = self.world.npc(active.npc) else { return };
        let NpcKind::Shop(key) = &npc.kind else { return };
        if !npc.reachable(position.map, position.cell) || !self.world.npc_sightings(player).contains(&active.npc) {
            return;
        }
        let Some(stock) = self.shops.get(key) else { return };
        if !Arc::ptr_eq(stock, &active.revision) {
            return;
        }
        let entry = match slot {
            Some(slot) => match stock.stock.entries.get(&slot) {
                Some(entry) => Some(entry.clone()),
                None => return,
            },
            None => None,
        };
        let valid = active.valid.clone();
        let Some(movement) = self.hold_ground_player(player, index) else {
            return;
        };
        if reply.send(ShopLease { movement, valid, entry }).is_err() {
            self.release_ground_hold(player, movement);
        }
    }
}
