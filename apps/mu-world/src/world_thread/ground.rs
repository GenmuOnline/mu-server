use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use content::LootAccess;
use game::items::ItemInstance;
use game::{
    Cell, Fact, GroundClaim, GroundDropReservation, GroundIdentity, GroundPickupReservation, LootPriority, LootRefusal,
    MapNumber, PlacedLoot, PlayerId,
};
use protocol::Packet;
use runtime::Outbox;
use tokio::sync::oneshot;

use super::{Attachment, Client, Simulation, ToWorld, WorldGone, WorldHandle};
use crate::profile::items::zen_floor_bytes;

#[derive(Clone, Copy, Debug)]
pub struct GroundDropLease {
    pub reservation: GroundDropReservation,
    pub movement: u64,
}

#[derive(Clone, Debug)]
pub struct GroundPickupLease {
    pub reservation: GroundPickupReservation,
    pub movement: u64,
    pub goods: PickupGoods,
}

/// What a monster left, as a pickup has to turn it into property.
#[derive(Clone, Debug)]
pub enum LootGoods {
    /// Its bytes on the floor need the catalog, so whoever drops it encodes them.
    Item {
        instance: ItemInstance,
        bytes: [u8; 7],
    },
    Zen(NonZeroU32),
}

impl LootGoods {
    fn floor_bytes(&self) -> [u8; 7] {
        match self {
            Self::Item { bytes, .. } => *bytes,
            Self::Zen(amount) => zen_floor_bytes(amount.get()),
        }
    }
}

/// What a reserved drop holds, and so how it is saved.
#[derive(Clone, Debug)]
pub enum PickupGoods {
    /// A row in storage that moves from the floor to the backpack.
    Stored { id: u128, item: ItemInstance },
    /// Something that only exists once the pickup is committed.
    Loot(LootGoods),
}

/// One drop of a death, ready to appear.
#[derive(Debug)]
pub struct LootDrop {
    pub map: MapNumber,
    pub cell: Cell,
    /// Who has priority; without one it is for anyone.
    pub owner: Option<PlayerId>,
    pub access: LootAccess,
    pub priority: Duration,
    pub lifetime: Duration,
    pub goods: LootGoods,
}

/// Loot lying on the floor, as the thread keeps it.
pub(super) struct FloorLoot {
    /// Ground revision at which it appeared.
    placed_at: u64,
    pub(super) goods: LootGoods,
}

pub struct PublishedGroundItem {
    pub(crate) bytes: [u8; 7],
    pub(crate) instance: game::items::ItemInstance,
    pub(crate) lifetime: tokio_util::sync::CancellationToken,
    pub(crate) duration: Duration,
}

impl PublishedGroundItem {
    pub fn new(
        bytes: [u8; 7],
        instance: game::items::ItemInstance,
        lifetime: tokio_util::sync::CancellationToken,
        duration: Duration,
    ) -> Self {
        Self {
            bytes,
            instance,
            lifetime,
            duration,
        }
    }
}

pub(super) struct GroundInstance {
    item: PublishedGroundItem,
    expires_at: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroundDropCompletion {
    Cancelled,
    Published(Instant),
}

struct DeathDropReply<'a> {
    world: &'a WorldHandle,
    received: oneshot::Receiver<GroundDropReservation>,
}

impl Drop for DeathDropReply<'_> {
    fn drop(&mut self) {
        self.received.close();
        if let Ok(reservation) = self.received.try_recv() {
            let (reply, _) = oneshot::channel();
            let _ = self.world.send(ToWorld::Ground(GroundCommand::FinishDrop {
                reservation,
                item: None,
                reply,
            }));
        }
    }
}

pub enum GroundCommand {
    ReserveExpiration {
        dropped: GroundDropReservation,
        reply: oneshot::Sender<Option<GroundPickupReservation>>,
    },
    Drop {
        player: PlayerId,
        index: u16,
        item: u128,
        cell: Cell,
        reply: oneshot::Sender<GroundDropLease>,
    },
    /// The item a death leaves on the floor: no connection and no movement to hold.
    DeathDrop {
        map: MapNumber,
        item: u128,
        cell: Cell,
        reply: oneshot::Sender<GroundDropReservation>,
    },
    /// Only tests send it: the world places the Zen of a death itself, once its proposal is accepted.
    PlaceLoot {
        drop: LootDrop,
        reply: oneshot::Sender<Result<PlacedLoot, LootRefusal>>,
    },
    PickUp {
        player: PlayerId,
        index: u16,
        key: u16,
        /// The ground revision when the player's request arrived.
        seen: u64,
        reply: oneshot::Sender<GroundPickupLease>,
    },
    Release {
        player: PlayerId,
        ticket: u64,
    },
    FinishDrop {
        reservation: GroundDropReservation,
        item: Option<PublishedGroundItem>,
        reply: oneshot::Sender<Option<GroundDropCompletion>>,
    },
    FinishPickUp {
        reservation: GroundPickupReservation,
        committed: bool,
        /// The success to queue for the player on the connection that asked for the pickup.
        notice: Option<(PlayerId, Outbox, Packet)>,
        reply: oneshot::Sender<bool>,
    },
}

impl WorldHandle {
    pub async fn reserve_ground_expiration(
        &self,
        dropped: GroundDropReservation,
    ) -> Result<Option<GroundPickupReservation>, WorldGone> {
        let (reply, received) = oneshot::channel();
        self.send(ToWorld::Ground(GroundCommand::ReserveExpiration { dropped, reply }))?;
        received.await.map_err(|_| WorldGone)
    }

    pub async fn reserve_ground_drop(
        &self,
        player: PlayerId,
        index: u16,
        item: u128,
        cell: Cell,
    ) -> Option<GroundDropLease> {
        let (reply, received) = oneshot::channel();
        self.send(ToWorld::Ground(GroundCommand::Drop {
            player,
            index,
            item,
            cell,
            reply,
        }))
        .ok()?;
        received.await.ok()
    }

    pub(crate) async fn reserve_death_drop(
        &self,
        map: MapNumber,
        item: u128,
        cell: Cell,
    ) -> Option<GroundDropReservation> {
        let (reply, received) = oneshot::channel();
        self.send(ToWorld::Ground(GroundCommand::DeathDrop { map, item, cell, reply }))
            .ok()?;
        let mut response = DeathDropReply { world: self, received };
        (&mut response.received).await.ok()
    }

    /// Places a drop from outside a turn, `None` once stopped; only tests do.
    pub async fn place_loot(&self, drop: LootDrop) -> Option<Result<PlacedLoot, LootRefusal>> {
        let (reply, received) = oneshot::channel();
        self.send(ToWorld::Ground(GroundCommand::PlaceLoot { drop, reply }))
            .ok()?;
        received.await.ok()
    }

    pub async fn reserve_ground_pickup(&self, player: PlayerId, index: u16, key: u16) -> Option<GroundPickupLease> {
        let (reply, received) = oneshot::channel();
        self.queue_ground_pickup(player, index, (key, self.ground_revision()), reply)
            .ok()?;
        received.await.ok()
    }

    /// What a pickup request has to read as it arrives, before anything can delay it.
    pub(crate) fn ground_revision(&self) -> u64 {
        self.ground_revision.load(Ordering::Acquire)
    }

    /// Asks without waiting, so the pile is named before the caller can fall behind.
    pub(crate) fn queue_ground_pickup(
        &self,
        player: PlayerId,
        index: u16,
        (key, seen): (u16, u64),
        reply: oneshot::Sender<GroundPickupLease>,
    ) -> Result<(), WorldGone> {
        self.send(ToWorld::Ground(GroundCommand::PickUp {
            player,
            index,
            key,
            seen,
            reply,
        }))
    }

    pub fn release_ground_movement(&self, player: PlayerId, ticket: u64) -> Result<(), WorldGone> {
        self.send(ToWorld::Ground(GroundCommand::Release { player, ticket }))
    }

    pub async fn finish_ground_drop(
        &self,
        reservation: GroundDropReservation,
        item: Option<PublishedGroundItem>,
    ) -> Option<GroundDropCompletion> {
        let (reply, received) = oneshot::channel();
        if self
            .send(ToWorld::Ground(GroundCommand::FinishDrop {
                reservation,
                item,
                reply,
            }))
            .is_err()
        {
            return None;
        }
        received.await.ok().flatten()
    }

    pub async fn finish_ground_pickup(&self, reservation: GroundPickupReservation, committed: bool) -> bool {
        self.finish_ground_pickup_showing(reservation, committed, None).await
    }

    /// Queues the notice before answering, so no later change of the inventory can overtake it.
    pub(crate) async fn finish_ground_pickup_showing(
        &self,
        reservation: GroundPickupReservation,
        committed: bool,
        notice: Option<(PlayerId, Outbox, Packet)>,
    ) -> bool {
        let (reply, received) = oneshot::channel();
        if self
            .send(ToWorld::Ground(GroundCommand::FinishPickUp {
                reservation,
                committed,
                notice,
                reply,
            }))
            .is_err()
        {
            return false;
        }
        received.await.unwrap_or(false)
    }
}

impl Simulation {
    pub(super) fn handle_ground(&mut self, command: GroundCommand) {
        match command {
            GroundCommand::ReserveExpiration { dropped, reply } => {
                if reply.is_closed() {
                    return;
                }
                let reservation = self.world.reserve_ground_expiration(dropped);
                if let Err(Some(reservation)) = reply.send(reservation) {
                    self.world.finish_ground_pickup(reservation, false, &mut Vec::new());
                }
            }
            GroundCommand::Drop {
                player,
                index,
                item,
                cell,
                reply,
            } => self.reserve_drop(player, index, (item, cell), reply),
            GroundCommand::DeathDrop { map, item, cell, reply } => self.reserve_death_drop(map, (item, cell), reply),
            GroundCommand::PlaceLoot { drop, reply } => {
                let _ = reply.send(self.place_loot(drop));
            }
            GroundCommand::PickUp {
                player,
                index,
                key,
                seen,
                reply,
            } => self.reserve_pickup(player, index, (key, seen), reply),
            GroundCommand::Release { player, ticket } => self.release_ground_hold(player, ticket),
            GroundCommand::FinishDrop {
                reservation,
                item,
                reply,
            } => {
                let _ = reply.send(self.finish_drop(reservation, item));
            }
            GroundCommand::FinishPickUp {
                reservation,
                committed,
                notice,
                reply,
            } => {
                let _ = reply.send(self.finish_pickup(reservation, committed, notice));
            }
        }
    }

    pub(super) fn hold_ground_player(&mut self, player: PlayerId, index: u16) -> Option<u64> {
        if !self.can_hold_ground_player(player, index) {
            return None;
        }
        self.next_ground_hold = self.next_ground_hold.checked_add(1)?;
        let ticket = self.next_ground_hold;
        self.ground_holds.insert(player, ticket);
        self.stop_reserved_walk(player);
        Some(ticket)
    }

    pub(super) fn stop_reserved_walk(&mut self, player: PlayerId) {
        let jumps = self.waiting_jumps(player);
        // What was already paid for still takes effect; the world judges each list when it plays.
        let (paid, dropped): (VecDeque<_>, VecDeque<_>) = self
            .pending
            .remove(&player)
            .unwrap_or_default()
            .into_iter()
            .partition(super::Movement::is_paid);
        let had_pending = dropped
            .iter()
            .any(|movement| matches!(movement, super::Movement::Walk(..)));
        self.movements.release(player, dropped.len());
        if !paid.is_empty() {
            self.pending.insert(player, paid);
        }
        let was_walking = self.world.is_walking(player);
        let mut facts = Vec::new();
        self.world.stop_walking(player, &mut facts);
        if (was_walking || had_pending)
            && let Some(position) = self.position(player)
        {
            facts.push(Fact::Walking {
                to: player,
                who: player,
                target: position.cell,
                facing: position.facing,
            });
        }
        self.send_facts(facts, None);
        self.answer_jumps(player, jumps);
    }

    fn can_hold_ground_player(&self, player: PlayerId, index: u16) -> bool {
        let Some(client) = self.clients.get(&player) else {
            return false;
        };
        let Attachment::Online(connection) = &client.attachment else {
            return false;
        };
        connection.index == index
            && !connection.outbox.is_closed()
            && !self.ground_holds.contains_key(&player)
            && !self.is_dead(player)
            && self.trades.participants(player).is_none()
    }

    pub(super) fn release_ground_hold(&mut self, player: PlayerId, ticket: u64) {
        if self.ground_holds.get(&player) == Some(&ticket) {
            self.ground_holds.remove(&player);
        }
    }

    fn reserve_drop(
        &mut self,
        player: PlayerId,
        index: u16,
        (item, cell): (u128, Cell),
        reply: oneshot::Sender<GroundDropLease>,
    ) {
        if reply.is_closed() || !self.can_hold_ground_player(player, index) {
            return;
        }
        let Some(reservation) = self.world.reserve_ground_drop(player, item, cell) else {
            return;
        };
        let Some(movement) = self.hold_ground_player(player, index) else {
            self.world.cancel_ground_drop(reservation);
            return;
        };
        if reply.send(GroundDropLease { reservation, movement }).is_err() {
            self.world.cancel_ground_drop(reservation);
            self.release_ground_hold(player, movement);
        }
    }

    fn reserve_death_drop(
        &mut self,
        map: MapNumber,
        (item, cell): (u128, Cell),
        reply: oneshot::Sender<GroundDropReservation>,
    ) {
        if reply.is_closed() {
            return;
        }
        let Some(reservation) = self.world.reserve_ground_drop_on(map, item, cell) else {
            return;
        };
        if reply.send(reservation).is_err() {
            self.world.cancel_ground_drop(reservation);
        }
    }

    fn reserve_pickup(
        &mut self,
        player: PlayerId,
        index: u16,
        (key, seen): (u16, u64),
        reply: oneshot::Sender<GroundPickupLease>,
    ) {
        if reply.is_closed() || !self.can_hold_ground_player(player, index) {
            return;
        }
        let Some(reservation) = self
            .world
            .reserve_ground_pickup(player, key, self.now, self.parties.as_ref())
        else {
            return;
        };
        if self.key_changed_since(player, reservation.item, seen) {
            self.world.finish_ground_pickup(reservation, false, &mut Vec::new());
            return;
        }
        let Some(goods) = self.pickup_goods(reservation.item) else {
            self.world.finish_ground_pickup(reservation, false, &mut Vec::new());
            return;
        };
        let Some(movement) = self.hold_ground_player(player, index) else {
            self.world.finish_ground_pickup(reservation, false, &mut Vec::new());
            return;
        };
        if reply
            .send(GroundPickupLease {
                reservation,
                movement,
                goods,
            })
            .is_err()
        {
            self.world.finish_ground_pickup(reservation, false, &mut Vec::new());
            self.release_ground_hold(player, movement);
        }
    }

    /// Whether the player's key names something they could not have meant when they asked.
    fn key_changed_since(&self, player: PlayerId, item: GroundIdentity, seen: u64) -> bool {
        let connection = self.clients.get(&player).and_then(Client::connection);
        connection.is_some_and(|connection| connection.changed_map_at > seen)
            || self.loot.get(&item).is_some_and(|loot| loot.placed_at > seen)
    }

    /// Takes the next ground revision; call it before telling anyone about the change.
    pub(super) fn advance_ground_revision(&self) -> u64 {
        self.ground_revision.fetch_add(1, Ordering::AcqRel) + 1
    }

    fn pickup_goods(&self, identity: GroundIdentity) -> Option<PickupGoods> {
        match identity {
            GroundIdentity::Stored(id) => self
                .ground_instances
                .get(&identity)
                .filter(|item| Instant::now() < item.expires_at)
                .map(|item| PickupGoods::Stored {
                    id,
                    item: item.item.instance.clone(),
                }),
            GroundIdentity::Loot(_) => self
                .loot
                .get(&identity)
                .map(|loot| PickupGoods::Loot(loot.goods.clone())),
        }
    }

    /// The periods of the drop count from the turn in which it appears.
    pub(super) fn place_loot(&mut self, drop: LootDrop) -> Result<PlacedLoot, LootRefusal> {
        let access = match (drop.owner, drop.access) {
            (Some(owner), LootAccess::Group) => LootPriority::Group(owner),
            (Some(owner), LootAccess::Individual) => LootPriority::Individual(owner),
            (_, LootAccess::Public) | (None, _) => LootPriority::Public,
        };
        let claim = GroundClaim::new(access, self.now, drop.priority, drop.lifetime);
        let mut facts = Vec::new();
        let placed = self.world.place_loot(drop.map, drop.cell, claim, &mut facts)?;
        self.ground_items.insert(placed.identity, drop.goods.floor_bytes());
        if let LootGoods::Zen(amount) = &drop.goods {
            tracing::debug!(
                map = drop.map.0, ground_key = placed.key, zen = amount.get(),
                x = drop.cell.x, y = drop.cell.y, world_ms = %self.now.as_millis(), "Zen placed"
            );
        }
        let loot = FloorLoot {
            placed_at: self.advance_ground_revision(),
            goods: drop.goods,
        };
        self.loot.insert(placed.identity, loot);
        self.send_facts(facts, None);
        Ok(placed)
    }

    /// Removes and announces in one step, so no request of the turn finds what has just expired.
    pub(super) fn expire_loot(&mut self) {
        let mut facts = Vec::new();
        for gone in self.world.expire_loot(self.now, &mut facts) {
            self.ground_items.remove(&gone);
            self.loot.remove(&gone);
        }
        self.send_facts(facts, None);
    }

    fn finish_drop(
        &mut self,
        reservation: GroundDropReservation,
        item: Option<PublishedGroundItem>,
    ) -> Option<GroundDropCompletion> {
        let Some(item) = item else {
            return self
                .world
                .cancel_ground_drop(reservation)
                .then_some(GroundDropCompletion::Cancelled);
        };
        let Some(expires_at) = Instant::now().checked_add(item.duration) else {
            self.world.cancel_ground_drop(reservation);
            return None;
        };
        let mut facts = Vec::new();
        if !self.world.confirm_ground_drop(reservation, &mut facts) {
            return None;
        }
        self.ground_items.insert(reservation.item, item.bytes);
        self.ground_instances
            .insert(reservation.item, GroundInstance { item, expires_at });
        self.send_facts(facts, None);
        Some(GroundDropCompletion::Published(expires_at))
    }

    fn finish_pickup(
        &mut self,
        reservation: GroundPickupReservation,
        committed: bool,
        notice: Option<(PlayerId, Outbox, Packet)>,
    ) -> bool {
        let mut facts = Vec::new();
        if !self.world.finish_ground_pickup(reservation, committed, &mut facts) {
            return false;
        }
        if committed {
            self.ground_items.remove(&reservation.item);
            self.loot.remove(&reservation.item);
            if let Some(item) = self.ground_instances.remove(&reservation.item) {
                item.item.lifetime.cancel();
            }
        }
        self.send_facts(facts, None);
        // Never to another player, nor to a connection that replaced the one that asked.
        if committed
            && let Some((player, asked, packet)) = notice
            && let Some(connection) = self.clients.get(&player).and_then(Client::connection)
            && connection.outbox.same_connection(&asked)
        {
            // A full or closed outbox ends its own connection.
            let _ = connection.outbox.push(packet);
        }
        true
    }
}

#[cfg(test)]
mod tests;
