use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::sync::{Mutex, MutexGuard, PoisonError};

use game::PlayerId;
use runtime::Outbox;
use tokio::sync::mpsc::UnboundedSender;

use super::{ToWorld, WorldGone};

struct Available {
    outbox: Outbox,
    slots: usize,
}

/// A walk occupies a slot from submission until the world takes it for a turn.
#[derive(Default)]
pub(super) struct WalkSlots(Mutex<BTreeMap<PlayerId, Available>>);

impl WalkSlots {
    fn players(&self) -> MutexGuard<'_, BTreeMap<PlayerId, Available>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn connect(&self, player: PlayerId, outbox: &Outbox, limit: NonZeroUsize) {
        self.players().insert(
            player,
            Available {
                outbox: outbox.clone(),
                slots: limit.get(),
            },
        );
    }

    pub(super) fn disconnect(&self, player: PlayerId) {
        self.players().remove(&player);
    }

    pub(super) fn send(
        &self,
        inbox: &UnboundedSender<ToWorld>,
        player: PlayerId,
        message: ToWorld,
    ) -> Result<(), WorldGone> {
        let mut players = self.players();
        let Some(available) = players.get_mut(&player) else {
            return Ok(());
        };
        if available.slots == 0 {
            available.outbox.close();
            return Ok(());
        }
        inbox.send(message).map_err(|_| WorldGone)?;
        available.slots -= 1;
        Ok(())
    }

    pub(super) fn release(&self, player: PlayerId, count: usize) {
        if let Some(available) = self.players().get_mut(&player) {
            available.slots += count;
        }
    }
}
