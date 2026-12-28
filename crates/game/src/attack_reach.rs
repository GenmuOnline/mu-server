//! How far a basic attack reaches, which depends on the kind of weapon held.

use std::num::NonZeroU8;

use crate::ammunition::Ammunition;

/// The kind of weapon that fixes the reach.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WeaponReach {
    /// Bare hands and every other melee weapon.
    #[default]
    Hand,
    /// Spears, which hit from a little farther.
    Spear,
    /// Bows, which shoot arrows.
    Bow,
    /// Crossbows, which shoot bolts at the same reach.
    Crossbow,
}

impl WeaponReach {
    /// Classifies the equipped client item types in their respective hands.
    pub fn from_hands(right: Option<(u8, u8)>, left: Option<(u8, u8)>) -> Self {
        if matches!(left, Some((4, 0..=6 | 17 | 20 | 21))) {
            return Self::Bow;
        }
        match right {
            Some((4, 8..=14 | 16 | 18 | 19 | 22..)) => Self::Crossbow,
            Some((3, _)) => Self::Spear,
            _ => Self::Hand,
        }
    }

    /// Which projectile this kind of weapon needs to strike.
    pub fn ammunition(self) -> Option<Ammunition> {
        match self {
            Self::Hand | Self::Spear => None,
            Self::Bow => Some(Ammunition::Arrow),
            Self::Crossbow => Some(Ammunition::Bolt),
        }
    }
}

/// Reach of each kind of weapon, a straight line in tenths of a cell.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AttackReachRules {
    /// Bare hands and every other melee weapon.
    pub hand: NonZeroU8,
    /// Spears.
    pub spear: NonZeroU8,
    /// Bows and crossbows.
    pub bow: NonZeroU8,
}

impl AttackReachRules {
    /// The reach of this kind of weapon.
    pub fn of(self, weapon: WeaponReach) -> u8 {
        match weapon {
            WeaponReach::Hand => self.hand.get(),
            WeaponReach::Spear => self.spear.get(),
            WeaponReach::Bow | WeaponReach::Crossbow => self.bow.get(),
        }
    }
}
