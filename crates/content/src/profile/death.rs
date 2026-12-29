use std::collections::BTreeMap;
use std::num::{NonZeroU8, NonZeroU32};
use std::time::Duration;

use game::{Cell, DeathRules, ItemDrop, LevelTier, LevelTiers, MapNumber, PvpItemDrop, RankPenalty, RespawnArea};
use serde::Deserialize;
use toml::Spanned;

use super::{Table, missing};
use crate::{ContentError, Source};

// Same order as `game::Reputation`.
const RANKS: [&str; 6] = ["great_hero", "hero", "commoner", "warned", "outlaw", "murderer"];

/// A layer replaces whole values: an area list, or all the numbers of one rank.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeathLayer {
    respawn_milliseconds: Option<u64>,
    respawn_pulse_milliseconds: Option<NonZeroU32>,
    respawn_attempts: Option<NonZeroU8>,
    hero_system: Option<bool>,
    pvp_item_drop: Option<PvpItemDropLayer>,
    respawn_areas: Option<Vec<Spanned<Table<AreaLayer>>>>,
    #[serde(default)]
    ranks: BTreeMap<String, Spanned<Table<RankLayer>>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PvpItemDropLayer {
    maps: Vec<u8>,
    pk_item_drop: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AreaLayer {
    map: u8,
    from: [u8; 2],
    to: [u8; 2],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RankLayer {
    experience: Vec<Table<TierLayer>>,
    zen: Vec<Table<TierLayer>>,
    #[serde(default)]
    main_vault_zen: Vec<Table<TierLayer>>,
    item_one_in: u32,
    equipment_attempts: u8,
    backpack_attempts: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TierLayer {
    from_level: u16,
    percent: u8,
}

#[derive(Default)]
pub(super) struct DeathDraft {
    respawn_after: Option<Duration>,
    respawn_pulse_milliseconds: Option<NonZeroU32>,
    respawn_attempts: Option<NonZeroU8>,
    hero_system: Option<bool>,
    respawn_areas: Option<BTreeMap<MapNumber, RespawnArea>>,
    ranks: [Option<RankPenalty>; 6],
    pvp_item_drop: Option<PvpItemDrop>,
    declared: bool,
}

impl DeathDraft {
    pub(super) fn apply(&mut self, source: &Source, layer: DeathLayer) -> Result<(), ContentError> {
        self.declared = true;
        if let Some(milliseconds) = layer.respawn_milliseconds {
            self.respawn_after = Some(Duration::from_millis(milliseconds));
        }
        self.respawn_pulse_milliseconds = layer.respawn_pulse_milliseconds.or(self.respawn_pulse_milliseconds);
        self.respawn_attempts = layer.respawn_attempts.or(self.respawn_attempts);
        self.hero_system = layer.hero_system.or(self.hero_system);
        if let Some(rule) = layer.pvp_item_drop {
            self.pvp_item_drop = Some(PvpItemDrop {
                maps: rule.maps.into_iter().map(MapNumber).collect(),
                pk_item_drop: rule.pk_item_drop,
            });
        }
        if let Some(areas) = layer.respawn_areas {
            self.respawn_areas = Some(read_areas(source, areas)?);
        }
        for (name, rank) in layer.ranks {
            let slot = RANKS
                .iter()
                .position(|known| *known == name)
                .and_then(|index| self.ranks.get_mut(index));
            let Some(slot) = slot else {
                let shown = crate::escape_controls(&name);
                return Err(source.wrong(&rank, format!("death.ranks.{shown}: unknown reputation")));
            };
            *slot = Some(read_rank(source, &name, rank)?);
        }
        Ok(())
    }

    /// No rules at all is valid; a partial set is not.
    pub(super) fn resolve(self, profile: &Source) -> Result<Option<DeathRules>, ContentError> {
        if !self.declared {
            return Ok(None);
        }
        let ranks: Vec<_> = self
            .ranks
            .into_iter()
            .zip(RANK_FIELDS)
            .map(|(rank, field)| rank.ok_or_else(|| missing(profile, field)))
            .collect::<Result<_, _>>()?;
        Ok(Some(DeathRules {
            respawn_after: self
                .respawn_after
                .ok_or_else(|| missing(profile, "death.respawn_milliseconds"))?,
            respawn_pulse_milliseconds: self
                .respawn_pulse_milliseconds
                .ok_or_else(|| missing(profile, "death.respawn_pulse_milliseconds"))?,
            pvp_item_drop: self.pvp_item_drop,
            hero_system: self.hero_system.ok_or_else(|| missing(profile, "death.hero_system"))?,
            respawn_attempts: self
                .respawn_attempts
                .ok_or_else(|| missing(profile, "death.respawn_attempts"))?
                .get(),
            respawn_areas: self
                .respawn_areas
                .ok_or_else(|| missing(profile, "death.respawn_areas"))?,
            ranks: ranks.try_into().map_err(|_| missing(profile, "death.ranks"))?,
        }))
    }
}

const RANK_FIELDS: [&str; 6] = [
    "death.ranks.great_hero",
    "death.ranks.hero",
    "death.ranks.commoner",
    "death.ranks.warned",
    "death.ranks.outlaw",
    "death.ranks.murderer",
];

fn read_areas(
    source: &Source,
    areas: Vec<Spanned<Table<AreaLayer>>>,
) -> Result<BTreeMap<MapNumber, RespawnArea>, ContentError> {
    let mut read = BTreeMap::new();
    for spanned in areas {
        let Table(area) = spanned.get_ref();
        let cell = |[x, y]: [u8; 2]| Cell { x, y };
        let Some(rectangle) = RespawnArea::new(cell(area.from), cell(area.to)) else {
            return Err(source.wrong(&spanned, "death.respawn_areas: an area needs at least one cell"));
        };
        if read.insert(MapNumber(area.map), rectangle).is_some() {
            return Err(source.wrong(&spanned, format!("death.respawn_areas: map {} repeats", area.map)));
        }
    }
    Ok(read)
}

fn read_rank(source: &Source, name: &str, rank: Spanned<Table<RankLayer>>) -> Result<RankPenalty, ContentError> {
    let span = rank.span();
    let Table(rank) = rank.into_inner();
    let tiers = |layers: Vec<Table<TierLayer>>, field: &str| {
        let layers = layers.into_iter().map(|Table(tier)| LevelTier {
            from_level: tier.from_level,
            percent: tier.percent,
        });
        LevelTiers::new(layers.collect()).ok_or_else(|| {
            let reason = format!("death.ranks.{name}.{field}: levels must increase and percentages stay up to 100");
            source.wrong(&Spanned::new(span.clone(), ()), reason)
        })
    };
    Ok(RankPenalty {
        experience: tiers(rank.experience, "experience")?,
        zen: tiers(rank.zen, "zen")?,
        main_vault_zen: tiers(rank.main_vault_zen, "main_vault_zen")?,
        item_drop: NonZeroU32::new(rank.item_one_in).map(|one_in| ItemDrop {
            one_in,
            equipment_attempts: rank.equipment_attempts,
            backpack_attempts: rank.backpack_attempts,
        }),
    })
}
