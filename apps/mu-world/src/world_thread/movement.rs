use std::collections::{BTreeMap, VecDeque};
use std::num::NonZeroUsize;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use game::{Cell, Direction, Fact, Path, PlayerId, World};
use runtime::Outbox;
use tokio::sync::mpsc::UnboundedSender;

use super::PaidProjectile;
use super::area::{AreaRequest, QueuedArea};
use super::arming::LooseRequest;
use super::attack::{self, Actor, AttackRequest, Swing};
use super::cast::{self, CastRequest, QueuedCast};
use super::teleport::Jump;
use super::{ToWorld, WorldGone, WorldHandle};

struct Available {
    index: u16,
    outbox: Outbox,
    slots: usize,
}

pub(super) enum Movement {
    Walk(Path, Option<Duration>),
    Turn(Direction),
    Attack(Swing),
    Teleport(Jump),
    Cast(QueuedCast),
    Area(QueuedArea),
    /// The held skill whose ammunition is spent.
    Loose {
        announced: bool,
        projectile: PaidProjectile,
    },
}

impl Movement {
    /// A spent shot, or a list of hits, which only an already paid announcement admits.
    pub(super) fn is_paid(&self) -> bool {
        match self {
            Self::Loose { .. } => true,
            Self::Area(queued) => queued.is_list(),
            _ => false,
        }
    }
}

/// A movement request occupies a slot until the world takes it for a turn.
pub(super) struct MovementSlots {
    players: Mutex<BTreeMap<PlayerId, Available>>,
    started: tokio::time::Instant,
}

impl Default for MovementSlots {
    fn default() -> Self {
        Self {
            players: Mutex::default(),
            started: tokio::time::Instant::now(),
        }
    }
}

impl WorldHandle {
    pub(crate) fn movement_time(&self) -> Duration {
        self.movements
            .upgrade()
            .map_or(Duration::ZERO, |slots| slots.started.elapsed())
    }
}

impl MovementSlots {
    fn players(&self) -> MutexGuard<'_, BTreeMap<PlayerId, Available>> {
        self.players.lock().unwrap_or_else(PoisonError::into_inner)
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
            return undelivered(inbox, message);
        };
        if matches!(message,
            ToWorld::WalkFrom { player_index, .. }
            | ToWorld::TurnFrom { player_index, .. }
            | ToWorld::Teleport { player_index, .. }
            | ToWorld::Attack(AttackRequest { player_index, .. })
            | ToWorld::Cast(CastRequest { player_index, .. })
            | ToWorld::ArmedCast {
                request: CastRequest { player_index, .. },
                ..
            }
            | ToWorld::Area(AreaRequest { player_index, .. })
            | ToWorld::Loose(LooseRequest { player_index, .. })
            if player_index != available.index)
        {
            return undelivered(inbox, message);
        }
        if available.slots == 0 {
            available.outbox.close_for_full_inbox();
            return undelivered(inbox, message);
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

/// A shot that gets no turn still changes the hand it emptied, which is already stored.
fn undelivered(inbox: &UnboundedSender<ToWorld>, message: ToWorld) -> Result<(), WorldGone> {
    match message {
        ToWorld::Attack(AttackRequest {
            player,
            emptied: Some(change),
            ..
        })
        | ToWorld::Loose(LooseRequest {
            player,
            emptied: Some(change),
            ..
        }) => inbox
            .send(ToWorld::EquipmentChanged { player, change })
            .map_err(|_| WorldGone),
        _ => Ok(()),
    }
}

pub(super) fn walk_arrivals(
    world: &World,
    pending: &BTreeMap<PlayerId, VecDeque<Movement>>,
    now: Duration,
) -> BTreeMap<PlayerId, (Cell, Cell, Direction)> {
    pending
        .iter()
        .filter_map(|(&player, queued)| {
            let Movement::Walk(path, Some(received)) = queued.front()? else {
                return None;
            };
            Some((player, world.arrival_with_replacement(player, path, (*received, now))?))
        })
        .collect()
}

pub(super) fn show_walk_arrivals(facts: &mut [Fact], arrivals: &BTreeMap<PlayerId, (Cell, Cell, Direction)>) {
    if arrivals.is_empty() {
        return;
    }
    for fact in facts {
        let Fact::Appeared { who, .. } = fact else {
            continue;
        };
        for sighting in who {
            if let Some(&(cell, target, heading)) = arrivals.get(&sighting.player)
                && sighting.cell == cell
            {
                sighting.target = target;
                sighting.facing = heading;
            }
        }
    }
}

pub(super) fn apply(world: &mut World, actor: Actor<'_>, movement: Movement, facts: &mut Vec<Fact>) -> bool {
    let (player, now) = (actor.player, actor.now);
    match movement {
        Movement::Walk(path, received) => {
            let from = world.where_is(player);
            let has_steps = !path.steps.is_empty();
            let first_fact = facts.len();
            world.walk_received(player, path, (received.unwrap_or(now), now), facts);
            let refused = facts[first_fact..]
                .iter()
                .any(|fact| matches!(fact, Fact::WalkRefused { player: refused, .. } if *refused == player));
            if refused {
                let refusals = world.walk_refusals(player);
                if refusals.is_power_of_two() {
                    tracing::info!(?player, refusals, "walk requests refused");
                }
            }
            !refused && (has_steps || from != world.where_is(player))
        }
        Movement::Turn(facing) => {
            world.turn(player, facing, facts);
            false
        }
        Movement::Attack(swing) => {
            attack::resolve(world, actor, swing, facts);
            false
        }
        Movement::Cast(queued) => {
            cast::resolve(world, actor, queued, facts);
            false
        }
        // The simulation settles these movements itself.
        Movement::Area(_) | Movement::Loose { .. } | Movement::Teleport(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use game::{CombatAttributes, CountedHands, WeaponReach};

    use super::*;
    use crate::world_thread::EquipmentChange;

    fn bare() -> CombatAttributes {
        CombatAttributes {
            level: 1,
            right_hand: [1, 2],
            left_hand: [1, 2],
            counted_hands: CountedHands::Left,
            reach: WeaponReach::Hand,
            magic_damage: [1, 2],
            energy: 10,
            magic_rise: 0,
            attack_rating: 1,
            defense: 1,
            dodge: 1,
            attack_speed: 1,
            magic_speed: 1,
            attack_interval_speed: 1,
            critical_rate: 0,
            excellent_rate: 0,
            damage_reduction: 0,
            damage_reflect: 0,
            equipment_recovery: Default::default(),
            zen_bonus_percent: 0,
            damage_bonus: 0,
            ammunition_damage: None,
            resistances: [0; 4],
            substitutions: Default::default(),
            max_health: 1.0,
            max_mana: 1.0,
            max_ag: 1,
        }
    }

    #[test]
    fn a_swing_of_a_lost_connection_still_empties_the_hand() {
        let slots = MovementSlots::default();
        let (inbox, mut received) = tokio::sync::mpsc::unbounded_channel();
        let player = PlayerId::default();
        let attack = ToWorld::Attack(AttackRequest {
            player,
            player_index: 1,
            target: 5,
            action: 0x78,
            facing: Direction::West,
            received: Instant::now(),
            aimed: None,
            weapon: game::WeaponReach::Hand,
            projectile: None,
            hold: None,
            emptied: Some(EquipmentChange {
                equipment: [0; 17],
                changes: Vec::new(),
                attributes: bare(),
                skills: Vec::new(),
            }),
        });

        slots.send(&inbox, player, attack).expect("the world listens");

        let sent = received.try_recv().expect("the change of the hand");
        assert!(matches!(sent, ToWorld::EquipmentChanged { player: changed, .. } if changed == player));
        assert!(received.try_recv().is_err());
    }
}
