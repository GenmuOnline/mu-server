use std::num::NonZeroU16;

/// Whom a damaging area skill can select on its own.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AutomaticAreaTargets {
    /// Only monsters are selected.
    MonstersOnly,
    /// Monsters and players who can be attacked are selected.
    MonstersAndPlayers,
}

/// Rules for combat between players on ordinary maps.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VersusRules {
    /// Both players must have reached this level.
    pub minimum_level: NonZeroU16,
    /// Which targets automatic area selection considers.
    pub automatic_area_targets: AutomaticAreaTargets,
}
