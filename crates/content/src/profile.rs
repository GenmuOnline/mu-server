mod attack_reach;
mod attack_speed;
mod combat;
mod death;
mod engagement;
mod loot;
mod monster_drops;
mod party;
mod progression;
mod recovery;
mod skills;
mod versus;

use std::fmt;
use std::io;
use std::marker::PhantomData;
use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};
use std::path::{Path, PathBuf};
use std::time::Duration;

use game::engagement::EngagementRules;
use game::items::ItemCatalog;
use game::recovery::RecoveryRules;
use game::{DeathRules, ProgressionRules};
use game::{LifecycleRules, MonsterLimits, MonsterRules, SummonRules};
use serde::{Deserialize, Deserializer, de};
use toml::Spanned;

use crate::Reader;
use crate::{ClassData, ContentError, FileError, Source};

use attack_reach::AttackReachDraft;
pub(super) use attack_reach::AttackReachLayer;
use attack_speed::AttackSpeedDraft;
pub(super) use attack_speed::AttackSpeedLayer;
use combat::CombatDraft;
pub(super) use combat::CombatLayer;
use death::DeathDraft;
pub(super) use death::DeathLayer;
use engagement::{EngagementDraft, EngagementLayer};
use loot::LootDraft;
pub(super) use loot::LootLayer;
pub use loot::{LootAccess, LootRule, LootRules};
use party::PartyDraft;
pub(super) use party::PartyLayer;
use progression::ProgressionDraft;
pub(super) use progression::ProgressionLayer;
use recovery::RecoveryDraft;
pub(super) use recovery::RecoveryLayer;
use skills::AreaDraft;
pub(super) use skills::SkillsLayer;
use versus::VersusDraft;
pub(super) use versus::VersusLayer;

const EXPERIENCE: &str = "rewards.experience.monster_multiplier";
const COMMON_CHANCE: &str = "rewards.loot.monsters.common_chance_multiplier";
const ZEN_AMOUNT: &str = "rewards.loot.monsters.zen_amount_multiplier";

/// Each field uses the world override, then the selected profile, then the generation.
#[derive(Debug, Clone)]
pub struct GameRules {
    /// All three rates must be declared somewhere, so a missing value cannot silently become 1.
    pub rewards: RewardRates,
    /// Only period combinations valid for the current item catalog are published.
    pub loot: LootRules,
    /// How often monsters think and walk, and how far a route reaches.
    pub monsters: MonsterRules,
    /// Bounds on births and delayed messages.
    pub monster_limits: MonsterLimits,
    /// Turn counters and chances for rest and reactions.
    pub monster_engagement: EngagementRules,
    /// When dead monsters return and which attackers still count.
    pub monster_lifecycle: LifecycleRules,
    /// How lucky hits and Excellent damage are resolved.
    pub combat: game::HitRules,
    /// Attack pace control; absent when no layer declares it.
    pub attack_speed: Option<game::AttackSpeedRules>,
    /// How far each kind of weapon reaches; absent when no layer declares it.
    pub attack_reach: Option<game::AttackReachRules>,
    /// What bounds the target lists of area skills; absent when no layer declares `[skills.area]`.
    pub area_skills: Option<game::skills::AreaLimits>,
    /// Absent when no layer declares `[party]`.
    pub party: Option<game::party::PartyRules>,
    /// Required for worlds, including worlds with PvP disabled.
    pub versus: Option<game::VersusRules>,
    /// Absent when no layer declares `[versus.self_defense]`.
    pub self_defense: Option<game::SelfDefenseRules>,
    /// Absent when no layer declares `[versus.reputation_recovery]`.
    pub reputation_recovery: Option<game::ReputationRecovery>,
    /// Absent when no layer declares `[versus.reputation_enforcement]`.
    pub reputation_enforcement: Option<game::ReputationEnforcement>,
    /// Absent when no layer declares `[recovery]`.
    pub recovery: Option<RecoveryRules>,
    /// Absent when no layer declares `[death]`; the world decides whether it can run without it.
    pub death: Option<DeathRules>,
    /// Absent when no layer declares `[progression]`.
    pub progression: Option<ProgressionRules>,
}

impl GameRules {
    /// A replacement catalog must keep the potions to what a profile may declare as one.
    pub(crate) fn check_potions(&self, catalog: &ItemCatalog) -> Result<(), String> {
        let potions = self.recovery.iter().flat_map(|rules| rules.potions.keys());
        potions
            .filter_map(|key| catalog.get(&key.0))
            .try_for_each(recovery::check_potion)
    }
}

/// Overriding one reward leaves the other two rates unchanged.
#[derive(Debug, Clone, Copy)]
pub struct RewardRates {
    /// Scales experience awarded for monster kills independently of other XP sources.
    pub monster_experience_multiplier: RewardRate,
    /// Scales the chance of an ordinary drop without changing item weights.
    pub common_chance_multiplier: RewardRate,
    /// Scales the amount of Zen independently of monster experience.
    pub zen_amount_multiplier: RewardRate,
}

// Derived structs also accept positional lists, which can silently discard extra values.
pub(super) struct Table<T>(T);

struct TableVisitor<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> de::Visitor<'de> for TableVisitor<T> {
    type Value = Table<T>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a table")
    }

    fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        T::deserialize(de::value::MapAccessDeserializer::new(map)).map(Table)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Table<T> {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        input.deserialize_map(TableVisitor(PhantomData))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    rewards: Option<Table<RewardLayer>>,
    loot: Option<Table<LootLayer>>,
    death: Option<Table<DeathLayer>>,
    recovery: Option<Table<RecoveryLayer>>,
    monsters: Option<Spanned<Table<MonsterLayer>>>,
    combat: Option<Spanned<Table<CombatLayer>>>,
    attack_speed: Option<Table<AttackSpeedLayer>>,
    attack_reach: Option<Table<AttackReachLayer>>,
    skills: Option<Table<SkillsLayer>>,
    party: Option<Table<PartyLayer>>,
    versus: Option<Table<VersusLayer>>,
    progression: Option<Table<ProgressionLayer>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MonsterLayer {
    birth_attempts: Option<NonZeroU16>,
    pending_messages: Option<NonZeroU8>,
    engagement: Option<Spanned<Table<EngagementLayer>>>,
    hunt_game_masters: Option<bool>,
    decision_milliseconds: Option<NonZeroU32>,
    chase_milliseconds: Option<NonZeroU32>,
    blocked_milliseconds: Option<NonZeroU32>,
    flee_milliseconds: Option<NonZeroU32>,
    reaction_milliseconds: Option<NonZeroU32>,
    reflect_delay_milliseconds: Option<NonZeroU32>,
    summon_leash_cells: Option<NonZeroU8>,
    summon_roam_cells: Option<NonZeroU8>,
    summon_step_milliseconds: Option<NonZeroU32>,
    summon_follow_milliseconds: Option<NonZeroU32>,
    path_step_milliseconds: Option<NonZeroU32>,
    path_nodes: Option<Spanned<u8>>,
    path_retreats: Option<u8>,
    rest_milliseconds: Option<NonZeroU32>,
    stuck_milliseconds: Option<NonZeroU32>,
    destination_attempts: Option<NonZeroU8>,
    diagonal_percent: Option<NonZeroU16>,
    state_pulse_milliseconds: Option<NonZeroU32>,
    respawn_grace_milliseconds: Option<NonZeroU32>,
    contribution_lapse_milliseconds: Option<NonZeroU32>,
    contribution_slots: Option<NonZeroU8>,
    contribution_reach_cells: Option<NonZeroU8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RewardLayer {
    experience: Option<Table<ExperienceLayer>>,
    loot: Option<Table<RewardLootLayer>>,
    #[serde(default, rename = "events", deserialize_with = "reject_events")]
    _events: (),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExperienceLayer {
    monster_multiplier: Option<Spanned<f64>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RewardLootLayer {
    monsters: Option<Table<MonsterRewardLayer>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MonsterRewardLayer {
    common_chance_multiplier: Option<Spanned<f64>>,
    zen_amount_multiplier: Option<Spanned<f64>>,
}

fn reject_events<'de, D: Deserializer<'de>>(_: D) -> Result<(), D::Error> {
    Err(de::Error::custom("rewards.events is not supported"))
}

/// Reject path components before looking up a profile relative to the generation.
pub fn validate_game_profile_name(name: &str) -> Result<(), ContentError> {
    let mut bytes = name.bytes();
    if bytes.next().is_some_and(|byte| byte.is_ascii_alphanumeric())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    {
        Ok(())
    } else {
        Err(ContentError(FileError::InvalidProfile(name.to_owned())))
    }
}

/// The profile declares reward rates, so its digest leaves them out.
pub(super) fn open(files: &mut Reader, folder: &Path, name: &str) -> Result<Source, ContentError> {
    validate_game_profile_name(name)?;
    let path = folder.join("profiles").join(format!("{name}.toml"));
    let opened = Source::open(path).inspect(|source| files.record_without_reloadable(source));
    opened.map_err(|error| match error.0 {
        FileError::Read { path, source } if source.kind() == io::ErrorKind::NotFound => {
            ContentError(FileError::MissingProfile {
                path,
                name: name.to_owned(),
            })
        }
        other => ContentError(other),
    })
}

#[derive(Default)]
pub(super) struct GameRuleLayers {
    experience: Option<RewardRate>,
    common_chance: Option<RewardRate>,
    zen_amount: Option<RewardRate>,
    loot: LootDraft,
    death: DeathDraft,
    recovery: RecoveryDraft,
    monsters: MonsterDraft,
    combat: CombatDraft,
    monster_engagement: EngagementDraft,
    attack_speed: AttackSpeedDraft,
    attack_reach: AttackReachDraft,
    area_skills: AreaDraft,
    party: PartyDraft,
    versus: VersusDraft,
    progression: ProgressionDraft,
}

#[derive(Default)]
struct MonsterDraft {
    declaration: Option<(PathBuf, usize)>,
    birth_attempts: Option<NonZeroU16>,
    pending_messages: Option<NonZeroU8>,
    hunt_game_masters: Option<bool>,
    decision: Option<NonZeroU32>,
    chase: Option<NonZeroU32>,
    blocked: Option<NonZeroU32>,
    flee: Option<NonZeroU32>,
    reaction: Option<NonZeroU32>,
    reflect_delay: Option<NonZeroU32>,
    summon_leash: Option<NonZeroU8>,
    summon_roam: Option<NonZeroU8>,
    summon_step: Option<NonZeroU32>,
    summon_follow: Option<NonZeroU32>,
    path_step: Option<NonZeroU32>,
    path_nodes: Option<u8>,
    path_retreats: Option<u8>,
    rest: Option<NonZeroU32>,
    stuck_rest: Option<NonZeroU32>,
    destination_attempts: Option<NonZeroU8>,
    diagonal_percent: Option<NonZeroU16>,
    state_pulse: Option<NonZeroU32>,
    respawn_grace: Option<NonZeroU32>,
    contribution_lapse: Option<NonZeroU32>,
    contribution_slots: Option<NonZeroU8>,
    contribution_reach: Option<NonZeroU8>,
}

impl MonsterDraft {
    fn limits(&self, profile: &Source) -> Result<MonsterLimits, ContentError> {
        let (path, line) = self
            .declaration
            .as_ref()
            .map_or((profile.path.as_path(), 1), |(path, line)| (path.as_path(), *line));
        let missing = |key| ContentError::new(path, line, format!("missing rule monsters.{key}"));
        Ok(MonsterLimits {
            birth_attempts: self.birth_attempts.ok_or_else(|| missing("birth_attempts"))?,
            pending_messages: self.pending_messages.ok_or_else(|| missing("pending_messages"))?,
        })
    }

    fn resolve(&self, profile: &Source) -> Result<(MonsterRules, LifecycleRules), ContentError> {
        let absent = |field| missing(profile, field);
        let period = |value: Option<NonZeroU32>, field| {
            let milliseconds = value.ok_or_else(|| missing(profile, field))?;
            Ok::<_, ContentError>(Duration::from_millis(milliseconds.get().into()))
        };
        let movement = MonsterRules {
            decision: period(self.decision, "monsters.decision_milliseconds")?,
            chase: period(self.chase, "monsters.chase_milliseconds")?,
            blocked: period(self.blocked, "monsters.blocked_milliseconds")?,
            flee: period(self.flee, "monsters.flee_milliseconds")?,
            reaction: period(self.reaction, "monsters.reaction_milliseconds")?,
            reflect_delay: period(self.reflect_delay, "monsters.reflect_delay_milliseconds")?,
            hunt_game_masters: self
                .hunt_game_masters
                .ok_or_else(|| absent("monsters.hunt_game_masters"))?,
            path_step: period(self.path_step, "monsters.path_step_milliseconds")?,
            path_nodes: self.path_nodes.ok_or_else(|| absent("monsters.path_nodes"))?,
            path_retreats: self.path_retreats.ok_or_else(|| absent("monsters.path_retreats"))?,
            rest: period(self.rest, "monsters.rest_milliseconds")?,
            stuck_rest: period(self.stuck_rest, "monsters.stuck_milliseconds")?,
            destination_attempts: self
                .destination_attempts
                .ok_or_else(|| absent("monsters.destination_attempts"))?,
            diagonal_percent: self
                .diagonal_percent
                .ok_or_else(|| absent("monsters.diagonal_percent"))?,
            summon: SummonRules {
                leash_cells: self.summon_leash.ok_or_else(|| absent("monsters.summon_leash_cells"))?,
                roam_cells: self.summon_roam.ok_or_else(|| absent("monsters.summon_roam_cells"))?,
                step: period(self.summon_step, "monsters.summon_step_milliseconds")?,
                follow_wait: period(self.summon_follow, "monsters.summon_follow_milliseconds")?,
            },
        };
        let lifecycle = LifecycleRules {
            state_pulse: period(self.state_pulse, "monsters.state_pulse_milliseconds")?,
            respawn_grace: period(self.respawn_grace, "monsters.respawn_grace_milliseconds")?,
            contribution_lapse: period(self.contribution_lapse, "monsters.contribution_lapse_milliseconds")?,
            contribution_slots: self
                .contribution_slots
                .ok_or_else(|| absent("monsters.contribution_slots"))?,
            contribution_reach: self
                .contribution_reach
                .ok_or_else(|| absent("monsters.contribution_reach_cells"))?
                .get(),
        };
        Ok((movement, lifecycle))
    }
}

impl GameRuleLayers {
    pub(super) fn apply_profile(
        &mut self,
        source: &Source,
        catalog: &ItemCatalog,
        classes: &[ClassData],
    ) -> Result<(), ContentError> {
        let profile: Profile = source.parse()?;
        self.apply_progression(source, profile.progression, classes)?;
        self.apply_attack_speed(source, profile.attack_speed)?;
        self.apply_attack_reach(profile.attack_reach);
        self.apply_skills(profile.skills);
        self.apply_party(source, profile.party)?;
        self.apply_versus(source, profile.versus)?;
        self.apply_combat(source, profile.combat)?;
        self.apply_monsters(source, profile.monsters)?;
        self.apply(source, profile.rewards, profile.loot, catalog)?;
        self.apply_recovery(source, profile.recovery, catalog)?;
        self.apply_death(source, profile.death)
    }

    pub(super) fn apply_combat(
        &mut self,
        source: &Source,
        layer: Option<Spanned<Table<CombatLayer>>>,
    ) -> Result<(), ContentError> {
        layer.map_or(Ok(()), |layer| self.combat.apply(source, layer))
    }

    pub(super) fn apply_progression(
        &mut self,
        source: &Source,
        layer: Option<Table<ProgressionLayer>>,
        classes: &[ClassData],
    ) -> Result<(), ContentError> {
        layer.map_or(Ok(()), |Table(layer)| self.progression.apply(source, layer, classes))
    }

    pub(super) fn apply_recovery(
        &mut self,
        source: &Source,
        layer: Option<Table<RecoveryLayer>>,
        catalog: &ItemCatalog,
    ) -> Result<(), ContentError> {
        match layer {
            Some(Table(layer)) => self.recovery.apply(source, layer, catalog),
            None => Ok(()),
        }
    }

    pub(super) fn apply_monsters(
        &mut self,
        source: &Source,
        layer: Option<Spanned<Table<MonsterLayer>>>,
    ) -> Result<(), ContentError> {
        let Some(layer) = layer else {
            return Ok(());
        };
        let draft = &mut self.monsters;
        draft.declaration.get_or_insert_with(|| {
            (
                source.path.clone(),
                crate::line_at(source.text.as_bytes(), layer.span().start),
            )
        });
        let Table(layer) = layer.into_inner();
        if let Some(engagement) = layer.engagement {
            self.monster_engagement.apply(source, engagement);
        }
        draft.birth_attempts = layer.birth_attempts.or(draft.birth_attempts);
        draft.pending_messages = layer.pending_messages.or(draft.pending_messages);
        draft.hunt_game_masters = layer.hunt_game_masters.or(draft.hunt_game_masters);
        draft.decision = layer.decision_milliseconds.or(draft.decision);
        draft.chase = layer.chase_milliseconds.or(draft.chase);
        draft.blocked = layer.blocked_milliseconds.or(draft.blocked);
        draft.flee = layer.flee_milliseconds.or(draft.flee);
        draft.reaction = layer.reaction_milliseconds.or(draft.reaction);
        draft.reflect_delay = layer.reflect_delay_milliseconds.or(draft.reflect_delay);
        draft.summon_leash = layer.summon_leash_cells.or(draft.summon_leash);
        draft.summon_roam = layer.summon_roam_cells.or(draft.summon_roam);
        draft.summon_step = layer.summon_step_milliseconds.or(draft.summon_step);
        draft.summon_follow = layer.summon_follow_milliseconds.or(draft.summon_follow);
        draft.path_step = layer.path_step_milliseconds.or(draft.path_step);
        draft.path_retreats = layer.path_retreats.or(draft.path_retreats);
        draft.rest = layer.rest_milliseconds.or(draft.rest);
        draft.stuck_rest = layer.stuck_milliseconds.or(draft.stuck_rest);
        draft.destination_attempts = layer.destination_attempts.or(draft.destination_attempts);
        draft.diagonal_percent = layer.diagonal_percent.or(draft.diagonal_percent);
        draft.state_pulse = layer.state_pulse_milliseconds.or(draft.state_pulse);
        draft.respawn_grace = layer.respawn_grace_milliseconds.or(draft.respawn_grace);
        draft.contribution_lapse = layer.contribution_lapse_milliseconds.or(draft.contribution_lapse);
        draft.contribution_slots = layer.contribution_slots.or(draft.contribution_slots);
        draft.contribution_reach = layer.contribution_reach_cells.or(draft.contribution_reach);
        if let Some(nodes) = layer.path_nodes {
            let count = *nodes.get_ref();
            // A route holds at least where it starts and where it ends.
            if count < 2 {
                let reason = format!("monsters.path_nodes must be at least 2, got {count}");
                return Err(source.wrong(&nodes, reason));
            }
            draft.path_nodes = Some(count);
        }
        Ok(())
    }

    pub(super) fn apply_attack_speed(
        &mut self,
        source: &Source,
        layer: Option<Table<AttackSpeedLayer>>,
    ) -> Result<(), ContentError> {
        match layer {
            Some(Table(layer)) => self.attack_speed.apply(source, layer),
            None => Ok(()),
        }
    }

    pub(super) fn apply_attack_reach(&mut self, layer: Option<Table<AttackReachLayer>>) {
        if let Some(Table(layer)) = layer {
            self.attack_reach.apply(layer);
        }
    }

    pub(super) fn apply_skills(&mut self, layer: Option<Table<SkillsLayer>>) {
        if let Some(Table(layer)) = layer {
            self.area_skills.apply(layer);
        }
    }

    pub(super) fn apply_party(
        &mut self,
        source: &Source,
        layer: Option<Table<PartyLayer>>,
    ) -> Result<(), ContentError> {
        layer.map_or(Ok(()), |Table(layer)| self.party.apply(source, layer))
    }

    pub(super) fn apply_versus(
        &mut self,
        source: &Source,
        layer: Option<Table<VersusLayer>>,
    ) -> Result<(), ContentError> {
        layer.map_or(Ok(()), |Table(layer)| self.versus.apply(source, layer))
    }

    pub(super) fn apply_death(
        &mut self,
        source: &Source,
        death: Option<Table<DeathLayer>>,
    ) -> Result<(), ContentError> {
        death.map_or(Ok(()), |Table(death)| self.death.apply(source, death))
    }

    pub(super) fn apply(
        &mut self,
        source: &Source,
        rewards: Option<Table<RewardLayer>>,
        loot: Option<Table<LootLayer>>,
        catalog: &ItemCatalog,
    ) -> Result<(), ContentError> {
        if let Some(Table(rewards)) = rewards {
            self.apply_rewards(source, rewards)?;
        }
        if let Some(Table(loot)) = loot {
            self.loot.apply(source, loot, catalog)?;
        }
        Ok(())
    }

    fn apply_rewards(&mut self, source: &Source, rewards: RewardLayer) -> Result<(), ContentError> {
        if let Some(experience) = rewards.experience.and_then(|Table(layer)| layer.monster_multiplier) {
            self.experience = Some(RewardRate::read(source, experience, EXPERIENCE)?);
        }
        if let Some(Table(monsters)) = rewards.loot.and_then(|Table(layer)| layer.monsters) {
            if let Some(chance) = monsters.common_chance_multiplier {
                self.common_chance = Some(RewardRate::read(source, chance, COMMON_CHANCE)?);
            }
            if let Some(amount) = monsters.zen_amount_multiplier {
                self.zen_amount = Some(RewardRate::read(source, amount, ZEN_AMOUNT)?);
            }
        }
        Ok(())
    }

    pub(super) fn resolve(
        self,
        (generation, profile): (&Source, &Source),
        catalog: &ItemCatalog,
        classes: &[ClassData],
    ) -> Result<GameRules, ContentError> {
        let required = |rate: Option<RewardRate>, field| rate.ok_or_else(|| missing(profile, field));
        let rewards = RewardRates {
            monster_experience_multiplier: required(self.experience, EXPERIENCE)?,
            common_chance_multiplier: required(self.common_chance, COMMON_CHANCE)?,
            zen_amount_multiplier: required(self.zen_amount, ZEN_AMOUNT)?,
        };
        let loot = self.loot.resolve(profile, catalog)?;
        let (monsters, monster_lifecycle) = self.monsters.resolve(profile)?;
        let monster_limits = self.monsters.limits(profile)?;
        let death = self.death.resolve(profile)?;
        let reputation_recovery = self.versus.reputation_recovery(profile)?;
        if reputation_recovery.is_some() && death.is_none() {
            return Err(ContentError::new(
                &profile.path,
                1,
                "versus.reputation_recovery requires [death]",
            ));
        }
        Ok(GameRules {
            rewards,
            loot,
            monsters,
            monster_limits,
            monster_engagement: self.monster_engagement.resolve(profile)?,
            monster_lifecycle,
            combat: self.combat.resolve(generation)?,
            attack_speed: self.attack_speed.resolve(profile)?,
            attack_reach: self.attack_reach.resolve(profile)?,
            area_skills: self.area_skills.resolve(profile)?,
            party: self.party.resolve(profile)?,
            versus: self.versus.resolve(profile)?,
            self_defense: self.versus.self_defense(profile)?,
            recovery: self.recovery.resolve(profile)?,
            death,
            reputation_recovery,
            reputation_enforcement: self.versus.reputation_enforcement.clone(),
            progression: self.progression.resolve(profile, classes)?,
        })
    }
}

/// Finite, nonnegative multiplier. Zero disables the corresponding reward.
#[doc = "\n```compile_fail,E0423\nlet _ = content::RewardRate(-1.0);\n```"]
#[derive(Debug, Clone, Copy)]
pub struct RewardRate(f64);

impl RewardRate {
    fn read(source: &Source, value: Spanned<f64>, field: &str) -> Result<Self, ContentError> {
        let rate = *value.get_ref();
        let literal = source
            .text
            .get(value.span())
            .ok_or_else(|| source.wrong(&value, format!("cannot read {field}")))?;
        if !rate.is_finite() || rate < 0.0 {
            let shown = display_literal(literal);
            return Err(source.wrong(&value, format!("{field} must be finite and nonnegative, got {shown}")));
        }
        // A nonzero mantissa can round to signed zero before the sign check.
        if rate == 0.0
            && literal
                .bytes()
                .take_while(|byte| !matches!(byte, b'e' | b'E'))
                .any(|byte| matches!(byte, b'1'..=b'9'))
        {
            let shown = display_literal(literal);
            return Err(source.wrong(&value, format!("{field} rounds to zero, got {shown}")));
        }
        Ok(Self(rate))
    }

    /// Reward calculations can use the multiplier without repeating configuration checks.
    pub fn get(self) -> f64 {
        self.0
    }
}

fn display_literal(literal: &str) -> String {
    let mut escaped = literal.escape_debug();
    // This limit only bounds the literal shown in a diagnostic.
    let mut shown: String = escaped.by_ref().take(64).collect();
    if escaped.next().is_some() {
        shown.push_str("...");
    }
    shown
}

fn missing(profile: &Source, field: &'static str) -> ContentError {
    ContentError(FileError::MissingRule {
        profile: profile.path.clone(),
        field,
    })
}

/// The source location of the last layer to declare a rule table.
struct RuleLocation {
    path: PathBuf,
    line: usize,
}

impl RuleLocation {
    fn of<T>(source: &Source, value: &Spanned<T>) -> Self {
        Self {
            path: source.path.clone(),
            line: crate::line_at(source.text.as_bytes(), value.span().start),
        }
    }

    fn missing(location: Option<&Self>, fallback: &Source, key: &str) -> ContentError {
        let (path, line) = location.map_or((fallback.path.as_path(), 1), |location| {
            (location.path.as_path(), location.line)
        });
        ContentError::new(path, line, format!("missing rule {key}"))
    }
}
