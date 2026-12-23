//! How far a basic attack reaches, which depends on the kind of weapon held.

use std::num::NonZeroU8;

/// The kind of weapon that fixes the reach.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WeaponReach {
    /// Bare hands and every other melee weapon.
    #[default]
    Hand,
    /// Spears, which hit from a little farther.
    Spear,
    /// Bows and crossbows.
    Bow,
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
            WeaponReach::Bow => self.bow.get(),
        }
    }
}
