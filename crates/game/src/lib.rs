//! Terrain, movement, visibility, combat and item placement without I/O.
#![deny(missing_docs)]

pub mod ammunition;
mod attack_reach;
mod attack_speed;
mod attributes;
mod cell;
mod combat;
mod death;
mod decimal;
mod dice;
pub mod durability;
pub mod engagement;
pub mod experience;
mod experience_proposal;
mod ground;
pub mod inventory;
pub mod items;
pub mod loot;
mod monster;
mod npc;
pub mod party;
mod progression;
pub mod recovery;
pub mod shop;
pub mod skills;
mod terrain;
pub mod trade;
mod vault;
mod view;
mod walk;
mod world;

pub use attack_reach::{AttackReachRules, WeaponReach};
pub use attack_speed::{AttackBudget, AttackSpeedError, AttackSpeedMode, AttackSpeedRules, AttackVerdict};
pub use attributes::{AmmunitionDamage, ClassCombat, CombatAttributes, CombatRules, CountedHands};
pub use cell::{Cell, Direction};
pub use combat::buffs::{Barrier, Buffs, CriticalIncrease, Fortitude, Halving, Raise, Support};
pub use combat::{
    Accuracy, Aggression, Ailment, Ailments, AttackOutcome, Attacker, AutomaticAreaTargets, Boost, DamageError,
    DamageRange, DamageSource, Defender, Hit, HitRules, Pace, PhysicalDamage, Resistances, SelfDefense,
    SelfDefenseRules, Spell, Spellcasting, Substitutions, VersusRules, Wizardry, resolve_hit, roll_accuracy,
};
pub(crate) use combat::{SkillForce, provokes, resolve_monster_hit, resolve_skill_hit};
pub use death::{
    DeathRules, ExperienceBand, ItemDrop, LevelTier, LevelTiers, PenaltyReply, PenaltySettlement, PvpItemDrop,
    RankPenalty, Reputation, ReputationRecovery, ReputationState, RespawnArea,
};
pub use decimal::ExactDecimal;
pub use dice::Dice;
pub use experience::{ExperienceError, Progress, Recipient, experience_to_leave};
pub use experience_proposal::{ExperienceProposal, ExperienceShare};
pub use ground::{GroundClaim, GroundIdentity, GroundIndex, LootPriority};
pub use inventory::{CharacterSlot, Grid, Inventory, InventoryError, Position, Size};
pub use monster::{
    Attribute, Contribution, Emotion, LifecycleRules, MonsterKind, MonsterLimits, MonsterRules, ReputationEnforcement,
    ReputationService, Spawn, SpawnFacing, SummonRules, accepts_destination, path,
};
pub use npc::{Npc, NpcKind};
pub use progression::{LevelPoints, PointTier, ProgressionRules};
pub use terrain::Terrain;
pub use vault::{
    MAX_CARRIED_ZEN, MAX_VAULT_ZEN, VaultFee, VaultFeeSource, VaultPosition, VaultPositions, VaultTransfer,
    VaultTransferError,
};
pub use view::{CastTarget, Fact, GroundSighting, Sighting, VisibilityUpdate};
pub use walk::Path;
pub use world::{
    Aid, Aided, AreaBlow, AreaCast, AreaHits, AreaList, AreaOutcome, Arrival, AttackJudges, AttackOrder, AttackRefusal,
    Bearer, Cast, CastOutcome, CastRefusal, Caster, ClassKey, Combatants, EnterError, ExperienceAnswer,
    ExperienceWaiting, Finisher, GroundDropReservation, GroundPickupReservation, Kill, KillId, KillRates, ListedArea,
    Location, LootRefusal, MapNumber, MapRules, MonsterId, MonsterSighting, MonsterTarget, OmittedBirth, PlacedLoot,
    PlayerCombatTarget, PlayerDefense, PlayerId, PlayerTarget, Released, RelocateError, Settlement, ShareMode,
    SpawnError, Stat, StatAdded, StatRefusal, Stats, Strike, StrikeOutcome, StrikeRefusal, SummonBlow, SummonOrder,
    SummonOutcome, SummonRefusal, SummonTarget, SupportCast, SupportOrder, SupportRefusal, SwingPace, Target,
    TeleportOrder, TeleportRefusal, Victim, World,
};
