use std::time::Duration;

use game::PlayerId;
use runtime::Outbox;
use tokio::sync::oneshot;

use super::{Attachment, Simulation, ToWorld, TradeLink, TradeReservation, WorldHandle};

pub struct TradePeers {
    pub id: game::trade::TradeId,
    pub players: [PlayerId; 2],
    pub links: [TradeLink; 2],
}

pub enum TradeCommand {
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
        match command {
            TradeCommand::AcceptReserved {
                player,
                index,
                outbox,
                reservation,
                reply,
            } => {
                if reply.is_closed() {
                    return;
                }
                let accepted = self.accept_reserved(player, index, &outbox, reservation);
                if reply.send(accepted).is_err() && accepted {
                    self.cancel_trade(player);
                }
            }
            TradeCommand::Peers {
                player,
                index,
                outbox,
                reply,
            } => {
                let _ = reply.send(self.trade_peers(player, index, &outbox));
            }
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
                if reply.is_closed() {
                    return;
                }
                let unmanaged = self.unmanaged_trade(player);
                let accepted = unmanaged && self.bound(player, index, &outbox) && self.accept_trade(player, index);
                if reply.send(accepted).is_err() && accepted {
                    self.cancel_trade(player);
                }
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

    fn invite_bound(
        &mut self,
        (player, index, outbox, target): (PlayerId, u16, Outbox, u16),
        reply: oneshot::Sender<bool>,
    ) {
        if reply.is_closed() {
            return;
        }
        let peer = self.clients.iter().find_map(|(&id, client)| match &client.attachment {
            Attachment::Online(connection) if connection.index == target && !connection.outbox.is_closed() => Some(id),
            _ => None,
        });
        let invited = self.bound(player, index, &outbox)
            && peer.is_some_and(|peer| self.invite_trade(player, index, peer, target));
        if reply.send(invited).is_err() && invited {
            self.cancel_trade(player);
        }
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
        if self.trades.cancel(player).is_err() {
            return false;
        }
        self.trade_reservations.remove(&players[0]);
        true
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
        if peers.id != reservation.id
            || peers.players != reservation.players
            || !peers.links.iter().zip(&reservation.links).all(|(a, b)| a.same_link(b))
        {
            return false;
        }
        if !self.accept_trade(player, index) {
            return false;
        }
        self.trade_reservations.insert(peers.players[0], reservation);
        true
    }

    fn trade_peers(&self, player: PlayerId, index: u16, outbox: &Outbox) -> Option<TradePeers> {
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
        })
    }

    fn bound(&self, player: PlayerId, index: u16, outbox: &Outbox) -> bool {
        self.available_for_trade(player, index) && self.clients.get(&player).is_some_and(|client| {
            matches!(&client.attachment, Attachment::Online(connection) if connection.outbox.same_connection(outbox))
        })
    }

    fn available_for_trade(&self, player: PlayerId, index: u16) -> bool {
        let Some(client) = self.clients.get(&player) else {
            return false;
        };
        let Attachment::Online(connection) = &client.attachment else {
            return false;
        };
        connection.index == index
            && !connection.outbox.is_closed()
            && connection.interaction.is_none()
            && connection.relocation.try_lock().is_ok()
            && !self.ground_holds.contains_key(&player)
    }

    fn nearby(&self, from: PlayerId, to: PlayerId) -> bool {
        match (self.position(from), self.position(to)) {
            (Some(a), Some(b)) => {
                a.map == b.map && a.cell.x.abs_diff(b.cell.x) <= 2 && a.cell.y.abs_diff(b.cell.y) <= 2
            }
            _ => false,
        }
    }

    fn invite_trade(&mut self, from: PlayerId, from_index: u16, to: PlayerId, to_index: u16) -> bool {
        if !self.available_for_trade(from, from_index)
            || !self.available_for_trade(to, to_index)
            || !self.nearby(from, to)
        {
            return false;
        }
        let deadline = ticks(self.now.saturating_add(self.limits.trade_invite_duration));
        if self.trades.invite(from, to, deadline).is_err() {
            return false;
        }
        for player in [from, to] {
            if let Some(pending) = self.pending.remove(&player) {
                self.movements.release(player, pending.len());
            }
            let mut facts = Vec::new();
            self.world.stop_walking(player, &mut facts);
            self.send_facts(facts, None);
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
        if !self.available_for_trade(from, from_index) || !self.nearby(from, to) {
            self.cancel_trade(player);
            return false;
        }
        self.trades.accept_invite(player, ticks(self.now)).is_ok()
    }
}
