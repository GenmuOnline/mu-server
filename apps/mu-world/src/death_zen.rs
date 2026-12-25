//! The Zen a death by a monster takes from the backpack and the vaults of the account.

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::{Duration, Instant};

use game::{DeathRules, MAX_CARRIED_ZEN, MAX_VAULT_ZEN, MapNumber, RankPenalty, Reputation};
use muna::{DeathVault, DeathZenLoss, DeathZenLosses, Limits, Module};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, TryAcquireError};
use tokio::time::timeout_at;
use tokio_util::task::AbortOnDropHandle;
use tracing::warn;

use crate::config::DeathZenModuleConfig;
use crate::luau_module::{Scripts, exhausted_budget, limits};

mod account;
#[cfg(test)]
mod tests;

pub(crate) use account::{DeathAccount, DeathCharge, ReadVaults};

const TIME_EXPIRED: &str = "time limit exceeded";
const CLOSED: &str = "the evaluator is closed";

// Fixed texts, because a Lua message can quote the script. The first match wins.
const CAUSES: [(&str, &str); 15] = [
    (TIME_EXPIRED, TIME_EXPIRED),
    ("not enough memory", "memory budget exceeded"),
    ("memory budget is too small", "memory budget exceeded"),
    ("missing on_death_zen_loss", "missing registration"),
    ("duplicate on_death_zen_loss", "duplicate registration"),
    ("on_death_zen_loss expects one function", "invalid registration"),
    ("must not return values", "the module returns a value"),
    (
        "on_death_zen_loss must return",
        "the rule returned an unexpected result",
    ),
    ("invalid unsigned integer", "a loss or position is not a whole number"),
    ("exceeds carried_zen", "the loss exceeds carried_zen"),
    ("exceeds zen", "a vault loss exceeds its balance"),
    ("unknown death.vaults member", "invalid vault list access"),
    ("more than one selected vault", "invalid account selection"),
    ("unknown vault position", "the table names a vault outside the list"),
    ("plain vault losses", "the vault losses are not a plain table"),
];

// Commoner first, so it wins when every rank loses the same.
const REPUTATIONS: [Reputation; 6] = [
    Reputation::Commoner,
    Reputation::GreatHero,
    Reputation::Hero,
    Reputation::Warned,
    Reputation::Outlaw,
    Reputation::Murderer,
];

pub(crate) struct DeathZen {
    /// Vaults the world allows besides the main one.
    extra_count: u16,
    rule: Rule,
    /// The text the rule was prepared from, absent when it could not be read.
    source: Option<String>,
}

enum Rule {
    Default,
    /// The configured rule could not be loaded; the reason waits for the log to open.
    Unloaded(String),
    Script(ScriptDeathZen),
}

pub(crate) struct ScriptDeathZen {
    name: String,
    module: Module,
    memory_bytes: NonZeroUsize,
    duration: Duration,
    /// Running and waiting evaluations together, so the queue has an end.
    admitted: Arc<Semaphore>,
    running: Arc<Semaphore>,
}

impl DeathZen {
    /// `rules` are the effective ones of the world. Only a wrong host configuration is an error.
    pub(crate) fn prepare(
        config: Option<&DeathZenModuleConfig>,
        scripts: &Scripts,
        rules: Option<&DeathRules>,
        extra_count: u16,
    ) -> Result<Self, String> {
        let Some(config) = config else {
            return Ok(Self {
                extra_count,
                rule: Rule::Default,
                source: None,
            });
        };
        let name = content::diagnostic_path(&config.path);
        let rules = check_host(config, rules).map_err(|error| format!("{name}: {error}"))?;
        let read = scripts.read(&config.path, config.memory_bytes.get());
        let source = read.as_ref().ok().cloned();
        let loaded = read
            .map_err(|error| {
                let reason = error.to_string();
                let limit = exhausted(&reason, config);
                format!("{reason}{limit}")
            })
            .and_then(|source| ScriptDeathZen::compile(&name, &source, config, rules, extra_count));
        let rule = match loaded {
            Ok(script) => Rule::Script(script),
            Err(reason) => Rule::Unloaded(format!("{name}: {reason}")),
        };
        Ok(Self {
            extra_count,
            rule,
            source,
        })
    }

    pub(crate) fn source(&self) -> Option<&str> {
        self.source.as_deref()
    }

    /// Keeps where the rule was asked for with the reason it was not loaded.
    pub(crate) fn declared_at(mut self, origin: &str) -> Self {
        if let Rule::Unloaded(reason) = &mut self.rule {
            reason.insert_str(0, origin);
        }
        self
    }

    /// Call once the log is open.
    pub(crate) fn report_unloaded(&self) {
        if let Rule::Unloaded(reason) = &self.rule {
            warn!(%reason, "death Zen rule not loaded: this world charges the configured losses");
        }
    }

    /// False when the TOML losses apply, so only the main vault can be charged.
    pub(crate) fn is_scripted(&self) -> bool {
        matches!(self.rule, Rule::Script(_))
    }

    /// With a rule, `vaults` must be the account's whole set. Ask once per death: never on a retry.
    async fn losses(&self, death: DeathZenLoss, mut vaults: Vec<DeathVault>) -> DeathZenLosses {
        // Preparing a whole account takes time, so the rule's deadline starts first.
        let limit = match &self.rule {
            Rule::Script(script) => script.limit(),
            Rule::Default | Rule::Unloaded(_) => None,
        };
        let death = DeathZenLoss {
            default_loss_zen: death.default_loss_zen.min(death.carried_zen),
            ..death
        };
        // The world reads the vaults in order, so this normally costs one pass.
        vaults.sort_unstable_by_key(|vault| vault.position);
        for vault in &mut vaults {
            *vault = configured_vault(*vault);
        }
        let count = vaults.len();
        if let Some(problem) = list_problem(&vaults, self.extra_count, self.is_scripted()) {
            report_failure(problem, self.module_name(), death, count);
            return configured_losses(death, &vaults, self.extra_count);
        }
        let Rule::Script(script) = &self.rule else {
            return configured_losses(death, &vaults, self.extra_count);
        };
        // Shared with the worker, so the configured losses are only built if the rule fails.
        let vaults = Arc::new(vaults);
        let proposed = script.losses(death, Arc::clone(&vaults), limit).await;
        proposed.unwrap_or_else(|reason| {
            report_failure(reason, &script.name, death, count);
            configured_losses(death, &vaults, self.extra_count)
        })
    }

    fn module_name(&self) -> &str {
        match &self.rule {
            Rule::Script(script) => &script.name,
            Rule::Default | Rule::Unloaded(_) => "none",
        }
    }
}

// TOML charges the main vault only.
fn configured_vault(vault: DeathVault) -> DeathVault {
    let default_loss_zen = if vault.position == 0 {
        vault.default_loss_zen.min(vault.zen)
    } else {
        0
    };
    DeathVault {
        default_loss_zen,
        ..vault
    }
}

// Sorted by position. A repeated or foreign one has no balance to trust, so nothing is taken from it.
fn configured_losses(death: DeathZenLoss, vaults: &[DeathVault], extra_count: u16) -> DeathZenLosses {
    let runs = vaults.chunk_by(|left, right| left.position == right.position);
    let losses = runs.filter_map(|run| match run {
        [vault] if vault.position <= extra_count => Some((vault.position, vault.default_loss_zen)),
        _ => None,
    });
    DeathZenLosses {
        carried: death.default_loss_zen,
        vaults: losses.collect(),
    }
}

// Sorted by position. A rule decides over the whole account, so a partial list could mislead it.
fn list_problem(vaults: &[DeathVault], extra_count: u16, whole: bool) -> Option<&'static str> {
    let mut runs = vaults.chunk_by(|left, right| left.position == right.position);
    if runs.any(|run| run.len() > 1) {
        Some("a vault is repeated")
    } else if vaults.last().is_some_and(|vault| vault.position > extra_count) {
        Some("a vault is not allowed in this world")
    } else if whole && vaults.len() != usize::from(extra_count) + 1 {
        Some("the vault list is incomplete")
    } else {
        None
    }
}

// Balances are account data and stay out of the log.
fn report_failure(reason: &str, module: &str, death: DeathZenLoss, vaults: usize) {
    warn!(
        %reason,
        module = %module,
        level = death.level,
        reputation = death.reputation,
        map_number = death.map_number,
        vaults,
        "death Zen rule failed: charging the configured losses"
    );
}

// What the host got wrong, or a path that could block or never end when read.
fn check_host<'a>(config: &DeathZenModuleConfig, rules: Option<&'a DeathRules>) -> Result<&'a DeathRules, String> {
    let rules = rules.ok_or("the game profile has no [death] rules")?;
    if u128::from(config.execution_milliseconds.get()) >= rules.respawn_after.as_millis() {
        return Err("execution_milliseconds must be shorter than the respawn time of [death]".to_owned());
    }
    if config.path.metadata().is_ok_and(|file| !file.is_file()) {
        return Err("expected a regular Luau file".to_owned());
    }
    Ok(rules)
}

impl ScriptDeathZen {
    fn compile(
        name: &str,
        source: &str,
        config: &DeathZenModuleConfig,
        rules: &DeathRules,
        extra_count: u16,
    ) -> Result<Self, String> {
        let duration = Duration::from_millis(config.execution_milliseconds.get());
        let limit = || limits(config.memory_bytes, duration).ok_or("the deadline is out of range");
        let loading = limit()?;
        let module = Module::compile(name, source, loading.deadline)
            .map_err(|error| compile_cause(&error.message, name, config))?;
        module
            .validate_death_zen_loss(loading)
            .map_err(|error| located_cause(&error.message, name, config))?;
        for (death, vaults) in startup_samples(rules, extra_count) {
            module
                .death_zen_losses(death, &vaults, limit()?)
                .map_err(|error| format!("startup sample: {}", located_cause(&error.message, name, config)))?;
        }
        Ok(Self {
            name: name.to_owned(),
            module,
            memory_bytes: config.memory_bytes,
            duration,
            admitted: Arc::new(Semaphore::new(
                usize::from(config.concurrent_evaluations.get()) + usize::from(config.waiting_evaluations),
            )),
            running: Arc::new(Semaphore::new(usize::from(config.concurrent_evaluations.get()))),
        })
    }

    fn limit(&self) -> Option<Limits> {
        limits(self.memory_bytes, self.duration)
    }

    /// One deadline covers the preparation, the wait for a slot and the run.
    async fn losses(
        &self,
        death: DeathZenLoss,
        vaults: Arc<Vec<DeathVault>>,
        limit: Option<Limits>,
    ) -> Result<DeathZenLosses, &'static str> {
        let limit = limit.ok_or("the deadline is out of range")?;
        let permits = self.slot(limit).await?;
        // A free slot is granted even when the deadline has passed.
        in_time(limit)?;
        let losses = self.evaluate(death, vaults, limit, permits).await?;
        in_time(limit)?;
        Ok(losses)
    }

    async fn slot(&self, limit: Limits) -> Result<(OwnedSemaphorePermit, OwnedSemaphorePermit), &'static str> {
        let admitted = self.admitted.clone().try_acquire_owned().map_err(|error| match error {
            TryAcquireError::NoPermits => "the waiting queue is full",
            TryAcquireError::Closed => CLOSED,
        })?;
        let running = timeout_at(limit.deadline.into(), self.running.clone().acquire_owned())
            .await
            .map_err(|_| "no free slot before the deadline")?
            .map_err(|_| CLOSED)?;
        Ok((admitted, running))
    }

    async fn evaluate(
        &self,
        death: DeathZenLoss,
        vaults: Arc<Vec<DeathVault>>,
        limit: Limits,
        permits: (OwnedSemaphorePermit, OwnedSemaphorePermit),
    ) -> Result<DeathZenLosses, &'static str> {
        let module = self.module.clone();
        let worker = AbortOnDropHandle::new(tokio::task::spawn_blocking(move || {
            let _permits = permits;
            module.death_zen_losses(death, &vaults, limit)
        }));
        let finished = timeout_at(limit.deadline.into(), worker)
            .await
            .map_err(|_| TIME_EXPIRED)?
            .map_err(|_| "the evaluation worker stopped")?;
        // A line number is read from the message, which a rule can write, so it is left out here.
        finished.map_err(|error| safe_cause(&error.message, &self.name))
    }
}

fn in_time(limit: Limits) -> Result<(), &'static str> {
    (Instant::now() < limit.deadline).then_some(()).ok_or(TIME_EXPIRED)
}

fn safe_cause(message: &str, module: &str) -> &'static str {
    let text = message.replace(module, "");
    let known = CAUSES.iter().find(|(part, _)| text.contains(part));
    known.map_or("the script failed", |(_, cause)| cause)
}

// Only while loading, when a rule has no account to quote.
fn located_cause(message: &str, module: &str, config: &DeathZenModuleConfig) -> String {
    let cause = safe_cause(message, module);
    let line = at_line(message, module);
    // Judged on MUna's own words: the safe cause also covers a script that quotes a budget.
    let limit = exhausted(message, config);
    format!("{cause}{line}{limit}")
}

// MUna words a passed deadline alone; a syntax error that also ended late is still one.
fn compile_cause(message: &str, module: &str, config: &DeathZenModuleConfig) -> String {
    if message == "runtime error: time limit exceeded" {
        return format!("{TIME_EXPIRED}{}", exhausted(message, config));
    }
    format!("does not compile{}", at_line(message, module))
}

fn exhausted(problem: &str, config: &DeathZenModuleConfig) -> String {
    let duration = Duration::from_millis(config.execution_milliseconds.get());
    exhausted_budget(problem, "death_zen_module", config.memory_bytes, duration)
}

fn at_line(message: &str, module: &str) -> String {
    let line = message
        .split_once(&format!("{module}:"))
        .and_then(|(_, rest)| rest.split(':').next()?.parse::<u32>().ok());
    line.map_or_else(String::new, |line| format!(" at line {line}"))
}

// The account's selection may be outside this world's list.
fn startup_samples(rules: &DeathRules, extra_count: u16) -> [(DeathZenLoss, Vec<DeathVault>); 4] {
    let (dearest, full) = dearest_death(rules);
    let usual = rules.rank_on_load(Reputation::Commoner);
    let uneven = death_facts(rules, full.level, usual, MapNumber(0), 1_234_567);
    let empty = DeathZenLoss {
        carried_zen: 0,
        default_loss_zen: 0,
        ..uneven
    };
    // Every position the world allows, as a death would offer them.
    let vaults = |reputation: Reputation, selected: Option<u16>, balance: fn(u16) -> u64| -> Vec<DeathVault> {
        let penalty = rules.penalty(reputation);
        (0..=extra_count)
            .filter_map(|position| {
                let is_selected = Some(position) == selected.map(|slot| slot.min(extra_count));
                death_vault(penalty, full.level, position, balance(position), is_selected)
            })
            .collect()
    };
    [
        (full, vaults(dearest, Some(1), |_| u64::from(MAX_VAULT_ZEN))),
        (
            uneven,
            vaults(usual, Some(2), |position| 2_345_671 + u64::from(position) * 1_013),
        ),
        (empty, vaults(usual, Some(0), |_| 0)),
        (uneven, vaults(usual, None, |_| 1_000)),
    ]
}

/// `None` when a rule cannot see the whole balance: the list is then incomplete and TOML applies.
fn death_vault(penalty: &RankPenalty, level: u16, position: u16, balance: u64, selected: bool) -> Option<DeathVault> {
    let zen = u32::try_from(balance).ok()?;
    let lost = if position == 0 {
        balance - penalty.main_vault_zen_after_death(level, balance)
    } else {
        0
    };
    Some(DeathVault {
        position,
        zen,
        selected,
        default_loss_zen: u32::try_from(lost).ok()?,
    })
}

/// What a rule is told about a death, with the loss the world's profile gives by default.
fn death_facts(
    rules: &DeathRules,
    level: u16,
    reputation: Reputation,
    map: MapNumber,
    carried_zen: u32,
) -> DeathZenLoss {
    let balance = u64::from(carried_zen);
    let lost = balance - rules.penalty(reputation).carried_zen_after_death(level, balance);
    DeathZenLoss {
        level,
        reputation: grade(reputation),
        map_number: u16::from(map.0),
        carried_zen,
        default_loss_zen: u32::try_from(lost).unwrap_or(carried_zen),
    }
}

// The original numbers the ranks from the best one.
fn grade(reputation: Reputation) -> u8 {
    match reputation {
        Reputation::GreatHero => 1,
        Reputation::Hero => 2,
        Reputation::Commoner => 3,
        Reputation::Warned => 4,
        Reputation::Outlaw => 5,
        Reputation::Murderer => 6,
    }
}

// Percentages only change where a tier starts, so no other level can take more.
fn candidate_levels(penalty: &RankPenalty) -> BTreeSet<u16> {
    std::iter::once(1)
        .chain(penalty.zen.thresholds())
        .chain(penalty.main_vault_zen.thresholds())
        .map(|level| level.max(1))
        .collect()
}

// The death where this world takes the most from full balances; the lowest level wins a tie.
fn dearest_death(rules: &DeathRules) -> (Reputation, DeathZenLoss) {
    let death = |level, reputation| {
        let facts = death_facts(rules, level, reputation, MapNumber(0), MAX_CARRIED_ZEN);
        let vault = death_vault(rules.penalty(reputation), level, 0, u64::from(MAX_VAULT_ZEN), false);
        let taken = u64::from(facts.default_loss_zen) + vault.map_or(0, |vault| u64::from(vault.default_loss_zen));
        (taken, reputation, facts)
    };
    let mut dearest = death(1, Reputation::Commoner);
    for reputation in REPUTATIONS {
        for level in candidate_levels(rules.penalty(reputation)) {
            let candidate = death(level, reputation);
            if candidate.0 > dearest.0 {
                dearest = candidate;
            }
        }
    }
    (dearest.1, dearest.2)
}
