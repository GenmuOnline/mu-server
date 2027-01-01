use std::sync::Arc;
use std::time::Instant;

use game::{Cell, Direction, Location, MapNumber, PlayerId};
use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::{MapChange, ZenBalance};
use tokio::sync::{Mutex, OwnedMutexGuard, oneshot};
use tokio_util::sync::CancellationToken;

use super::{Attachment, Client, Connection, Simulation, ToWorld, WorldGone, WorldHandle};
use crate::profile::direction_byte;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionIdentity {
    pub player: PlayerId,
    pub index: u16,
}

#[derive(Debug)]
pub struct OnlineTarget {
    pub name: String,
    pub facing: Direction,
    actor: BoundConnection,
    target: BoundConnection,
    cancelled: Option<CancellationToken>,
    deadline: Option<Instant>,
    _reserved: OwnedMutexGuard<()>,
}

impl OnlineTarget {
    pub(crate) fn cancel_with(&mut self, cancelled: CancellationToken) {
        self.cancelled = Some(cancelled);
    }

    pub(crate) fn finish_before(&mut self, deadline: Instant) {
        self.deadline = Some(deadline);
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.as_ref().is_some_and(CancellationToken::is_cancelled)
            || self.deadline.is_some_and(|deadline| Instant::now() >= deadline)
    }
}

#[derive(Debug)]
struct BoundConnection {
    identity: ConnectionIdentity,
    attachment: Arc<Mutex<()>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelocationOutcome {
    Moved,
    Unavailable,
    TargetUnavailable,
}

pub enum RelocationRequest {
    CheckTravel {
        player: PlayerId,
        reply: oneshot::Sender<bool>,
    },
    Lookup {
        actor: ConnectionIdentity,
        target: Option<String>,
        reply: oneshot::Sender<Option<OnlineTarget>>,
    },
    Commit {
        target: OnlineTarget,
        map: MapNumber,
        cell: Cell,
        zen: Option<u32>,
        reply: oneshot::Sender<RelocationOutcome>,
    },
}

#[cfg(test)]
pub(super) struct RelocationGate {
    reached: oneshot::Sender<()>,
    resume: oneshot::Receiver<()>,
}

impl WorldHandle {
    pub(crate) async fn reputation_blocks_travel(&self, player: PlayerId) -> Result<bool, WorldGone> {
        let (reply, result) = oneshot::channel();
        self.send(ToWorld::Relocation(RelocationRequest::CheckTravel { player, reply }))?;
        result.await.map_err(|_| WorldGone)
    }

    #[cfg(test)]
    #[cfg(feature = "obfuscation")]
    pub(crate) fn pause_next_relocation(&self) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
        let (reached, waiting) = oneshot::channel();
        let (resume, released) = oneshot::channel();
        let previous = self.test_hooks.relocation_gate.lock().unwrap().replace(RelocationGate {
            reached,
            resume: released,
        });
        assert!(previous.is_none());
        (waiting, resume)
    }

    /// Resolves and reserves the target of a move while the requesting connection is still active.
    pub async fn online_target(
        &self,
        actor: ConnectionIdentity,
        target: Option<&str>,
    ) -> Result<Option<OnlineTarget>, WorldGone> {
        let (reply, result) = oneshot::channel();
        self.send(ToWorld::Relocation(RelocationRequest::Lookup {
            actor,
            target: target.map(str::to_owned),
            reply,
        }))?;
        result.await.map_err(|_| WorldGone)
    }

    /// Moves the target if both of the original connections and the destination remain valid.
    pub async fn relocate(
        &self,
        target: OnlineTarget,
        map: MapNumber,
        cell: Cell,
        zen: Option<u32>,
    ) -> Result<bool, WorldGone> {
        self.relocate_with_status(target, map, cell, zen)
            .await
            .map(|result| result == RelocationOutcome::Moved)
    }

    pub(crate) async fn relocate_with_status(
        &self,
        target: OnlineTarget,
        map: MapNumber,
        cell: Cell,
        zen: Option<u32>,
    ) -> Result<RelocationOutcome, WorldGone> {
        #[cfg(test)]
        {
            let gate = self.test_hooks.relocation_gate.lock().unwrap().take();
            if let Some(gate) = gate {
                let _ = gate.reached.send(());
                let _ = gate.resume.await;
            }
        }
        let (reply, result) = oneshot::channel();
        self.send(ToWorld::Relocation(RelocationRequest::Commit {
            target,
            map,
            cell,
            zen,
            reply,
        }))?;
        result.await.map_err(|_| WorldGone)
    }
}

impl Client {
    pub(super) fn online_connection(&self) -> Option<&Connection> {
        match &self.attachment {
            Attachment::Online(connection) if !connection.outbox.is_closed() => Some(connection),
            _ => None,
        }
    }
}

impl Simulation {
    pub(super) fn handle_relocation(&mut self, request: RelocationRequest) {
        match request {
            RelocationRequest::CheckTravel { player, reply } => {
                let _ = reply.send(self.world.reputation_blocks(player, game::ReputationService::Travel));
            }
            RelocationRequest::Lookup { actor, target, reply } => {
                if !reply.is_closed() {
                    let _ = reply.send(self.online_target(actor, target.as_deref()));
                }
            }
            RelocationRequest::Commit {
                target,
                map,
                cell,
                zen,
                reply,
            } => {
                if !reply.is_closed() {
                    let _ = reply.send(self.commit_relocation(target, map, cell, zen));
                }
            }
        }
    }

    pub(super) fn active_connection(&self, identity: ConnectionIdentity) -> Option<&Connection> {
        let connection = self.clients.get(&identity.player)?.online_connection()?;
        (connection.index == identity.index).then_some(connection)
    }

    fn online_target(&self, actor: ConnectionIdentity, target: Option<&str>) -> Option<OnlineTarget> {
        let actor_connection = self.active_connection(actor)?;
        let (player, client) = match target {
            None => (actor.player, self.clients.get(&actor.player)?),
            Some(name) => {
                let name = name.to_lowercase();
                self.clients.iter().find_map(|(&player, client)| {
                    client.online_connection()?;
                    (client.name.to_lowercase() == name).then_some((player, client))
                })?
            }
        };
        if self.hidden_from(actor.player, player) || self.trades.participants(player).is_some() {
            return None;
        }
        let target = client.online_connection()?;
        Some(OnlineTarget {
            name: client.name.clone(),
            facing: self.world.facing(player)?,
            actor: actor_connection.bind(actor.player),
            target: target.bind(player),
            cancelled: None,
            deadline: None,
            _reserved: Arc::clone(&target.relocation).try_lock_owned().ok()?,
        })
    }

    fn commit_relocation(
        &mut self,
        target: OnlineTarget,
        map: MapNumber,
        cell: Cell,
        zen: Option<u32>,
    ) -> RelocationOutcome {
        let actor = target.actor.identity.player;
        let subject = target.target.identity.player;
        if self.hidden_from(actor, subject) {
            return RelocationOutcome::TargetUnavailable;
        }
        self.relocate(target, map, cell, zen)
            .unwrap_or(RelocationOutcome::Unavailable)
    }

    fn hidden_from(&self, actor: PlayerId, target: PlayerId) -> bool {
        actor != target && self.world.is_hidden(target)
    }

    fn bound_connection(&self, bound: &BoundConnection) -> Option<&Connection> {
        let connection = self.active_connection(bound.identity)?;
        Arc::ptr_eq(&bound.attachment, &connection.relocation).then_some(connection)
    }

    fn relocate(
        &mut self,
        snapshot: OnlineTarget,
        map: MapNumber,
        cell: Cell,
        zen: Option<u32>,
    ) -> Option<RelocationOutcome> {
        self.bound_connection(&snapshot.actor)?;
        let another = snapshot.actor.identity.player != snapshot.target.identity.player;
        let unavailable = another.then_some(RelocationOutcome::TargetUnavailable);
        let Some(connection) = self.bound_connection(&snapshot.target) else {
            return unavailable;
        };
        self.world.validate_arrival(map, cell).ok()?;
        let player = snapshot.target.identity.player;
        if self.ground_holds.contains_key(&player) || self.trades.participants(player).is_some() || self.is_dead(player)
        {
            return None;
        }
        self.world.facing(player)?;
        let (from, _) = self.world.where_is(player)?;
        let destination = Location {
            map,
            cell,
            facing: snapshot.facing,
        };
        // A jump left behind is answered from the old cell, before the map changes.
        let mut packets = self.jump_refusals(player, self.waiting_jumps(player));
        packets.extend(transition_packets(destination, zen)?);
        if snapshot.is_cancelled() {
            return None;
        }
        // A refused transition leaves the traveler at their original position.
        let outbox = connection.outbox.clone();
        #[cfg(test)]
        Self::pause_at(&self.test_hooks.relocation_send_gate);
        if outbox.push_all(packets).is_err() {
            return unavailable;
        }
        let mut facts = Vec::new();
        self.world
            .relocate(player, destination, &mut facts)
            .inspect_err(|problem| {
                tracing::error!(?player, %problem, "validated move could not be applied");
                outbox.close();
            })
            .ok()?;
        // Once moved and before the new floor is shown: what was asked until now meant the old map.
        if from != map {
            self.date_map_change(player);
        }
        if let Some(paths) = self.pending.remove(&player) {
            self.movements.release(player, paths.len());
        }
        self.clear_npc_interaction(player);
        self.send_facts(facts, None);
        Some(RelocationOutcome::Moved)
    }

    fn date_map_change(&mut self, player: PlayerId) {
        let revision = self.advance_ground_revision();
        if let Some(Client {
            attachment: Attachment::Online(connection),
            ..
        }) = self.clients.get_mut(&player)
        {
            connection.changed_map_at = revision;
            let now = Instant::now();
            connection.left_map = Some(now);
            connection.renewed = now;
        }
    }
}

impl Connection {
    fn bind(&self, player: PlayerId) -> BoundConnection {
        BoundConnection {
            identity: ConnectionIdentity {
                player,
                index: self.index,
            },
            attachment: Arc::clone(&self.relocation),
        }
    }
}

fn transition_packets(destination: Location, zen: Option<u32>) -> Option<Vec<Packet>> {
    let map_change = MapChange {
        gate: 1,
        map: destination.map.0,
        x: destination.cell.x,
        y: destination.cell.y,
        facing: direction_byte(destination.facing) + 1,
    }
    .write()
    .ok()?;
    let mut packets = vec![map_change];
    if let Some(zen) = zen {
        packets.push(ZenBalance { zen }.write().ok()?);
    }
    Some(packets)
}
