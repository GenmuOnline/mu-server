//! Whom a monster goes after and what it does about them. Walking and hitting happen elsewhere.

use std::num::{NonZeroU8, NonZeroU32};
use std::time::Duration;

use crate::monster::SUMMON;
use crate::{Attribute, Cell, Emotion, MonsterId, MonsterKind, PlayerId, Terrain};

mod pursuit;
mod reaction;
mod sight;

pub(crate) use pursuit::heel;
pub use reaction::Blow;
pub(crate) use sight::distance;

// Species from this attack type on reach further than their catalog range.
const LONG_REACH_TYPES: u16 = 100;
const LONG_REACH_BONUS: u8 = 2;
const NEVER_ACTS: Attribute = Attribute(0);

/// The counters and odds used by a world's monsters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EngagementRules {
    /// Counter when a monster notices a quarry.
    pub noticed_turns: NonZeroU8,
    /// Counter when a hit puts a monster on alert.
    pub hit_turns: NonZeroU8,
    /// Counter when the way to a quarry is blocked.
    pub blocked_turns: NonZeroU8,
    /// Counter when a wounded monster flees.
    pub flee_turns: NonZeroU8,
    /// Counter when a blow interrupts a monster.
    pub interrupted_turns: NonZeroU8,
    /// A resting monster stays in place on face zero of this roll.
    pub rest_one_in: NonZeroU32,
    /// An invoker's monster turns on its neighboring attacker on face zero of this roll.
    pub summon_neighbor_one_in: NonZeroU32,
    /// Smallest hit that can interrupt a monster.
    pub interrupt_min_damage: NonZeroU32,
    /// A qualifying hit interrupts on face zero of this roll.
    pub interrupt_one_in: NonZeroU32,
}

impl Default for EngagementRules {
    fn default() -> Self {
        Self {
            noticed_turns: NonZeroU8::MIN.saturating_add(29),
            hit_turns: NonZeroU8::MIN.saturating_add(9),
            blocked_turns: NonZeroU8::MIN.saturating_add(9),
            flee_turns: NonZeroU8::MIN.saturating_add(1),
            interrupted_turns: NonZeroU8::MIN,
            rest_one_in: NonZeroU32::MIN.saturating_add(1),
            summon_neighbor_one_in: NonZeroU32::MIN.saturating_add(2),
            interrupt_min_damage: NonZeroU32::MIN.saturating_add(4),
            interrupt_one_in: NonZeroU32::MIN.saturating_add(25),
        }
    }
}

/// Whom a monster can go after.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Quarry {
    /// A character.
    Player(PlayerId),
    /// The player life a summon was pointed at.
    Opponent(crate::PlayerCombatTarget),
    /// A summon, or what a summon goes after.
    Monster(MonsterId),
}

/// Whether a player can be fought at all.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Standing {
    /// Alive and in the world, connected or not.
    Alive,
    /// Dead and not yet back.
    Dead,
    /// In the middle of a teleport.
    Teleporting,
    /// A game master, never noticed, though a hit from afar still turns a monster on them.
    GameMaster,
}

/// Somebody the monster can see.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Candidate {
    /// Who it is.
    pub quarry: Quarry,
    /// Current position.
    pub cell: Cell,
    /// Whether they can be fought.
    pub standing: Standing,
}

/// The monster taking a turn.
#[derive(Clone, Copy, Debug)]
pub struct Hunter<'a> {
    /// Its species.
    pub kind: &'a MonsterKind,
    /// Current position.
    pub cell: Cell,
    /// End of the last route it was given.
    pub destination: Cell,
    /// Whether that route is still being walked.
    pub walking: bool,
    /// Where it was born.
    pub birthplace: Cell,
    /// How far from its birthplace its spawn lets it go.
    pub spawn_distance: u8,
}

/// What surrounds the monster.
#[derive(Clone, Copy, Debug)]
pub struct Surroundings<'a> {
    /// The map's fixed terrain.
    pub terrain: &'a Terrain,
    /// The monster's bounded reverse view list, in slot order; see `World::monster_observers`.
    pub in_view: &'a [Candidate],
}

impl Surroundings<'_> {
    fn living(&self, quarry: Quarry) -> Option<Candidate> {
        self.in_view
            .iter()
            .copied()
            .find(|seen| seen.quarry == quarry && seen.standing != Standing::Dead)
    }
}

/// How long each kind of turn holds the next one back; attacks use the species interval.
#[derive(Clone, Copy, Debug)]
pub struct Tempo {
    /// After ordering a chase.
    pub chase: Duration,
    /// While giving up on a walled off quarry.
    pub blocked: Duration,
    /// After ordering a flight.
    pub flee: Duration,
}

/// The passing state of a monster's temper, with the turns it still lasts.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Mood {
    /// Nothing on its mind.
    #[default]
    Calm,
    /// Noticed or hit someone, so its spawn distance no longer holds it.
    Alert {
        /// Turns left.
        turns: u8,
    },
    /// Backing away from its quarry.
    Fleeing {
        /// Turns left.
        turns: u8,
    },
    /// Stopped by a wall between it and its quarry.
    Blocked {
        /// Turns left.
        turns: u8,
    },
    /// Stunned by a hit; a route already given goes on.
    Interrupted {
        /// Turns left.
        turns: u8,
    },
}

impl Mood {
    /// What the destination rule makes of this mood.
    pub fn emotion(self) -> Emotion {
        match self {
            Self::Alert { .. } => Emotion::Provoked,
            Self::Calm | Self::Fleeing { .. } | Self::Blocked { .. } | Self::Interrupted { .. } => Emotion::Calm,
        }
    }

    // A mood ends on the turn that finds its count already spent.
    fn tick(self) -> Self {
        let less = |turns: u8| turns.checked_sub(1);
        let next = match self {
            Self::Calm => None,
            Self::Alert { turns } => less(turns).map(|turns| Self::Alert { turns }),
            Self::Fleeing { turns } => less(turns).map(|turns| Self::Fleeing { turns }),
            Self::Blocked { turns } => less(turns).map(|turns| Self::Blocked { turns }),
            Self::Interrupted { turns } => less(turns).map(|turns| Self::Interrupted { turns }),
        };
        next.unwrap_or_default()
    }
}

/// What the caller has to do with the monster this turn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    /// Nobody was being fought: roam as an idle monster, whoever was just noticed.
    Rest,
    /// Stay put.
    Hold,
    /// Let the current route go on.
    KeepWalking,
    /// Resolve one hit on this quarry.
    Strike(Quarry),
    /// Walk toward this cell.
    Chase(Cell),
    /// No way to the quarry: roam with this emotion, and call `lose_target` if a route was chosen.
    Detour(Emotion),
    /// Stop any route.
    Halt,
    /// Walk away toward this cell.
    Flee(Cell),
}

/// The outcome of a monster's turn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Turn {
    /// What to do now.
    pub action: Action,
    /// Wait before the next decision; `None` keeps the wait already in force.
    pub delay: Option<Duration>,
}

impl Turn {
    fn untimed(action: Action) -> Self {
        Self { action, delay: None }
    }

    fn lasting(action: Action, delay: Duration) -> Self {
        Self {
            action,
            delay: Some(delay),
        }
    }
}

/// What a monster remembers between turns. A reborn monster starts from the default.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Mind {
    target: Option<Quarry>,
    mood: Mood,
    pub(crate) rules: EngagementRules,
}

impl Mind {
    /// Starts without a quarry or mood, with the selected engagement rules.
    pub fn with_rules(rules: EngagementRules) -> Self {
        Self {
            target: None,
            mood: Mood::Calm,
            rules,
        }
    }

    /// Whom the monster is after.
    pub fn target(&self) -> Option<Quarry> {
        self.target
    }

    /// Its current temper.
    pub fn mood(&self) -> Mood {
        self.mood
    }

    /// Forgets the quarry, as when the monster wanders off.
    pub fn lose_target(&mut self) {
        self.target = None;
    }

    /// Goes after a quarry somebody else chose, unless it already has one.
    pub fn take(&mut self, quarry: Quarry) {
        if self.target.is_none() {
            self.target = Some(quarry);
            self.mood = Mood::Alert {
                turns: self.rules.noticed_turns.get(),
            };
        }
    }

    /// Stops the monster deciding for its next turns, whether or not it has a quarry.
    pub fn interrupt(&mut self) {
        self.mood = Mood::Interrupted {
            turns: self.rules.interrupted_turns.get(),
        };
    }

    /// Takes one decision. Call it only when the monster's previous wait has passed.
    pub fn turn(&mut self, hunter: &Hunter<'_>, around: &Surroundings<'_>, tempo: &Tempo) -> Turn {
        let quarry = self.target.and_then(|quarry| around.living(quarry));
        let mood = self.mood;
        self.mood = mood.tick();
        match (mood, quarry) {
            (Mood::Interrupted { .. }, _) => Turn::lasting(Action::Hold, tempo.blocked),
            // A spent temper leaves the quarry behind on the following turn.
            (Mood::Calm, _) | (_, None) => self.rest(hunter, around),
            (Mood::Blocked { .. }, Some(_)) => Turn::lasting(Action::Halt, tempo.blocked),
            (Mood::Fleeing { .. }, Some(quarry)) => {
                Turn::lasting(Action::Flee(pursuit::retreat(hunter, quarry.cell)), tempo.flee)
            }
            (Mood::Alert { .. }, Some(_)) if hunter.walking => Turn::untimed(Action::KeepWalking),
            (Mood::Alert { .. }, Some(quarry)) if reaches(hunter, quarry.cell) => self.attack(hunter, around, quarry),
            (Mood::Alert { .. }, Some(quarry)) => self.chase(hunter, around, quarry, tempo),
        }
    }

    fn rest(&mut self, hunter: &Hunter<'_>, around: &Surroundings<'_>) -> Turn {
        self.lose_target();
        self.mood = Mood::Calm;
        if let Some(noticed) = nearest_prey(hunter, around) {
            self.target = Some(noticed);
            self.mood = Mood::Alert {
                turns: self.rules.noticed_turns.get(),
            };
        }
        Turn::untimed(Action::Rest)
    }

    /// A quarry on safe ground is dropped here, within reach and with no wall between.
    fn attack(&mut self, hunter: &Hunter<'_>, around: &Surroundings<'_>, quarry: Candidate) -> Turn {
        if !sight::no_wall(around.terrain, hunter.cell, quarry.cell) {
            return Turn::untimed(Action::Hold);
        }
        let action = if around.terrain.is_safe(quarry.cell) {
            self.lose_target();
            self.mood = Mood::Alert {
                turns: self.rules.noticed_turns.get(),
            };
            Action::Hold
        } else if quarry.standing == Standing::Teleporting {
            Action::Hold
        } else {
            Action::Strike(quarry.quarry)
        };
        Turn::lasting(action, hunter.kind.attack_interval)
    }

    fn chase(&mut self, hunter: &Hunter<'_>, around: &Surroundings<'_>, quarry: Candidate, tempo: &Tempo) -> Turn {
        let emotion = self.mood.emotion();
        let Some(goal) = pursuit::goal(hunter, around.terrain, quarry, emotion) else {
            return Turn::untimed(Action::Detour(emotion));
        };
        if sight::no_wall(around.terrain, hunter.cell, goal) {
            return Turn::lasting(Action::Chase(goal), tempo.chase);
        }
        self.mood = Mood::Blocked {
            turns: self.rules.blocked_turns.get(),
        };
        Turn::untimed(Action::Detour(emotion))
    }
}

/// The closest live prey in view range, safe ground or not, first of equals; summons hunt only monsters.
fn nearest_prey(hunter: &Hunter<'_>, around: &Surroundings<'_>) -> Option<Quarry> {
    if hunter.kind.attribute == NEVER_ACTS {
        return None;
    }
    let summoned = hunter.kind.attribute == SUMMON;
    around
        .in_view
        .iter()
        .filter(|seen| seen.standing == Standing::Alive)
        .filter(|seen| !summoned || matches!(seen.quarry, Quarry::Monster(_)))
        .map(|seen| (sight::distance(hunter.cell, seen.cell), seen.quarry))
        .filter(|&(distance, _)| distance < u32::from(hunter.kind.view_range))
        .min_by_key(|&(distance, _)| distance)
        .map(|(_, quarry)| quarry)
}

pub(crate) fn reach(kind: &MonsterKind) -> u8 {
    if kind.attack_type < LONG_REACH_TYPES {
        kind.attack_range
    } else {
        kind.attack_range.saturating_add(LONG_REACH_BONUS)
    }
}

fn reaches(hunter: &Hunter<'_>, cell: Cell) -> bool {
    sight::distance(hunter.cell, cell) <= u32::from(reach(hunter.kind))
}
