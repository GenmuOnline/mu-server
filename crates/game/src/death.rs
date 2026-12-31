//! What dying costs a character and where they come back, without I/O.

mod reputation;
mod settlement;

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;
use std::time::Duration;

use crate::{Cell, CharacterSlot, Dice, MapNumber, Terrain, experience_to_leave};
pub use reputation::{ReputationRecovery, ReputationState};
pub use settlement::{PenaltyReply, PenaltySettlement};

const EQUIPMENT_SLOTS: NonZeroU32 = NonZeroU32::MIN.saturating_add(11);
const BACKPACK_SLOTS: NonZeroU32 = NonZeroU32::MIN.saturating_add(63);

/// The rank a character holds at the moment of dying, from best to worst.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reputation {
    /// The best rank.
    GreatHero,
    /// Below the best rank.
    Hero,
    /// The starting rank.
    Commoner,
    /// First rank of a player killer.
    Warned,
    /// Second rank of a player killer.
    Outlaw,
    /// The worst rank.
    Murderer,
}

/// A percentage that applies from a level until the next tier starts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LevelTier {
    /// First level of the tier.
    pub from_level: u16,
    /// Share lost, at most 100.
    pub percent: u8,
}

/// Percentages by level. Levels below the first tier, or an empty table, lose nothing.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LevelTiers(Vec<LevelTier>);

impl LevelTiers {
    /// Requires strictly increasing levels and percentages up to 100.
    pub fn new(tiers: Vec<LevelTier>) -> Option<Self> {
        let ordered = tiers.windows(2).all(|pair| pair[0].from_level < pair[1].from_level);
        (ordered && tiers.iter().all(|tier| tier.percent <= 100)).then_some(Self(tiers))
    }

    /// The levels where the percentage can change, in increasing order.
    pub fn thresholds(&self) -> impl Iterator<Item = u16> + '_ {
        self.0.iter().map(|tier| tier.from_level)
    }

    fn percent_at(&self, level: u16) -> u64 {
        let reached = self.0.partition_point(|tier| tier.from_level <= level);
        let tier = reached.checked_sub(1).and_then(|index| self.0.get(index));
        tier.map_or(0, |tier| u64::from(tier.percent))
    }
}

/// The experience at which the current level started and the one that ends it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExperienceBand {
    /// Least experience of the level; death never takes a character below it.
    pub floor: u64,
    /// Experience that reaches the next level.
    pub ceiling: u64,
}

impl ExperienceBand {
    /// The stretch of the curve that a character of `level` is crossing.
    pub fn of_level(level: u16) -> Self {
        Self {
            floor: experience_to_leave(level.saturating_sub(1)),
            ceiling: experience_to_leave(level),
        }
    }
}

/// The chance of leaving an item on the floor and how the item is looked for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ItemDrop {
    /// One death in this many drops an item.
    pub one_in: NonZeroU32,
    /// Random worn slots tried before the backpack.
    pub equipment_attempts: u8,
    /// Random backpack slots tried.
    pub backpack_attempts: u8,
}

/// The penalties of one rank.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RankPenalty {
    /// Share of the level's experience band that is lost.
    pub experience: LevelTiers,
    /// Share of the carried Zen that is lost.
    pub zen: LevelTiers,
    /// Share of the main vault's Zen that is lost; empty charges no vault.
    pub main_vault_zen: LevelTiers,
    /// Absent when the rank never drops items.
    pub item_drop: Option<ItemDrop>,
}

impl RankPenalty {
    /// Experience left after dying, never below the floor of the level.
    pub fn experience_after_death(&self, level: u16, experience: u64, band: ExperienceBand) -> u64 {
        let width = band.ceiling.saturating_sub(band.floor);
        let percent = self.experience.percent_at(level);
        // Dividing last keeps the truncation of the original; splitting avoids overflow.
        let loss = width / 100 * percent + width % 100 * percent / 100;
        experience.saturating_sub(loss).max(band.floor.min(experience))
    }

    /// Carried balance left after dying.
    pub fn carried_zen_after_death(&self, level: u16, balance: u64) -> u64 {
        balance_after(&self.zen, level, balance)
    }

    /// Main vault balance left after dying.
    pub fn main_vault_zen_after_death(&self, level: u16, balance: u64) -> u64 {
        balance_after(&self.main_vault_zen, level, balance)
    }

    /// Picks the slot whose item stays on the floor, given the slots that hold a droppable item.
    pub fn roll_dropped_item(&self, equipped: &[u8], backpack: &[u8], dice: &mut dyn Dice) -> Option<CharacterSlot> {
        let drop = self.item_drop?;
        (dice.roll(drop.one_in) == 0)
            .then(|| drop.choose_slot(equipped, backpack, dice))
            .flatten()
    }
}

impl ItemDrop {
    /// Chooses a slot after the death has passed the chance roll.
    pub fn choose_slot(self, equipped: &[u8], backpack: &[u8], dice: &mut dyn Dice) -> Option<CharacterSlot> {
        let worn = first_hit(self.equipment_attempts, EQUIPMENT_SLOTS, equipped, dice);
        worn.map(CharacterSlot::Equipment)
            .or_else(|| first_hit(self.backpack_attempts, BACKPACK_SLOTS, backpack, dice).map(CharacterSlot::Backpack))
    }
}

/// Which ordinary maps allow a player death to drop an item.
#[derive(Clone, Debug)]
pub struct PvpItemDrop {
    /// Maps that use the PvP death item rule.
    pub maps: BTreeSet<MapNumber>,
    /// Whether a killer who is warned or worse may cause a drop.
    pub pk_item_drop: bool,
}

// The original divides first, so balances under 100 lose nothing.
fn balance_after(tiers: &LevelTiers, level: u16, balance: u64) -> u64 {
    balance - balance / 100 * tiers.percent_at(level)
}

fn first_hit(attempts: u8, slots: NonZeroU32, occupied: &[u8], dice: &mut dyn Dice) -> Option<u8> {
    if occupied.is_empty() {
        return None;
    }
    (0..attempts)
        .filter_map(|_| u8::try_from(dice.roll(slots)).ok())
        .find(|slot| occupied.contains(slot))
}

/// The cells where the characters of a map come back.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RespawnArea {
    from: Cell,
    width: NonZeroU32,
    height: NonZeroU32,
}

impl RespawnArea {
    /// The rectangle from `from` up to, but not including, `to`.
    pub fn new(from: Cell, to: Cell) -> Option<Self> {
        let side = |low: u8, high: u8| NonZeroU32::new(u32::from(high.checked_sub(low)?));
        Some(Self {
            from,
            width: side(from.x, to.x)?,
            height: side(from.y, to.y)?,
        })
    }

    fn draw(self, dice: &mut dyn Dice) -> Option<Cell> {
        let x = u8::try_from(dice.roll(self.width)).ok()?;
        let y = u8::try_from(dice.roll(self.height)).ok()?;
        Some(Cell {
            x: self.from.x.checked_add(x)?,
            y: self.from.y.checked_add(y)?,
        })
    }
}

/// Everything a world configures about dying.
#[derive(Clone, Debug)]
pub struct DeathRules {
    /// A character comes back once strictly more than this has passed.
    pub respawn_after: Duration,
    /// Deaths are only reviewed on multiples of this world time.
    pub respawn_pulse_milliseconds: NonZeroU32,
    /// Whether loading a character raises the three best ranks to hero.
    pub hero_system: bool,
    /// Item losses in PvP, when the profile enables them.
    pub pvp_item_drop: Option<PvpItemDrop>,
    /// Cells drawn before giving up on finding a walkable one.
    pub respawn_attempts: u8,
    /// Where each map brings its characters back.
    pub respawn_areas: BTreeMap<MapNumber, RespawnArea>,
    /// Penalties in the order of [`Reputation`].
    pub ranks: [RankPenalty; 6],
}

impl DeathRules {
    /// The penalties of the rank held at death.
    pub fn penalty(&self, reputation: Reputation) -> &RankPenalty {
        let [great_hero, hero, commoner, warned, outlaw, murderer] = &self.ranks;
        match reputation {
            Reputation::GreatHero => great_hero,
            Reputation::Hero => hero,
            Reputation::Commoner => commoner,
            Reputation::Warned => warned,
            Reputation::Outlaw => outlaw,
            Reputation::Murderer => murderer,
        }
    }

    /// Rolls the chance at death, then applies the killer's veto before any slot rolls.
    pub fn roll_pvp_item(
        &self,
        map: MapNumber,
        victim: Reputation,
        killer: Reputation,
        dice: &mut dyn Dice,
    ) -> Option<ItemDrop> {
        let rule = self.pvp_item_drop.as_ref().filter(|rule| rule.maps.contains(&map))?;
        let drop = self.penalty(victim).item_drop?;
        let won = dice.roll(drop.one_in) == 0;
        let vetoed =
            !rule.pk_item_drop && matches!(killer, Reputation::Warned | Reputation::Outlaw | Reputation::Murderer);
        (won && !vetoed).then_some(drop)
    }

    /// The rank a stored one becomes when the character is loaded, never at death.
    pub fn rank_on_load(&self, stored: Reputation) -> Reputation {
        match stored {
            Reputation::GreatHero | Reputation::Commoner if self.hero_system => Reputation::Hero,
            rank => rank,
        }
    }

    /// The first pulse at which strictly more than the respawn time has passed.
    pub fn respawn_at(&self, died_at: Duration) -> Duration {
        let pulse = u128::from(self.respawn_pulse_milliseconds.get());
        let deadline = died_at.saturating_add(self.respawn_after).as_millis();
        let due = (deadline / pulse + 1) * pulse;
        Duration::from_millis(u64::try_from(due).unwrap_or(u64::MAX))
    }

    /// Whether a character who died at `died_at` can come back now.
    pub fn may_respawn(&self, died_at: Duration, now: Duration) -> bool {
        now >= self.respawn_at(died_at)
    }

    /// A walkable cell of the map's respawn area, or the death cell when none is drawn.
    pub fn respawn_cell(&self, map: MapNumber, terrain: &Terrain, death_cell: Cell, dice: &mut dyn Dice) -> Cell {
        let Some(&area) = self.respawn_areas.get(&map) else {
            return death_cell;
        };
        (0..self.respawn_attempts)
            .filter_map(|_| area.draw(dice))
            .find(|&cell| terrain.can_walk(cell))
            .unwrap_or(death_cell)
    }
}
