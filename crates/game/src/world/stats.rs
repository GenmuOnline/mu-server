//! Free points spent on the attributes of a character in the world.

use thiserror::Error;

use super::{PlayerId, World};

/// An attribute that takes free points.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stat {
    /// Strength.
    Strength,
    /// Agility.
    Agility,
    /// Vitality.
    Vitality,
    /// Energy.
    Energy,
    /// Command, which only some classes have.
    Command,
}

impl Stat {
    /// The attribute the client names with this code, when it takes points.
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Strength),
            1 => Some(Self::Agility),
            2 => Some(Self::Vitality),
            3 => Some(Self::Energy),
            4 => Some(Self::Command),
            _ => None,
        }
    }

    /// The code the client knows the attribute by.
    pub fn code(self) -> u8 {
        match self {
            Self::Strength => 0,
            Self::Agility => 1,
            Self::Vitality => 2,
            Self::Energy => 3,
            Self::Command => 4,
        }
    }
}

/// The attributes of a character that take free points.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stats {
    /// Strength.
    pub strength: u16,
    /// Agility.
    pub agility: u16,
    /// Vitality.
    pub vitality: u16,
    /// Energy.
    pub energy: u16,
    /// Command; absent for a class that has none.
    pub command: Option<u16>,
}

impl Stats {
    /// The value a point would raise, when the class has the attribute.
    fn value(&mut self, stat: Stat) -> Option<&mut u16> {
        match stat {
            Stat::Strength => Some(&mut self.strength),
            Stat::Agility => Some(&mut self.agility),
            Stat::Vitality => Some(&mut self.vitality),
            Stat::Energy => Some(&mut self.energy),
            Stat::Command => self.command.as_mut(),
        }
    }
}

/// What a spent point left.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StatAdded {
    /// Attribute that rose.
    pub stat: Stat,
    /// Every attribute after the point.
    pub stats: Stats,
    /// Points still free.
    pub unspent_stat_points: u16,
}

/// Why a point was not spent; nothing changed.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum StatRefusal {
    /// The player is not in the world.
    #[error("the player is not in the world")]
    Absent,
    /// The host never described the character or the maximum.
    #[error("the attributes of the character are unknown")]
    Unrecorded,
    /// There is no free point.
    #[error("there are no free points")]
    NoPoints,
    /// The class of the character has no command.
    #[error("the class has no command")]
    NoCommand,
    /// The attribute is at the maximum of the generation.
    #[error("the attribute is at its maximum")]
    Maximum,
}

impl World {
    /// Sets the highest value a point can raise an attribute to.
    pub fn set_maximum_stat_value(&mut self, maximum: u16) {
        self.maximum_stat_value = Some(maximum);
    }

    /// Records the attributes of a character in the world; `false` when it is absent.
    pub fn set_stats(&mut self, player: PlayerId, stats: Stats) -> bool {
        let map = self
            .player_maps
            .get(player)
            .and_then(|number| self.maps.get_mut(number));
        let Some(character) = map.and_then(|map| map.players.get_mut(player)) else {
            return false;
        };
        character.stats = Some(stats);
        true
    }

    /// The attributes of a character in the world, when they were recorded.
    pub fn stats(&self, player: PlayerId) -> Option<Stats> {
        let map = self.maps.get(self.player_maps.get(player)?)?;
        map.players.get(player)?.stats
    }

    /// Spends one free point on an attribute, or changes nothing.
    pub fn add_stat_point(&mut self, player: PlayerId, stat: Stat) -> Result<StatAdded, StatRefusal> {
        let map = self
            .player_maps
            .get(player)
            .and_then(|number| self.maps.get_mut(number));
        let character = map
            .and_then(|map| map.players.get_mut(player))
            .ok_or(StatRefusal::Absent)?;
        let maximum = self.maximum_stat_value.ok_or(StatRefusal::Unrecorded)?;
        let (Some(progress), Some(stats)) = (&mut character.progress, &mut character.stats) else {
            return Err(StatRefusal::Unrecorded);
        };
        let left = progress
            .unspent_stat_points
            .checked_sub(1)
            .ok_or(StatRefusal::NoPoints)?;
        let value = stats.value(stat).ok_or(StatRefusal::NoCommand)?;
        // A stored value may already be above the maximum; it is kept.
        if *value >= maximum {
            return Err(StatRefusal::Maximum);
        }
        *value += 1;
        progress.unspent_stat_points = left;
        Ok(StatAdded {
            stat,
            stats: *stats,
            unspent_stat_points: left,
        })
    }
}
