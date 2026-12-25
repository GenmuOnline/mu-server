//! The world's rule for the base experience of a monster death.

use std::num::NonZeroU32;
use std::path::Path;
use std::time::Duration;

use game::{Dice, ExperienceProposal, ExperienceShare, PlayerId};
use muna::{ExperienceDivision, ListenerError, Module, MonsterExperience, MonsterExperienceProposal};
use thiserror::Error;

use crate::config::MonsterExperienceLimits;
use crate::luau_module::{Scripts, limits};

mod request;
mod startup;
#[cfg(test)]
pub(crate) mod tests;
mod worker;

pub(crate) use request::{ExperienceRequest, Participant, RequestError};
pub(crate) use worker::{Job, Reply, Ticket, spawn as spawn_worker};

/// The module of `scripts/` that holds the rule, which each world must have.
const MODULE: &str = "monster_experience";
/// The raw draws of the rule run from 0 to 32,767.
const DRAW_SIDES: NonZeroU32 = NonZeroU32::MIN.saturating_add(32_767);

pub(crate) struct MonsterExperienceRule {
    module: Module,
    budget: MonsterExperienceLimits,
    /// Class keys of the generation, which the rule receives as objects.
    classes: Vec<String>,
}

/// The rule of the world cannot be used.
#[derive(Debug, Error)]
pub(crate) enum LoadError {
    #[error("{name}: {reason}")]
    Source { name: String, reason: String },
    #[error("{name}: the execution deadline is out of range")]
    Deadline { name: String },
    #[error(transparent)]
    Compile(#[from] muna::Error),
    #[error(transparent)]
    Registration(#[from] ListenerError),
}

/// One death got no proposal.
#[derive(Debug, Error)]
pub(crate) enum EvaluationError {
    #[error("the execution deadline is out of range")]
    Deadline,
    #[error(transparent)]
    Rule(#[from] ListenerError),
    #[error("the request has no recipient for an ordinal")]
    UnknownRecipient,
    #[error("the proposal has a party total without recipients")]
    TotalWithoutRecipients,
}

impl MonsterExperienceRule {
    pub(crate) fn load(
        generation: &Path,
        budget: &MonsterExperienceLimits,
        classes: Vec<String>,
    ) -> Result<Self, LoadError> {
        Self::load_from(&Scripts::of(generation), budget, classes)
    }

    fn load_from(scripts: &Scripts, budget: &MonsterExperienceLimits, classes: Vec<String>) -> Result<Self, LoadError> {
        let path = scripts.module(MODULE);
        let name = content::diagnostic_path(&path);
        let source = scripts
            .read(&path, budget.source_bytes.get())
            .map_err(|error| LoadError::Source {
                name: name.clone(),
                reason: error.to_string(),
            })?;
        let loading =
            limits(budget.memory_bytes, duration(budget)).ok_or_else(|| LoadError::Deadline { name: name.clone() })?;
        let module = Module::compile(&name, &source, loading.deadline)?;
        module.validate_monster_experience(loading)?;
        Ok(Self {
            module,
            budget: budget.clone(),
            classes,
        })
    }

    /// Draws from `dice` only when the rule asks. The result is data: nothing is granted.
    pub(crate) fn evaluate(
        &self,
        request: &ExperienceRequest,
        dice: &mut dyn Dice,
    ) -> Result<ExperienceProposal, EvaluationError> {
        let contributions = request.contributions().ok_or(EvaluationError::UnknownRecipient)?;
        let members = request.members().ok_or(EvaluationError::UnknownRecipient)?;
        let kill = MonsterExperience {
            monster_level: request.monster_level(),
            monster_max_life: request.max_life(),
            finisher_level: request.finisher_level(),
            contributions: &contributions,
            division: if request.is_party() {
                ExperienceDivision::Party(&members)
            } else {
                ExperienceDivision::Individual
            },
        };
        let proposal = self.propose(&kill, dice)?;
        answer(request, proposal)
    }

    /// One call of the rule, under a budget of its own.
    fn propose(
        &self,
        kill: &MonsterExperience<'_>,
        dice: &mut dyn Dice,
    ) -> Result<MonsterExperienceProposal, EvaluationError> {
        let budget = limits(self.budget.memory_bytes, duration(&self.budget)).ok_or(EvaluationError::Deadline)?;
        // A draw too wide for the contract is passed on as the widest value, which MUna refuses.
        let roll = |_| u16::try_from(dice.roll(DRAW_SIDES)).unwrap_or(u16::MAX);
        let classes: Vec<&str> = self.classes.iter().map(String::as_str).collect();
        Ok(self.module.monster_experience(kill, &classes, roll, budget)?)
    }
}

fn duration(budget: &MonsterExperienceLimits) -> Duration {
    Duration::from_millis(budget.execution_milliseconds.get())
}

/// Translates the ordinals of one call back into the players of the request.
fn answer(
    request: &ExperienceRequest,
    proposal: MonsterExperienceProposal,
) -> Result<ExperienceProposal, EvaluationError> {
    if proposal.shares.is_empty() && proposal.party_total.is_some_and(|total| total != 0) {
        return Err(EvaluationError::TotalWithoutRecipients);
    }
    let shares = proposal
        .shares
        .into_iter()
        .map(|share| {
            let recipient: PlayerId = request.player(share.recipient)?;
            Some(ExperienceShare {
                recipient,
                base_experience: share.base_experience,
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or(EvaluationError::UnknownRecipient)?;
    Ok(ExperienceProposal {
        kill: request.kill(),
        shares,
        party_total: proposal.party_total,
    })
}
