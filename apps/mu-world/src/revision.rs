//! The rates and rules in force, replaced as a whole while the world runs.

use std::path::PathBuf;
use std::sync::Arc;

use game::{KillRates, ProgressionRules};
use tokio::sync::watch;

use crate::characters::classes::Classes;
use crate::monster_experience::MonsterExperienceRule;
use crate::move_command::MoveService;
use crate::vault_fee::VaultFees;

/// Everything an operation takes before it first waits, and keeps until it ends.
pub(crate) struct GameRevision {
    /// Grows with each publication, so a candidate prepared over an older one can be told apart.
    pub(crate) number: u64,
    pub(crate) rates: KillRates,
    /// Each module's path and text in the order they were read.
    pub(crate) sources: Vec<(PathBuf, String)>,
    pub(crate) classes: Classes,
    pub(crate) moves: Option<MoveService>,
    pub(crate) vault_fees: VaultFees,
    /// The rule of the deaths confirmed while this revision is in force.
    pub(crate) experience: Arc<MonsterExperienceRule>,
    /// With the points of each level, for those same deaths.
    pub(crate) progression: Option<ProgressionRules>,
}

/// The one revision that new operations take.
pub(crate) struct Published(watch::Sender<Arc<GameRevision>>);

impl Published {
    pub(crate) fn new(first: GameRevision) -> Arc<Self> {
        Arc::new(Self(watch::Sender::new(Arc::new(first))))
    }

    pub(crate) fn current(&self) -> Arc<GameRevision> {
        Arc::clone(&self.0.borrow())
    }

    pub(crate) fn replace(&self, next: Arc<GameRevision>) {
        self.0.send_replace(next);
    }
}
