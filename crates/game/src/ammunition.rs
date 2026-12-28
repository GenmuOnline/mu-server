//! Arrows and bolts spent by ranged weapons.

use thiserror::Error;

use crate::WeaponReach;
use crate::items::ItemDefinition;

const RIGHT_HAND: u8 = 0;
const LEFT_HAND: u8 = 1;
const BOW_GROUP: u8 = 4;
const BOLT: u8 = 7;
const ARROW: u8 = 15;

/// The ranged weapon has nothing to shoot.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
#[error("there is no ammunition for the weapon")]
pub struct NoAmmunition;

/// Which projectile a weapon needs for a physical attack.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Ammunition {
    /// A bow uses an arrow held in the right hand.
    Arrow,
    /// A crossbow uses a bolt held in the left hand.
    Bolt,
}

/// What a hand holds, with the units it has in play, which may be ahead of the stored durability.
#[derive(Clone, Copy, Debug)]
pub struct Weapon<'a> {
    /// The catalog entry of the item.
    pub definition: &'a ItemDefinition,
    /// Units or durability left now.
    pub units: u8,
}

/// One projectile to spend before the hit is rolled.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Shot {
    /// Equipment slot holding the ammunition.
    pub slot: u8,
    /// Units left; zero destroys the item.
    pub remaining: u8,
}

impl Shot {
    /// A planned shot tells which projectile its hand spends.
    pub fn ammunition(self) -> Option<Ammunition> {
        match self.slot {
            RIGHT_HAND => Some(Ammunition::Arrow),
            LEFT_HAND => Some(Ammunition::Bolt),
            _ => None,
        }
    }
}

/// Reads the same weapon class that fixes attack reach.
pub fn weapon_reach(right: Option<Weapon<'_>>, left: Option<Weapon<'_>>) -> WeaponReach {
    let identity = |item: Weapon<'_>| (item.definition.client.group, item.definition.client.number);
    WeaponReach::from_hands(right.map(identity), left.map(identity))
}

/// Finds the ammunition an attack spends, or `None` when neither hand holds a ranged weapon.
pub fn plan_shot(right: Option<Weapon<'_>>, left: Option<Weapon<'_>>) -> Result<Option<Shot>, NoAmmunition> {
    let (slot, held, needed) = match weapon_reach(right, left).ammunition() {
        Some(Ammunition::Arrow) => (RIGHT_HAND, right, ARROW),
        Some(Ammunition::Bolt) => (LEFT_HAND, left, BOLT),
        None => return Ok(None),
    };
    let ammunition = held.filter(|item| is(*item, needed)).ok_or(NoAmmunition)?;
    let remaining = ammunition.units.checked_sub(1).ok_or(NoAmmunition)?;
    Ok(Some(Shot { slot, remaining }))
}

fn is(item: Weapon<'_>, number: u8) -> bool {
    item.definition.client.group == BOW_GROUP && item.definition.client.number == number
}
