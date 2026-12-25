//! The world's rule for the attribute points of each level, turned into a table at startup and on reload.

use std::collections::BTreeMap;
use std::num::NonZeroU16;
use std::time::{Duration, Instant};

use content::Generation;
use game::{ClassKey, LevelPoints, PointTier, ProgressionRules};
use muna::{Limits, Module, StatLevelUp};

use crate::config::StatPointsModuleConfig;
use crate::luau_module::{Scripts, SourceError, exhausted_budget};

const TABLE: &str = "stat_points_module";

#[cfg(test)]
mod tests;

/// Replaces the level-up points with the rule's answers, or changes nothing.
pub(crate) fn apply(
    config: &StatPointsModuleConfig,
    scripts: &Scripts,
    generation: &mut Generation,
) -> Result<(), String> {
    let name = content::diagnostic_path(&config.path);
    let Some(progression) = &generation.game_rules().progression else {
        return Err(format!("{name}: the module needs [progression] rules"));
    };
    let classes: Vec<&str> = generation.classes.iter().map(|class| class.key.0.as_str()).collect();
    let budget = Budget::start(config).ok_or_else(|| format!("{name}: the preparation deadline is out of range"))?;
    let rule = Rule::load(&budget, scripts, &name)?;
    let points = rule.table(progression, &classes)?;
    budget.check().map_err(|reason| format!("{name}: {reason}"))?;
    if generation.replace_stat_points(points) {
        Ok(())
    } else {
        Err(format!("{name}: [progression] does not cover the enabled classes"))
    }
}

/// The limits of one preparation, whose total time started when it was built.
struct Budget<'a> {
    config: &'a StatPointsModuleConfig,
    end: Instant,
}

impl<'a> Budget<'a> {
    fn start(config: &'a StatPointsModuleConfig) -> Option<Self> {
        let total = Duration::from_millis(config.preparation_milliseconds.get());
        let end = Instant::now().checked_add(total)?;
        Some(Self { config, end })
    }

    fn execution(&self) -> Duration {
        Duration::from_millis(self.config.execution_milliseconds.get())
    }

    /// A fresh deadline for one step, never past the end of the preparation.
    fn limits(&self) -> Limits {
        let step = Instant::now().checked_add(self.execution());
        Limits {
            memory_bytes: self.config.memory_bytes,
            deadline: step.map_or(self.end, |step| step.min(self.end)),
        }
    }

    fn total_exhausted(&self) -> String {
        format!(
            " ({TABLE}.preparation_milliseconds = {})",
            self.config.preparation_milliseconds
        )
    }

    fn check(&self) -> Result<(), String> {
        if Instant::now() < self.end {
            return Ok(());
        }
        Err(format!("time limit exceeded{}", self.total_exhausted()))
    }

    /// The setting behind a failure of MUna under `limits`, or nothing when no budget ran out.
    fn exhausted(&self, message: &str, limits: Limits) -> String {
        // MUna appends this line to another error that ended late, and that error stays the cause.
        let cause = message.strip_suffix("\ntime limit exceeded").unwrap_or(message);
        let setting = exhausted_budget(cause, TABLE, self.config.memory_bytes, self.execution());
        // The deadline handed out tells which one ran out, however late the failure is seen.
        if limits.deadline == self.end && setting.contains(".execution_milliseconds") {
            return self.total_exhausted();
        }
        setting
    }

    fn read(&self, scripts: &Scripts) -> Result<String, String> {
        let maximum = self.config.source_bytes.get();
        let source = scripts.read(&self.config.path, maximum);
        source.map_err(|error| match error {
            SourceError::TooLarge(_) => format!("{error} ({TABLE}.source_bytes = {maximum})"),
            other => other.to_string(),
        })
    }
}

struct Rule<'a> {
    budget: &'a Budget<'a>,
    name: &'a str,
    module: Module,
}

impl<'a> Rule<'a> {
    /// Takes the source, then compiles and registers it within one step.
    fn load(budget: &'a Budget<'a>, scripts: &Scripts, name: &'a str) -> Result<Self, String> {
        let source = budget
            .read(scripts)
            .map_err(|reason| format!("{name}: read: {reason}"))?;
        budget.check().map_err(|reason| format!("{name}: read: {reason}"))?;
        let limits = budget.limits();
        let module = Module::compile(name, &source, limits.deadline)
            .map_err(|error| format!("{error}{}", budget.exhausted(&error.message, limits)))?;
        module
            .validate_stat_points(limits)
            .map_err(|error| format!("{error}{}", budget.exhausted(without_phase(&error.message), limits)))?;
        Ok(Self { budget, name, module })
    }

    fn table(
        &self,
        progression: &ProgressionRules,
        classes: &[&str],
    ) -> Result<BTreeMap<ClassKey, LevelPoints>, String> {
        let mut table = BTreeMap::new();
        for class in classes {
            let key = ClassKey((*class).to_owned());
            // With no level to reach there is nothing to ask, so the configured tiers stay.
            let points = match progression.maximum_level {
                0 | 1 => progression.stat_points.get(&key).cloned(),
                _ => LevelPoints::new(self.tiers(progression, &key, classes)?),
            };
            let points = points.ok_or_else(|| format!("{}: class {class}: no stat points", self.name))?;
            table.insert(key, points);
        }
        Ok(table)
    }

    fn tiers(
        &self,
        progression: &ProgressionRules,
        class: &ClassKey,
        classes: &[&str],
    ) -> Result<Vec<PointTier>, String> {
        let mut tiers: Vec<PointTier> = Vec::new();
        for level in (2..=progression.maximum_level).filter_map(NonZeroU16::new) {
            let context = |reason: String| format!("{}: class {}, level {level}: {reason}", self.name, class.0);
            self.budget.check().map_err(context)?;
            let default_points = progression.points_at(class, level.get());
            let level_up = StatLevelUp {
                class: &class.0,
                level,
                default_points: default_points.ok_or_else(|| context("no stat points".to_owned()))?,
            };
            let points = self.points(&level_up, classes).map_err(context)?;
            if tiers.last().is_none_or(|tier| tier.points != points) {
                tiers.push(PointTier {
                    from_level: level.get(),
                    points,
                });
            }
        }
        Ok(tiers)
    }

    fn points(&self, level_up: &StatLevelUp<'_>, classes: &[&str]) -> Result<u16, String> {
        let limits = self.budget.limits();
        let points = self
            .module
            .stat_points(level_up, classes, self.budget.config.max_points, limits);
        points.map_err(|error| {
            let setting = self.budget.exhausted(without_phase(&error.message), limits);
            format!("{error}{setting}")
        })
    }
}

// MUna starts a listener's message with its phase, which would hide the cause.
fn without_phase(message: &str) -> &str {
    message.split_once(": ").map_or(message, |(_, cause)| cause)
}
