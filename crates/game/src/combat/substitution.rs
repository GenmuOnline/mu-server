use std::num::NonZeroU32;

use crate::Dice;
use crate::skills::SkillKey;

const CRYSTAL_SWORD_SIDES: NonZeroU32 = NonZeroU32::MIN.saturating_add(19);

/// Equipment that turns a plain swing into an ailing one.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Substitutions {
    /// A worn transformation ring of the eighth form.
    pub transformation_eight: bool,
    /// A Crystal Sword in either hand.
    pub crystal_sword: bool,
}

/// Target resistances, zero for none.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Resistances {
    /// Against ice.
    pub ice: u8,
    /// Against poison.
    pub poison: u8,
}

/// Ailments already running on a target.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Ailments {
    /// Poisoned.
    pub poison: bool,
    /// Frozen.
    pub ice: bool,
}

/// A state a swing puts on its target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Ailment {
    /// Drains life over time.
    Poison,
    /// Slows actions and steps.
    Ice,
}

/// A skill that replaces a plain swing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Spell {
    /// The poison skill.
    Poison,
    /// The ice skill.
    Ice,
}

impl Spell {
    /// The key of the skill it stands for, whether or not the catalog has it yet.
    pub(crate) fn key(self) -> SkillKey {
        SkillKey(match self {
            Self::Poison => "poison".to_owned(),
            Self::Ice => "ice".to_owned(),
        })
    }
}

impl Substitutions {
    /// The skill that replaces the swing and the state it puts on the target, both before accuracy.
    pub(super) fn roll(
        self,
        resistances: Resistances,
        running: Ailments,
        dice: &mut dyn Dice,
    ) -> (Option<Spell>, Option<Ailment>) {
        // The sword is rolled after the ring and replaces its skill.
        let frozen = self.crystal_sword && dice.roll(CRYSTAL_SWORD_SIDES) == 0;
        let (spell, ailment, resistance, running) = match (frozen, self.transformation_eight) {
            (true, _) => (Spell::Ice, Ailment::Ice, resistances.ice, running.ice),
            (false, true) => (Spell::Poison, Ailment::Poison, resistances.poison, running.poison),
            (false, false) => return (None, None),
        };
        let ailment = (!running && overcomes(resistance, dice)).then_some(ailment);
        (Some(spell), ailment)
    }
}

/// No resistance needs no roll; otherwise one in `resistance + 1` gets through.
fn overcomes(resistance: u8, dice: &mut dyn Dice) -> bool {
    resistance == 0 || dice.roll(NonZeroU32::MIN.saturating_add(resistance.into())) == 0
}
