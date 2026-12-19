use std::time::Duration;

use game::PlayerId;
use tokio::sync::oneshot;

use super::{Attachment, Simulation, ToWorld, WorldHandle};

pub enum TradeCommand {
    Invite {
        from: PlayerId,
        from_index: u16,
        to: PlayerId,
        to_index: u16,
        reply: oneshot::Sender<bool>,
    },
    Accept {
        player: PlayerId,
        index: u16,
        reply: oneshot::Sender<bool>,
    },
    Cancel {
        player: PlayerId,
        index: u16,
        reply: oneshot::Sender<bool>,
    },
}

pub(super) fn ticks(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

impl WorldHandle {
    pub async fn invite_trade(&self, from: PlayerId, from_index: u16, to: PlayerId, to_index: u16) -> bool {
        let (reply, result) = oneshot::channel();
        if self
            .send(ToWorld::Trade(TradeCommand::Invite {
                from,
                from_index,
                to,
                to_index,
                reply,
            }))
            .is_err()
        {
            return false;
        }
        result.await.unwrap_or(false)
    }

    pub async fn accept_trade(&self, player: PlayerId, index: u16) -> bool {
        let (reply, result) = oneshot::channel();
        if self
            .send(ToWorld::Trade(TradeCommand::Accept { player, index, reply }))
            .is_err()
        {
            return false;
        }
        result.await.unwrap_or(false)
    }
    pub async fn cancel_trade(&self, player: PlayerId, index: u16) -> bool {
        let (reply, result) = oneshot::channel();
        if self
            .send(ToWorld::Trade(TradeCommand::Cancel { player, index, reply }))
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
            TradeCommand::Invite {
                from,
                from_index,
                to,
                to_index,
                reply,
            } => {
                if reply.is_closed() {
                    return;
                }
                let invited = self.invite_trade(from, from_index, to, to_index);
                if reply.send(invited).is_err() && invited {
                    let _ = self.trades.cancel(from);
                }
            }
            TradeCommand::Accept { player, index, reply } => {
                if reply.is_closed() {
                    return;
                }
                let accepted = self.accept_trade(player, index);
                if reply.send(accepted).is_err() && accepted {
                    let _ = self.trades.cancel(player);
                }
            }
            TradeCommand::Cancel { player, index, reply } => {
                let cancelled = self.available_for_trade(player, index) && self.trades.cancel(player).is_ok();
                let _ = reply.send(cancelled);
            }
        }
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
            let _ = self.trades.cancel(player);
            return false;
        }
        self.trades.accept_invite(player, ticks(self.now)).is_ok()
    }
}
