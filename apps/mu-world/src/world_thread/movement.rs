use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::sync::{Mutex, MutexGuard, PoisonError};

use game::{Direction, Fact, Path, PlayerId, World};
use runtime::Outbox;
use tokio::sync::mpsc::UnboundedSender;

use super::attack::{self, Actor, AttackRequest, Swing};
use super::{ToWorld, WorldGone};

struct Available {
    index: u16,
    outbox: Outbox,
    slots: usize,
}

pub(super) enum Movement {
    Walk(Path),
    Turn(Direction),
    Attack(Swing),
}

/// A movement request occupies a slot until the world takes it for a turn.
#[derive(Default)]
pub(super) struct MovementSlots(Mutex<BTreeMap<PlayerId, Available>>);

impl MovementSlots {
    fn players(&self) -> MutexGuard<'_, BTreeMap<PlayerId, Available>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn connect(&self, player: PlayerId, index: u16, outbox: &Outbox, limit: NonZeroUsize) {
        self.players().insert(
            player,
            Available {
                index,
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
        if matches!(message,
            ToWorld::WalkFrom { player_index, .. }
            | ToWorld::TurnFrom { player_index, .. }
            | ToWorld::Attack(AttackRequest { player_index, .. })
            if player_index != available.index)
        {
            return Ok(());
        }
        if available.slots == 0 {
            available.outbox.close_for_full_inbox();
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

pub(super) fn apply(world: &mut World, actor: Actor<'_>, movement: Movement, facts: &mut Vec<Fact>) -> bool {
    let (player, now) = (actor.player, actor.now);
    match movement {
        Movement::Walk(path) => {
            let from = world.where_is(player);
            let has_steps = !path.steps.is_empty();
            world.walk(player, path, now, facts);
            (has_steps || from != world.where_is(player))
                && !facts
                    .iter()
                    .any(|fact| matches!(fact, Fact::WalkRefused { player: refused, .. } if *refused == player))
        }
        Movement::Turn(facing) => {
            world.turn(player, facing, facts);
            false
        }
        Movement::Attack(swing) => {
            attack::resolve(world, actor, swing, facts);
            false
        }
    }
}
