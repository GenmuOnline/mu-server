//! Whom a monster goes after and what it does about them. Walking and hitting happen elsewhere.

use std::time::Duration;

use crate::{Attribute, Cell, Emotion, MonsterKind, PlayerId, Terrain};

mod pursuit;
mod reaction;
mod sight;

pub use reaction::Blow;

const NOTICED_TURNS: u8 = 30;
const BLOCKED_TURNS: u8 = 10;
const INTERRUPTED_TURNS: u8 = 1;
// Species from this attack type on reach further than their catalog range.
const LONG_REACH_TYPES: u16 = 100;
const LONG_REACH_BONUS: u8 = 2;
// Attribute 0 never acts; summons, attribute 100, hunt monsters rather than players.
const NEVER_HUNT_PLAYERS: [Attribute; 2] = [Attribute(0), Attribute(100)];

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

/// A player in the monster's direct view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Candidate {
    /// The player's identity.
    pub player: PlayerId,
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
    fn living(&self, player: PlayerId) -> Option<Candidate> {
        self.in_view
            .iter()
            .copied()
            .find(|seen| seen.player == player && seen.standing != Standing::Dead)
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
    /// Resolve one hit on this player.
    Strike(PlayerId),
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
    target: Option<PlayerId>,
    mood: Mood,
}

impl Mind {
    /// Whom the monster is after.
    pub fn target(&self) -> Option<PlayerId> {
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

    /// Stops the monster deciding for its next turns, whether or not it has a quarry.
    pub fn interrupt(&mut self) {
        self.mood = Mood::Interrupted {
            turns: INTERRUPTED_TURNS,
        };
    }

    /// Takes one decision. Call it only when the monster's previous wait has passed.
    pub fn turn(&mut self, hunter: &Hunter<'_>, around: &Surroundings<'_>, tempo: &Tempo) -> Turn {
        let quarry = self.target.and_then(|player| around.living(player));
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
            self.mood = Mood::Alert { turns: NOTICED_TURNS };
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
            self.mood = Mood::Alert { turns: NOTICED_TURNS };
            Action::Hold
        } else if quarry.standing == Standing::Teleporting {
            Action::Hold
        } else {
            Action::Strike(quarry.player)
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
        self.mood = Mood::Blocked { turns: BLOCKED_TURNS };
        Turn::untimed(Action::Detour(emotion))
    }
}

/// The closest live player inside the view range, on safe ground or not, keeping the first of equal distances.
fn nearest_prey(hunter: &Hunter<'_>, around: &Surroundings<'_>) -> Option<PlayerId> {
    if NEVER_HUNT_PLAYERS.contains(&hunter.kind.attribute) {
        return None;
    }
    around
        .in_view
        .iter()
        .filter(|seen| seen.standing == Standing::Alive)
        .map(|seen| (sight::distance(hunter.cell, seen.cell), seen.player))
        .filter(|&(distance, _)| distance < u32::from(hunter.kind.view_range))
        .min_by_key(|&(distance, _)| distance)
        .map(|(_, player)| player)
}

fn reach(kind: &MonsterKind) -> u8 {
    if kind.attack_type < LONG_REACH_TYPES {
        kind.attack_range
    } else {
        kind.attack_range.saturating_add(LONG_REACH_BONUS)
    }
}

fn reaches(hunter: &Hunter<'_>, cell: Cell) -> bool {
    sight::distance(hunter.cell, cell) <= u32::from(reach(hunter.kind))
}
