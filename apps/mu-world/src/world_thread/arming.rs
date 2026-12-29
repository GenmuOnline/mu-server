//! What a skill that shoots needs from the session: what the hands hold, and a second step once it is spent.

use game::ammunition::{NoAmmunition, Shot};
use game::{CastRefusal, PlayerId};
use tokio::sync::oneshot;

use super::cast::report_cast;
use super::{EquipmentChange, PaidProjectile};
use crate::combat::PlayerCombat;

/// What the hands held when the session sent a skill.
pub struct Arming {
    pub shot: Result<Option<Shot>, NoAmmunition>,
    /// Answered when the skill waits for its ammunition; dropped when there is nothing to spend.
    pub held: Option<oneshot::Sender<()>>,
}

impl Arming {
    /// Neither hand holds a ranged weapon.
    pub(super) fn bare() -> Self {
        Self {
            shot: Ok(None),
            held: None,
        }
    }
}

/// Read when the skill takes effect, since the bow may be taken off after the session sends it.
pub(super) fn wears_a_bow(combat: &PlayerCombat) -> bool {
    combat.attributes().reach.ammunition().is_some()
}

/// The ammunition of a held skill is spent and stored.
pub struct LooseRequest {
    pub player: PlayerId,
    pub player_index: u16,
    /// The hand whose last ammunition was spent; it changes even if the skill is dropped.
    pub emptied: Option<EquipmentChange>,
    /// The weapon and ammunition grade confirmed by storage.
    pub projectile: PaidProjectile,
    /// An area announcement tells what it cost before it is shown.
    pub announced: bool,
}

/// Asks the session for the ammunition of a skill the world holds, or passes on what already happened.
pub(super) fn unless_held<T>(
    held: oneshot::Sender<()>,
    result: Result<Option<T>, CastRefusal>,
    keep_weapon: impl FnOnce(),
) -> Option<T> {
    let outcome = result.inspect_err(report_cast).ok()?;
    if outcome.is_none() {
        keep_weapon();
        let _ = held.send(());
    }
    outcome
}
