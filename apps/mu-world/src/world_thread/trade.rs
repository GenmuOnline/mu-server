use std::time::{Duration, Instant};

use game::PlayerId;
use runtime::Outbox;
use tokio::sync::oneshot;

use super::{Attachment, Simulation, ToWorld, TradeLink, TradeReservation, WorldHandle};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TradeItemSnapshot {
    pub source_slot: u8,
    pub instance: game::items::ItemInstance,
    pub wire: [u8; 7],
}

pub struct TradeItemCandidate {
    pub id: u128,
    pub snapshot: TradeItemSnapshot,
    pub size: game::Size,
    pub bytes: [u8; 7],
    pub restore: (protocol::Packet, u32),
}

pub struct TradeBalanceCandidate {
    pub zen: u32,
    pub inventory: protocol::Packet,
}

pub(super) struct PublishedInvitation {
    people: [crate::presence::TradePerson; 2],
}

#[derive(Clone)]
pub struct TradePeers {
    pub id: game::trade::TradeId,
    pub players: [PlayerId; 2],
    pub links: [TradeLink; 2],
    pub(crate) lease: Option<std::sync::Arc<crate::presence::TradeLease>>,
    pub(crate) outboxes: Option<[Outbox; 2]>,
}

pub type TradeSubmissionPlan = game::trade::TradePlan<PlayerId, u128, TradeItemSnapshot>;

pub enum TradeCommand {
    MoveOffered {
        player: PlayerId,
        index: u16,
        outbox: Outbox,
        id: game::trade::TradeId,
        source: u8,
        target_container: u8,
        target: u8,
        cursor: Vec<u8>,
        reply: oneshot::Sender<bool>,
    },
    Finish {
        peers: TradePeers,
        packets: [Vec<protocol::Packet>; 2],
        reply: oneshot::Sender<bool>,
    },
    Abort {
        player: PlayerId,
        id: game::trade::TradeId,
        result: u8,
    },
    AddItem {
        player: PlayerId,
        index: u16,
        outbox: Outbox,
        id: game::trade::TradeId,
        candidate: TradeItemCandidate,
        target: u8,
        reply: oneshot::Sender<bool>,
    },
    SetZen {
        player: PlayerId,
        index: u16,
        outbox: Outbox,
        id: game::trade::TradeId,
        candidate: TradeBalanceCandidate,
        zen: u32,
        limit: u32,
    },
    Confirm {
        player: PlayerId,
        index: u16,
        outbox: Outbox,
        id: game::trade::TradeId,
        confirmed: bool,
        reply: oneshot::Sender<Option<TradeSubmissionPlan>>,
    },
    PublishInvite {
        player: PlayerId,
        index: u16,
        outbox: Outbox,
        reservation: TradeReservation,
        reply: oneshot::Sender<bool>,
    },
    Decline {
        player: PlayerId,
        index: u16,
        outbox: Outbox,
    },
    AcceptReserved {
        player: PlayerId,
        index: u16,
        outbox: Outbox,
        reservation: TradeReservation,
        reply: oneshot::Sender<bool>,
    },
    Peers {
        player: PlayerId,
        index: u16,
        outbox: Outbox,
        reply: oneshot::Sender<Option<TradePeers>>,
    },
    InviteBound {
        player: PlayerId,
        index: u16,
        outbox: Outbox,
        target: u16,
        reply: oneshot::Sender<bool>,
    },
    AcceptBound {
        player: PlayerId,
        index: u16,
        outbox: Outbox,
        reply: oneshot::Sender<bool>,
    },
    CancelBound {
        player: PlayerId,
        index: u16,
        outbox: Outbox,
        reply: oneshot::Sender<bool>,
    },
}

pub(super) fn ticks(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

impl WorldHandle {
    pub async fn publish_trade_invite(
        &self,
        player: PlayerId,
        index: u16,
        outbox: Outbox,
        reservation: TradeReservation,
    ) -> bool {
        let (reply, result) = oneshot::channel();
        if self
            .send(ToWorld::Trade(TradeCommand::PublishInvite {
                player,
                index,
                outbox,
                reservation,
                reply,
            }))
            .is_err()
        {
            return false;
        }
        result.await.unwrap_or(false)
    }
    pub fn decline_trade(&self, player: PlayerId, index: u16, outbox: Outbox) -> bool {
        self.send(ToWorld::Trade(TradeCommand::Decline { player, index, outbox }))
            .is_ok()
    }

    pub async fn accept_reserved_trade(
        &self,
        player: PlayerId,
        index: u16,
        outbox: Outbox,
        reservation: TradeReservation,
    ) -> bool {
        let (reply, result) = oneshot::channel();
        if self
            .send(ToWorld::Trade(TradeCommand::AcceptReserved {
                player,
                index,
                outbox,
                reservation,
                reply,
            }))
            .is_err()
        {
            return false;
        }
        result.await.unwrap_or(false)
    }

    pub async fn trade_peers(&self, player: PlayerId, index: u16, outbox: Outbox) -> Option<TradePeers> {
        let (reply, result) = oneshot::channel();
        self.send(ToWorld::Trade(TradeCommand::Peers {
            player,
            index,
            outbox,
            reply,
        }))
        .ok()?;
        result.await.ok()?
    }

    pub async fn invite_trade_bound(&self, player: PlayerId, index: u16, outbox: Outbox, target: u16) -> bool {
        let (reply, result) = oneshot::channel();
        if self
            .send(ToWorld::Trade(TradeCommand::InviteBound {
                player,
                index,
                outbox,
                target,
                reply,
            }))
            .is_err()
        {
            return false;
        }
        result.await.unwrap_or(false)
    }
    pub async fn accept_trade_bound(&self, player: PlayerId, index: u16, outbox: Outbox) -> bool {
        let (reply, result) = oneshot::channel();
        if self
            .send(ToWorld::Trade(TradeCommand::AcceptBound {
                player,
                index,
                outbox,
                reply,
            }))
            .is_err()
        {
            return false;
        }
        result.await.unwrap_or(false)
    }
    pub async fn cancel_trade_bound(&self, player: PlayerId, index: u16, outbox: Outbox) -> bool {
        let (reply, result) = oneshot::channel();
        if self
            .send(ToWorld::Trade(TradeCommand::CancelBound {
                player,
                index,
                outbox,
                reply,
            }))
            .is_err()
        {
            return false;
        }
        result.await.unwrap_or(false)
    }
}

impl Simulation {
    pub(super) fn handle_trade(&mut self, command: TradeCommand) {
        self.expire_party_invitations(Instant::now());
        match command {
            command @ (TradeCommand::MoveOffered { .. }
            | TradeCommand::AddItem { .. }
            | TradeCommand::SetZen { .. }
            | TradeCommand::Confirm { .. }
            | TradeCommand::Finish { .. }
            | TradeCommand::Abort { .. }) => self.handle_trade_offer(command),
            TradeCommand::PublishInvite {
                player,
                index,
                outbox,
                reservation,
                reply,
            } => {
                self.publish_reservation((player, index, outbox, reservation), reply);
            }
            TradeCommand::Decline { player, index, outbox } => self.decline_invite(player, index, &outbox),
            TradeCommand::AcceptReserved {
                player,
                index,
                outbox,
                reservation,
                reply,
            } => {
                self.accept_reservation((player, index, outbox, reservation), reply);
            }
            TradeCommand::Peers {
                player,
                index,
                outbox,
                reply,
            } => {
                let peers = self
                    .trade_peers(player, index, &outbox)
                    .or_else(|| self.settling_trade_peers(player, index, &outbox));
                let _ = reply.send(peers);
            }
            command @ (TradeCommand::InviteBound { .. } | TradeCommand::AcceptBound { .. }) => {
                self.handle_bound_trade(command)
            }
            TradeCommand::CancelBound {
                player,
                index,
                outbox,
                reply,
            } => {
                let cancelled = self.bound(player, index, &outbox) && self.cancel_trade(player);
                let _ = reply.send(cancelled);
            }
        }
    }

    fn handle_bound_trade(&mut self, command: TradeCommand) {
        match command {
            TradeCommand::InviteBound {
                player,
                index,
                outbox,
                target,
                reply,
            } => {
                self.invite_bound((player, index, outbox, target), reply);
            }
            TradeCommand::AcceptBound {
                player,
                index,
                outbox,
                reply,
            } => {
                self.accept_unmanaged((player, index, outbox), reply);
            }
            _ => unreachable!(),
        }
    }

    fn publish_reservation(
        &mut self,
        (player, index, outbox, reservation): (PlayerId, u16, Outbox, TradeReservation),
        reply: oneshot::Sender<bool>,
    ) {
        if reply.is_closed() {
            return;
        }
        let published = self.publish_invite(player, index, &outbox, reservation);
        if reply.send(published).is_err() && published {
            self.cancel_trade(player);
        }
    }

    fn accept_reservation(
        &mut self,
        (player, index, outbox, reservation): (PlayerId, u16, Outbox, TradeReservation),
        reply: oneshot::Sender<bool>,
    ) {
        if reply.is_closed() {
            return;
        }
        let accepted = self.accept_reserved(player, index, &outbox, reservation);
        if reply.send(accepted).is_err() && accepted {
            self.cancel_trade(player);
        }
    }

    fn accept_unmanaged(&mut self, (player, index, outbox): (PlayerId, u16, Outbox), reply: oneshot::Sender<bool>) {
        if reply.is_closed() {
            return;
        }
        let accepted =
            self.unmanaged_trade(player) && self.bound(player, index, &outbox) && self.accept_trade(player, index);
        if reply.send(accepted).is_err() && accepted {
            self.cancel_trade(player);
        }
    }

    fn publish_invite(&mut self, player: PlayerId, index: u16, outbox: &Outbox, reservation: TradeReservation) -> bool {
        let Some(peers) = self.trade_peers(player, index, outbox) else {
            return false;
        };
        if !self.trades.is_inviter(player)
            || !self.within_trade_view(peers.players[0], peers.players[1])
            || !Self::same_reservation(&peers, &reservation)
            || self.trade_invitations.contains_key(&player)
        {
            return false;
        }
        let Ok(packet) = (protocol::profiles::custom_1_02_09::game::TradeInvitation {
            name: reservation.people[0].name.clone(),
        })
        .write(self.limits.text_encoding) else {
            return false;
        };
        let sent = self
            .clients
            .get(&peers.players[1])
            .and_then(|client| client.connection())
            .is_some_and(|connection| connection.outbox.push(packet).is_ok());
        if !sent {
            self.cancel_trade(player);
            return false;
        }
        self.trade_invitations.insert(
            player,
            PublishedInvitation {
                people: reservation.people.clone(),
            },
        );
        true
    }

    fn decline_invite(&mut self, player: PlayerId, index: u16, outbox: &Outbox) {
        if !self.bound(player, index, outbox) {
            return;
        }
        let Some(players) = self.trades.participants(player) else {
            return;
        };
        if players[1] != player
            || !self.trade_invitations.contains_key(&players[0])
            || self.trades.decline(player).is_err()
        {
            return;
        }
        let Some(invitation) = self.trade_invitations.remove(&players[0]) else {
            return;
        };
        let person = &invitation.people[1];
        let packet = protocol::profiles::custom_1_02_09::game::TradeAnswerResult {
            result: 0,
            name: person.name.clone(),
            level: person.level,
            guild: 0,
        }
        .write(self.limits.text_encoding);
        if let Ok(packet) = packet
            && let Some(connection) = self.clients.get(&players[0]).and_then(|c| c.connection())
        {
            let _ = connection.outbox.push(packet);
        }
    }

    pub(super) fn trade_result(&self, players: [PlayerId; 2], result: u8) {
        let Ok(packet) = (protocol::profiles::custom_1_02_09::game::TradeResult { result }).write() else {
            return;
        };
        for player in players {
            if let Some(connection) = self.clients.get(&player).and_then(|client| client.connection()) {
                let _ = connection.outbox.push(packet.clone());
            }
        }
    }

    pub(super) fn same_reservation(peers: &TradePeers, reservation: &TradeReservation) -> bool {
        peers.id == reservation.id
            && peers.players == reservation.players
            && peers.links.iter().zip(&reservation.links).all(|(a, b)| a.same_link(b))
    }

    fn invite_bound(
        &mut self,
        (player, index, outbox, target): (PlayerId, u16, Outbox, u16),
        reply: oneshot::Sender<bool>,
    ) {
        if reply.is_closed() {
            return;
        }
        let peer = self.clients.iter().find_map(|(&id, client)| match &client.attachment {
            Attachment::Online(connection) if client.index.number() == target && !connection.outbox.is_closed() => {
                Some((id, connection.index))
            }
            _ => None,
        });
        if let Some((peer, _)) = peer
            && self.trade_connection_matches(player, index, &outbox)
            && peer != player
            && self.within_trade_view(player, peer)
            && self.reply_trade_busy(player, peer, &outbox)
        {
            let _ = reply.send(false);
            return;
        }
        let invited = self.bound(player, index, &outbox)
            && peer.is_some_and(|(peer, peer_index)| self.invite_trade(player, index, peer, peer_index));
        if reply.send(invited).is_err() && invited {
            self.cancel_trade(player);
        }
    }

    pub(super) fn trade_connection_matches(&self, player: PlayerId, index: u16, outbox: &Outbox) -> bool {
        self.clients.get(&player).is_some_and(|client| {
            matches!(&client.attachment, Attachment::Online(connection)
                if connection.index == index && !connection.outbox.is_closed()
                    && connection.outbox.same_connection(outbox))
        })
    }

    pub(super) fn trade_busy(&self, player: PlayerId) -> bool {
        self.trades.participants(player).is_some()
            || self.clients.get(&player).is_some_and(|client| {
                matches!(&client.attachment, Attachment::Online(connection) if connection.interaction.is_some())
            })
    }

    fn reply_trade_busy(&self, player: PlayerId, peer: PlayerId, outbox: &Outbox) -> bool {
        let busy = |player| self.trade_busy(player) || self.party_pending(player);
        let result = if busy(player) {
            3
        } else if busy(peer) {
            2
        } else {
            return false;
        };
        let Some(target) = self.clients.get(&peer) else {
            return false;
        };
        if let Ok(packet) = (protocol::profiles::custom_1_02_09::game::TradeAnswerResult {
            result,
            name: target.name.clone(),
            level: 0,
            guild: 0,
        })
        .write(self.limits.text_encoding)
        {
            let _ = outbox.push(packet);
        }
        true
    }

    fn unmanaged_trade(&self, player: PlayerId) -> bool {
        self.trades
            .participants(player)
            .is_some_and(|players| players.into_iter().all(|peer| self.unmanaged_player(peer)))
    }

    fn unmanaged_player(&self, player: PlayerId) -> bool {
        self.clients.get(&player).is_some_and(
            |client| matches!(&client.attachment, Attachment::Online(connection) if connection.trade_link.is_none()),
        )
    }

    pub(super) fn cancel_trade(&mut self, player: PlayerId) -> bool {
        let Some(players) = self.trades.participants(player) else {
            return false;
        };
        let id = self.trades.trade_id(player);
        if let Some(reservation) = self.trade_reservations.get(&players[0])
            && !reservation.lease.cancel()
        {
            return false;
        }
        if self.trades.cancel(player).is_err() && !id.is_some_and(|id| self.trades.finish(player, id).is_ok()) {
            return false;
        }
        let reservation = self.trade_reservations.remove(&players[0]);
        if self.trade_invitations.remove(&players[0]).is_some() {
            self.restore_cancelled_trade(players, reservation.as_ref(), 0);
        }
        true
    }

    pub(super) fn restore_cancelled_trade(
        &self,
        players: [PlayerId; 2],
        reservation: Option<&TradeReservation>,
        result: u8,
    ) {
        let Ok(result) = (protocol::profiles::custom_1_02_09::game::TradeResult { result }).write() else {
            return;
        };
        for (side, player) in players.into_iter().enumerate() {
            let mut packets = Vec::new();
            if let Some((inventory, zen)) = reservation.and_then(|reservation| reservation.restore[side].as_ref()) {
                // Wear goes on while the window is open, so the captured inventory may be old.
                packets.push(self.worn_inventory(player).unwrap_or_else(|| inventory.clone()));
                packets.extend(
                    (protocol::profiles::custom_1_02_09::game::ZenBalance { zen: *zen })
                        .write()
                        .ok(),
                );
            }
            packets.push(result.clone());
            if let Some(connection) = self.clients.get(&player).and_then(|client| client.connection()) {
                let _ = connection.outbox.push_all(packets);
            }
        }
    }

    fn accept_reserved(
        &mut self,
        player: PlayerId,
        index: u16,
        outbox: &Outbox,
        reservation: TradeReservation,
    ) -> bool {
        let Some(peers) = self.trade_peers(player, index, outbox) else {
            return false;
        };
        if !Self::same_reservation(&peers, &reservation)
            || player != peers.players[1]
            || !self.trade_invitations.contains_key(&peers.players[0])
        {
            return false;
        }
        let Some(packets) = self.acceptance_packets(&reservation) else {
            return false;
        };
        if !self.accept_trade(player, index) {
            return false;
        }
        self.trade_reservations.insert(peers.players[0], reservation);
        for (participant, packet) in peers.players.into_iter().zip(packets) {
            let sent = self
                .clients
                .get(&participant)
                .and_then(|c| c.connection())
                .is_some_and(|connection| connection.outbox.push(packet).is_ok());
            if !sent {
                self.cancel_trade(player);
                return false;
            }
        }
        true
    }

    fn acceptance_packets(&self, reservation: &TradeReservation) -> Option<[protocol::Packet; 2]> {
        let packet = |person: &crate::presence::TradePerson| {
            protocol::profiles::custom_1_02_09::game::TradeAnswerResult {
                result: 1,
                name: person.name.clone(),
                level: person.level,
                guild: 0,
            }
            .write(self.limits.text_encoding)
            .ok()
        };
        Some([packet(&reservation.people[1])?, packet(&reservation.people[0])?])
    }

    pub(super) fn trade_peers(&self, player: PlayerId, index: u16, outbox: &Outbox) -> Option<TradePeers> {
        if !self.bound(player, index, outbox) {
            return None;
        }
        let players = self.trades.participants(player)?;
        let link = |player| {
            let client = self.clients.get(&player)?;
            let Attachment::Online(connection) = &client.attachment else {
                return None;
            };
            let link = connection.trade_link.as_ref()?;
            (!connection.outbox.is_closed() && link.is_online()).then(|| link.clone())
        };
        Some(TradePeers {
            id: self.trades.trade_id(player)?,
            players,
            links: [link(players[0])?, link(players[1])?],
            lease: self
                .trade_reservations
                .get(&players[0])
                .map(|reservation| reservation.lease.clone()),
            outboxes: Some([
                self.clients.get(&players[0])?.connection()?.outbox.clone(),
                self.clients.get(&players[1])?.connection()?.outbox.clone(),
            ]),
        })
    }

    fn settling_trade_peers(&self, player: PlayerId, index: u16, outbox: &Outbox) -> Option<TradePeers> {
        let players = self.trades.participants(player)?;
        let reservation = self.trade_reservations.get(&players[0])?;
        let side = players.iter().position(|&participant| participant == player)?;
        let (original_index, original_outbox) = &reservation.connections[side];
        if !reservation.lease.is_sealed()
            || index != *original_index
            || !outbox.same_connection(original_outbox)
            || !outbox.is_closed()
        {
            return None;
        }
        Some(TradePeers {
            id: reservation.id,
            players,
            links: reservation.links.clone(),
            lease: Some(reservation.lease.clone()),
            outboxes: None,
        })
    }

    fn bound(&self, player: PlayerId, index: u16, outbox: &Outbox) -> bool {
        self.available_for_trade(player, index) && self.clients.get(&player).is_some_and(|client| {
            matches!(&client.attachment, Attachment::Online(connection) if connection.outbox.same_connection(outbox))
        })
    }

    pub(super) fn available_for_trade(&self, player: PlayerId, index: u16) -> bool {
        let Some(client) = self.clients.get(&player) else {
            return false;
        };
        let Attachment::Online(connection) = &client.attachment else {
            return false;
        };
        connection.index == index
            && !connection.outbox.is_closed()
            && connection.interaction.is_none()
            && !connection.vault_selecting
            && connection.relocation.try_lock().is_ok()
            && !self.ground_holds.contains_key(&player)
            && !self.is_dead(player)
    }

    fn within_trade_view(&self, from: PlayerId, to: PlayerId) -> bool {
        if !self.sees(from, to) || !self.sees(to, from) {
            return false;
        }
        match (self.position(from), self.position(to)) {
            (Some(a), Some(b)) => {
                a.map == b.map && a.cell.x.abs_diff(b.cell.x) <= 2 && a.cell.y.abs_diff(b.cell.y) <= 2
            }
            _ => false,
        }
    }

    pub(super) fn invite_trade(&mut self, from: PlayerId, from_index: u16, to: PlayerId, to_index: u16) -> bool {
        if !self.available_for_trade(from, from_index)
            || !self.available_for_trade(to, to_index)
            || !self.within_trade_view(from, to)
            || self.party_pending(from)
            || self.party_pending(to)
        {
            return false;
        }
        let deadline = ticks(self.now.saturating_add(self.limits.trade_invite_duration));
        if self.trades.invite(from, to, deadline).is_err() {
            return false;
        }
        for player in [from, to] {
            self.stop_reserved_walk(player);
        }
        true
    }

    fn accept_trade(&mut self, player: PlayerId, index: u16) -> bool {
        let Some([from, to]) = self.trades.participants(player) else {
            return false;
        };
        let Some(from_index) = self.clients.get(&from).and_then(|c| match &c.attachment {
            Attachment::Online(c) => Some(c.index),
            _ => None,
        }) else {
            return false;
        };
        if !self.available_for_trade(player, index) {
            return false;
        }
        if !self.available_for_trade(from, from_index) || !self.within_trade_view(from, to) {
            self.cancel_trade(player);
            return false;
        }
        self.trades.accept_invite(player, ticks(self.now)).is_ok()
    }
}
