use std::time::{Duration, Instant};

use game::{Cell, Fact, GroundDropReservation, GroundPickupReservation, MapNumber, PlayerId};
use tokio::sync::oneshot;

use super::{Attachment, Simulation, ToWorld, WorldGone, WorldHandle};

#[derive(Clone, Copy, Debug)]
pub struct GroundDropLease {
    pub reservation: GroundDropReservation,
    pub movement: u64,
}

#[derive(Clone, Debug)]
pub struct GroundPickupLease {
    pub reservation: GroundPickupReservation,
    pub movement: u64,
    pub item: game::items::ItemInstance,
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
    PickUp {
        player: PlayerId,
        index: u16,
        key: u16,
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
        received.await.ok()
    }

    pub async fn reserve_ground_pickup(&self, player: PlayerId, index: u16, key: u16) -> Option<GroundPickupLease> {
        let (reply, received) = oneshot::channel();
        self.send(ToWorld::Ground(GroundCommand::PickUp {
            player,
            index,
            key,
            reply,
        }))
        .ok()?;
        received.await.ok()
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
        let (reply, received) = oneshot::channel();
        if self
            .send(ToWorld::Ground(GroundCommand::FinishPickUp {
                reservation,
                committed,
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
            GroundCommand::PickUp {
                player,
                index,
                key,
                reply,
            } => self.reserve_pickup(player, index, key, reply),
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
                reply,
            } => {
                let _ = reply.send(self.finish_pickup(reservation, committed));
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
        let pending = self.pending.remove(&player);
        let had_pending = pending.as_ref().is_some_and(|queue| {
            queue
                .iter()
                .any(|movement| matches!(movement, super::Movement::Walk(_)))
        });
        let had_jump = pending.as_ref().is_some_and(|queue| {
            queue
                .iter()
                .any(|movement| matches!(movement, super::Movement::Teleport(_)))
        });
        if let Some(pending) = pending {
            self.movements.release(player, pending.len());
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
        if had_jump {
            self.refuse_teleport(player);
        }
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

    fn reserve_pickup(&mut self, player: PlayerId, index: u16, key: u16, reply: oneshot::Sender<GroundPickupLease>) {
        if reply.is_closed() || !self.can_hold_ground_player(player, index) {
            return;
        }
        let Some(reservation) = self.world.reserve_ground_pickup(player, key) else {
            return;
        };
        let Some(item) = self
            .ground_instances
            .get(&reservation.item)
            .filter(|item| Instant::now() < item.expires_at)
            .map(|item| item.item.instance.clone())
        else {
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
                item,
            })
            .is_err()
        {
            self.world.finish_ground_pickup(reservation, false, &mut Vec::new());
            self.release_ground_hold(player, movement);
        }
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

    fn finish_pickup(&mut self, reservation: GroundPickupReservation, committed: bool) -> bool {
        let mut facts = Vec::new();
        if !self.world.finish_ground_pickup(reservation, committed, &mut facts) {
            return false;
        }
        if committed {
            self.ground_items.remove(&reservation.item);
            if let Some(item) = self.ground_instances.remove(&reservation.item) {
                item.item.lifetime.cancel();
            }
        }
        self.send_facts(facts, None);
        true
    }
}
