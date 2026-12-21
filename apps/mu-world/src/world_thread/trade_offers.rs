use game::PlayerId;
use protocol::{Packet, profiles::custom_1_02_09::game as wire};
use runtime::Outbox;
use tokio::sync::oneshot;

use super::trade::TradeSubmissionPlan;
use super::{Simulation, ToWorld, TradeBalanceCandidate, TradeCommand, TradeItemCandidate, WorldHandle};

impl WorldHandle {
    pub async fn finish_trade(&self, peers: super::TradePeers, packets: [Vec<Packet>; 2]) -> bool {
        let (reply, result) = oneshot::channel();
        if self
            .send(ToWorld::Trade(TradeCommand::Finish { peers, packets, reply }))
            .is_err()
        {
            return false;
        }
        result.await.unwrap_or(false)
    }

    pub fn abort_trade(&self, player: PlayerId, id: game::trade::TradeId) -> bool {
        self.abort_trade_with_result(player, id, 0)
    }

    pub(crate) fn abort_trade_with_result(&self, player: PlayerId, id: game::trade::TradeId, result: u8) -> bool {
        self.send(ToWorld::Trade(TradeCommand::Abort { player, id, result }))
            .is_ok()
    }

    pub async fn move_offered_item(
        &self,
        actor: (PlayerId, u16, Outbox),
        id: game::trade::TradeId,
        request: wire::MoveItem,
    ) -> bool {
        let (reply, result) = oneshot::channel();
        if self
            .send(ToWorld::Trade(TradeCommand::MoveOffered {
                player: actor.0,
                index: actor.1,
                outbox: actor.2,
                id,
                source: request.source_slot,
                target_container: request.target_container,
                target: request.target_slot,
                cursor: request.item,
                reply,
            }))
            .is_err()
        {
            return false;
        }
        result.await.unwrap_or(false)
    }

    pub async fn offer_trade_item(
        &self,
        actor: (PlayerId, u16, Outbox),
        id: game::trade::TradeId,
        candidate: TradeItemCandidate,
        target: u8,
    ) -> bool {
        let (reply, result) = oneshot::channel();
        if self
            .send(ToWorld::Trade(TradeCommand::AddItem {
                player: actor.0,
                index: actor.1,
                outbox: actor.2,
                id,
                candidate,
                target,
                reply,
            }))
            .is_err()
        {
            return false;
        }
        result.await.unwrap_or(false)
    }

    pub fn offer_trade_zen(
        &self,
        actor: (PlayerId, u16, Outbox),
        id: game::trade::TradeId,
        candidate: TradeBalanceCandidate,
        (zen, limit): (u32, u32),
    ) -> bool {
        self.send(ToWorld::Trade(TradeCommand::SetZen {
            player: actor.0,
            index: actor.1,
            outbox: actor.2,
            id,
            candidate,
            zen,
            limit,
        }))
        .is_ok()
    }

    pub async fn confirm_trade(
        &self,
        actor: (PlayerId, u16, Outbox),
        id: game::trade::TradeId,
        confirmed: bool,
    ) -> Option<TradeSubmissionPlan> {
        let (reply, result) = oneshot::channel();
        self.send(ToWorld::Trade(TradeCommand::Confirm {
            player: actor.0,
            index: actor.1,
            outbox: actor.2,
            id,
            confirmed,
            reply,
        }))
        .ok()?;
        result.await.ok().flatten()
    }
}

fn trade_move_packets(
    target_container: u8,
    source: u8,
    target: u8,
    wire: &[u8],
) -> Option<(protocol::Packet, Vec<protocol::Packet>)> {
    let Ok(own) = (wire::MoveItemResult {
        result: target_container,
        slot: target,
        item: wire.to_vec(),
    })
    .write() else {
        return None;
    };
    let Ok(remove) = (wire::TradeItemRemove { slot: source }).write() else {
        return None;
    };
    let mut peer = vec![remove];
    if target_container == 1 {
        let Ok(add) = (wire::TradeItemAdd {
            slot: target,
            item: wire.to_vec(),
        })
        .write() else {
            return None;
        };
        peer.push(add);
    }
    Some((own, peer))
}

impl Simulation {
    pub(super) fn handle_trade_offer(&mut self, command: TradeCommand) {
        match command {
            command @ TradeCommand::MoveOffered { .. } => self.handle_move_offered(command),
            TradeCommand::Finish { peers, packets, reply } => {
                let finished = self.finish_trade_submission(peers, packets);
                let _ = reply.send(finished);
            }
            TradeCommand::Abort { player, id, result } => self.abort_trade_submission_with_result(player, id, result),
            TradeCommand::AddItem {
                player,
                index,
                outbox,
                id,
                candidate,
                target,
                reply,
            } => {
                if reply.is_closed() {
                    return;
                }
                let applied = self.add_trade_item((player, index, &outbox), id, candidate, target);
                if reply.send(applied).is_err() && applied {
                    self.cancel_trade(player);
                }
            }
            TradeCommand::SetZen {
                player,
                index,
                outbox,
                id,
                candidate,
                zen,
                limit,
            } => {
                self.set_trade_zen((player, index, &outbox), id, candidate, (zen, limit));
            }
            TradeCommand::Confirm {
                player,
                index,
                outbox,
                id,
                confirmed,
                reply,
            } => {
                self.reply_trade_confirmation((player, index, &outbox), id, confirmed, reply);
            }
            _ => {}
        }
    }

    fn handle_move_offered(&mut self, command: TradeCommand) {
        match command {
            TradeCommand::MoveOffered {
                player,
                index,
                outbox,
                id,
                source,
                target_container,
                target,
                cursor,
                reply,
            } => {
                if reply.is_closed() {
                    return;
                }
                let applied =
                    self.move_trade_item((player, index, &outbox), id, (source, target_container, target, cursor));
                if reply.send(applied).is_err() && applied {
                    self.cancel_trade(player);
                }
            }
            _ => unreachable!(),
        }
    }

    fn reply_trade_confirmation(
        &mut self,
        actor: (PlayerId, u16, &Outbox),
        id: game::trade::TradeId,
        confirmed: bool,
        reply: tokio::sync::oneshot::Sender<Option<TradeSubmissionPlan>>,
    ) {
        if reply.is_closed() {
            return;
        }
        let plan = self.confirm_trade_offer(actor, id, confirmed);
        if let Err(Some(plan)) = reply.send(plan) {
            self.abort_trade_submission(actor.0, plan.id);
        }
    }

    fn trade_actor(
        &self,
        (player, index, outbox): (PlayerId, u16, &Outbox),
        id: game::trade::TradeId,
    ) -> Option<([PlayerId; 2], usize)> {
        let peers = self.trade_peers(player, index, outbox)?;
        let reservation = self.trade_reservations.get(&peers.players[0])?;
        if peers.id != id || !Self::same_reservation(&peers, reservation) {
            return None;
        }
        Some((peers.players, usize::from(peers.players[1] == player)))
    }

    fn add_trade_item(
        &mut self,
        actor: (PlayerId, u16, &Outbox),
        id: game::trade::TradeId,
        candidate: TradeItemCandidate,
        target: u8,
    ) -> bool {
        let Some((players, side)) = self.trade_actor(actor, id) else {
            return false;
        };
        let Ok(position) = game::Grid::offer().position(target) else {
            return false;
        };
        let Ok(own) = (wire::MoveItemResult {
            result: 1,
            slot: target,
            item: candidate.bytes.to_vec(),
        })
        .write() else {
            return false;
        };
        let Ok(peer) = (wire::TradeItemAdd {
            slot: target,
            item: candidate.bytes.to_vec(),
        })
        .write() else {
            return false;
        };
        let approvals = self.trades.approvals(actor.0).unwrap_or([false; 2]);
        let item = game::trade::OfferedItem {
            id: candidate.id,
            state: candidate.snapshot,
            position,
            size: candidate.size,
        };
        if self.trades.add_item(actor.0, item).is_err() {
            return false;
        }
        if let Some(reservation) = self.trade_reservations.get_mut(&players[0]) {
            reservation.restore[side].get_or_insert(candidate.restore);
        }
        if !self.reset_trade_approvals(players, approvals) {
            self.cancel_trade(actor.0);
            return false;
        }
        if !self.send_trade_packets(players[side], vec![own]) || !self.send_trade_packets(players[1 - side], vec![peer])
        {
            self.cancel_trade(actor.0);
            return false;
        }
        true
    }

    fn move_trade_item(
        &mut self,
        actor: (PlayerId, u16, &Outbox),
        id: game::trade::TradeId,
        (source, target_container, target, cursor): (u8, u8, u8, Vec<u8>),
    ) -> bool {
        let Some((players, side)) = self.trade_actor(actor, id) else {
            return false;
        };
        let Ok(source_pos) = game::Grid::offer().position(source) else {
            return false;
        };
        let Some(item) = self
            .trades
            .offer(actor.0)
            .and_then(|offer| offer.items.iter().find(|item| item.position == source_pos))
            .cloned()
        else {
            return false;
        };
        if !crate::presence::item_cursor_matches(&cursor, &item.state.wire) {
            return false;
        }
        let target_pos = if target_container == 1 {
            game::Grid::offer().position(target).ok()
        } else {
            None
        };
        if target_container == 1 && target_pos.is_none() {
            return false;
        }
        if target_container == 0 && target != item.state.source_slot {
            return false;
        }
        if target_container > 1 {
            return false;
        }
        let Some((own, peer)) = trade_move_packets(target_container, source, target, &item.state.wire) else {
            return false;
        };
        let approvals = self.trades.approvals(actor.0).unwrap_or([false; 2]);
        let changed = target_pos != Some(source_pos);
        let result = match target_pos {
            Some(position) => self.trades.move_item(actor.0, item.id, position),
            None => self.trades.remove_item(actor.0, item.id).map(|_| ()),
        };
        if result.is_err() {
            return false;
        }
        if changed && !self.reset_trade_approvals(players, approvals) {
            self.cancel_trade(actor.0);
            return false;
        }
        if !self.send_trade_packets(players[side], vec![own]) || !self.send_trade_packets(players[1 - side], peer) {
            self.cancel_trade(actor.0);
            return false;
        }
        true
    }

    fn set_trade_zen(
        &mut self,
        actor: (PlayerId, u16, &Outbox),
        id: game::trade::TradeId,
        candidate: TradeBalanceCandidate,
        (zen, limit): (u32, u32),
    ) {
        let Some((players, side)) = self.trade_actor(actor, id) else {
            return;
        };
        if zen > limit || zen > candidate.zen {
            return;
        }
        let own = [
            wire::ZenBalance { zen: candidate.zen }.write(),
            wire::TradeZenResult.write(),
        ];
        let peer = wire::TradePeerZen { zen }.write();
        let ([Ok(balance), Ok(result)], Ok(peer)) = (own, peer) else {
            return;
        };
        let old = self.trades.offer(actor.0).map(|offer| offer.zen);
        let approvals = self.trades.approvals(actor.0).unwrap_or([false; 2]);
        if self.trades.offer_zen(actor.0, zen).is_err() {
            return;
        }
        if old != Some(zen) {
            if let Some(reservation) = self.trade_reservations.get_mut(&players[0]) {
                reservation.restore[side].get_or_insert((candidate.inventory, candidate.zen));
            }
            if !self.reset_trade_approvals(players, approvals) {
                self.cancel_trade(actor.0);
                return;
            }
        }
        if !self.send_trade_packets(players[side], vec![balance, result])
            || !self.send_trade_packets(players[1 - side], vec![peer])
        {
            self.cancel_trade(actor.0);
        }
    }

    fn confirm_trade_offer(
        &mut self,
        actor: (PlayerId, u16, &Outbox),
        id: game::trade::TradeId,
        confirmed: bool,
    ) -> Option<TradeSubmissionPlan> {
        let (players, side) = self.trade_actor(actor, id)?;
        if !confirmed {
            self.trades.unconfirm(actor.0).ok()?;
            let packet = wire::TradeConfirmation { state: 0 }.write().ok()?;
            self.send_trade_packets(players[1 - side], vec![packet]);
            return None;
        }
        let packet = wire::TradeConfirmation { state: 1 }.write().ok()?;
        let plan = self.trades.confirm(actor.0).ok()?;
        if !self.send_trade_packets(players[1 - side], vec![packet]) {
            if let Some(plan) = &plan {
                self.abort_trade_submission(actor.0, plan.id);
            } else {
                self.cancel_trade(actor.0);
            }
            return None;
        }
        plan
    }

    fn reset_trade_approvals(&self, players: [PlayerId; 2], approvals: [bool; 2]) -> bool {
        for side in 0..2 {
            let mut packets = Vec::new();
            if approvals[side]
                && let Ok(packet) = (wire::TradeConfirmation { state: 2 }).write()
            {
                packets.push(packet);
            }
            if approvals[1 - side]
                && let Ok(packet) = (wire::TradeConfirmation { state: 0 }).write()
            {
                packets.push(packet);
            }
            if !self.send_trade_packets(players[side], packets) {
                return false;
            }
        }
        true
    }

    fn finish_trade_submission(&mut self, peers: super::TradePeers, packets: [Vec<Packet>; 2]) -> bool {
        let Some(reservation) = self.trade_reservations.get(&peers.players[0]) else {
            return false;
        };
        if !Self::same_reservation(&peers, reservation) || self.trades.trade_id(peers.players[0]) != Some(peers.id) {
            return false;
        }
        if self.trades.finish(peers.players[0], peers.id).is_err() {
            return false;
        }
        let online = peers.players.into_iter().zip(&peers.links).all(|(player, link)| {
            self.clients
                .get(&player)
                .is_some_and(|client| match &client.attachment {
                    super::Attachment::Online(connection) => {
                        !connection.outbox.is_closed()
                            && connection
                                .trade_link
                                .as_ref()
                                .is_some_and(|current| current.same_link(link))
                    }
                    _ => false,
                })
        });
        let sent = online
            && peers
                .players
                .into_iter()
                .zip(packets)
                .all(|(player, packets)| self.send_trade_packets(player, packets));
        if !sent {
            peers
                .players
                .into_iter()
                .filter_map(|player| self.clients.get(&player).and_then(|client| client.connection()))
                .for_each(|connection| connection.outbox.close());
        }
        self.trade_invitations.remove(&peers.players[0]);
        self.trade_reservations.remove(&peers.players[0]);
        sent
    }

    fn abort_trade_submission(&mut self, player: PlayerId, id: game::trade::TradeId) {
        self.abort_trade_submission_with_result(player, id, 0);
    }

    fn abort_trade_submission_with_result(&mut self, player: PlayerId, id: game::trade::TradeId, result: u8) {
        let Some(players) = self.trades.participants(player) else {
            return;
        };
        if self.trades.finish(player, id).is_err() {
            return;
        }
        let reservation = self.trade_reservations.remove(&players[0]);
        if self.trade_invitations.remove(&players[0]).is_some() {
            self.restore_cancelled_trade(players, reservation.as_ref(), result);
        }
    }

    fn send_trade_packets(&self, player: PlayerId, packets: Vec<Packet>) -> bool {
        self.clients
            .get(&player)
            .and_then(|client| client.connection())
            .is_some_and(|connection| connection.outbox.push_all(packets).is_ok())
    }
}
