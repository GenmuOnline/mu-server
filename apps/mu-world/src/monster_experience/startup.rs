//! One trial of each division before the world opens, on made-up players: nothing is granted.

use std::num::{NonZeroU16, NonZeroU32};
use std::path::Path;

use game::Dice;
use muna::{ExperienceContributor, ExperienceDivision, ExperienceMember, ExperienceRecipient, MonsterExperience};

use super::{EvaluationError, LoadError, MonsterExperienceRule, duration};
use crate::config::MonsterExperienceLimits;
use crate::luau_module::exhausted_budget;

const SETTINGS: &str = "limits.monster_experience";

// The samples are a Bull Fighter felled by all of its life, alone and by a pair.
const MONSTER_LEVEL: u16 = 6;
const MONSTER_LIFE: NonZeroU32 = NonZeroU32::MIN.saturating_add(119);
const HALF_LIFE: NonZeroU32 = NonZeroU32::MIN.saturating_add(59);
const SOLO_LEVEL: NonZeroU16 = NonZeroU16::MIN;
const PARTY_LEVEL: NonZeroU16 = NonZeroU16::MIN.saturating_add(9);

/// Every draw of a sample is zero, so that no dice of the world are spent.
struct ZeroDraw;

impl Dice for ZeroDraw {
    fn roll(&mut self, _sides: NonZeroU32) -> u32 {
        0
    }
}

impl MonsterExperienceRule {
    /// Loads the rule and has it answer both samples, each call with its own budget.
    pub(crate) fn prepare(
        generation: &Path,
        budget: &MonsterExperienceLimits,
        classes: Vec<String>,
    ) -> Result<Self, String> {
        let rule = Self::load(generation, budget, classes).map_err(|error| load_problem(&error, budget))?;
        rule.try_samples()?;
        Ok(rule)
    }

    fn try_samples(&self) -> Result<(), String> {
        let class: &str = self.classes.first().ok_or("there is no class to try the rule with")?;
        let member = |ordinal, level| ExperienceMember {
            recipient: ExperienceRecipient(ordinal),
            level,
            class,
        };
        let solo = [ExperienceContributor {
            member: member(NonZeroU16::MIN, SOLO_LEVEL),
            damage: MONSTER_LIFE,
        }];
        self.try_sample("individual", &sample(&solo, ExperienceDivision::Individual, SOLO_LEVEL))?;
        let pair = [NonZeroU16::MIN, NonZeroU16::MIN.saturating_add(1)].map(|ordinal| member(ordinal, PARTY_LEVEL));
        let halves = pair.map(|member| ExperienceContributor {
            member,
            damage: HALF_LIFE,
        });
        self.try_sample("party", &sample(&halves, ExperienceDivision::Party(&pair), PARTY_LEVEL))
    }

    fn try_sample(&self, division: &str, kill: &MonsterExperience<'_>) -> Result<(), String> {
        self.propose(kill, &mut ZeroDraw).map(drop).map_err(|error| {
            let limit = match &error {
                EvaluationError::Rule(rule) => exhausted(&rule.message, &self.budget),
                _ => String::new(),
            };
            format!("{division} sample: {error}{limit}")
        })
    }
}

fn sample<'data>(
    contributions: &'data [ExperienceContributor<'data>],
    division: ExperienceDivision<'data>,
    finisher_level: NonZeroU16,
) -> MonsterExperience<'data> {
    MonsterExperience {
        monster_level: MONSTER_LEVEL,
        monster_max_life: MONSTER_LIFE,
        finisher_level,
        contributions,
        division,
    }
}

fn load_problem(error: &LoadError, budget: &MonsterExperienceLimits) -> String {
    let limit = match error {
        LoadError::Source { reason, .. } if reason.ends_with("-byte budget") => {
            format!(" ({SETTINGS}.source_bytes = {})", budget.source_bytes)
        }
        LoadError::Compile(compile) => limit_of(&compile.to_string(), budget),
        LoadError::Registration(rule) => exhausted(&rule.message, budget),
        LoadError::Source { .. } | LoadError::Deadline { .. } => String::new(),
    };
    format!("{error}{limit}")
}

/// A listener's message starts with the phase that failed, ahead of the cause.
fn exhausted(message: &str, budget: &MonsterExperienceLimits) -> String {
    let cause = message.split_once(": ").map_or(message, |(_phase, cause)| cause);
    limit_of(cause, budget)
}

fn limit_of(problem: &str, budget: &MonsterExperienceLimits) -> String {
    exhausted_budget(problem, SETTINGS, budget.memory_bytes, duration(budget))
}
