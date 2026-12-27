use std::num::{NonZeroU8, NonZeroU32};
use std::path::PathBuf;

use game::ExactDecimal;
use game::loot::{
    AdditionalTier, ExtraZenRules, MonsterDropNumbers, MonsterDropRules, MonsterDropRulesError, OptionOdds,
};
use serde::Deserialize;
use toml::Spanned;

use super::{RuleLocation, Table, missing};
use crate::{ContentError, Source, line_at};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MonsterDropLayer {
    common_threshold: Option<Spanned<u32>>,
    excellent_one_in: Option<Spanned<NonZeroU32>>,
    excellent_mask_below: Option<Spanned<Vec<u8>>>,
    zen_threshold: Option<Spanned<u32>>,
    zen_extra: Option<Spanned<f64>>,
    common_options: Option<Table<OptionLayer>>,
    excellent_options: Option<Table<OptionLayer>>,
    additional: Option<Spanned<Vec<Table<TierLayer>>>>,
    extra_zen: Option<Table<ExtraLayer>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OptionLayer {
    skill_below: Option<Spanned<u32>>,
    luck_below: Option<Spanned<u32>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TierLayer {
    below: u32,
    grade: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtraLayer {
    one_in: Option<Spanned<NonZeroU32>>,
    remainder: Option<Spanned<u32>>,
    offset_from: Option<Spanned<i8>>,
    offset_count: Option<Spanned<NonZeroU8>>,
}

// A value with the layer and line that wrote it, which later layers do not move.
struct Setting<T> {
    value: T,
    path: PathBuf,
    line: usize,
    field: &'static str,
}

impl<T> Setting<T> {
    fn new(source: &Source, value: Spanned<T>, field: &'static str) -> Self {
        Self {
            path: source.path.clone(),
            line: line_at(source.text.as_bytes(), value.span().start),
            value: value.into_inner(),
            field,
        }
    }

    fn error(&self, reason: &str) -> ContentError {
        ContentError::new(&self.path, self.line, format!("{}: {reason}", self.field))
    }

    fn origin(&self) -> String {
        format!("{}:{} {}", crate::diagnostic_path(&self.path), self.line, self.field)
    }
}

type Slot<T> = Option<Setting<T>>;

fn keep<T>(slot: &mut Slot<T>, source: &Source, value: Option<Spanned<T>>, field: &'static str) {
    if let Some(value) = value {
        *slot = Some(Setting::new(source, value, field));
    }
}

fn required<T: Copy>(slot: &Slot<T>, profile: &Source, field: &'static str) -> Result<T, ContentError> {
    slot.as_ref()
        .map(|setting| setting.value)
        .ok_or_else(|| missing(profile, field))
}

#[derive(Default)]
struct OptionDraft {
    skill_below: Slot<u32>,
    luck_below: Slot<u32>,
}

impl OptionDraft {
    fn apply(&mut self, source: &Source, layer: Option<Table<OptionLayer>>, [skill, luck]: [&'static str; 2]) {
        if let Some(Table(layer)) = layer {
            keep(&mut self.skill_below, source, layer.skill_below, skill);
            keep(&mut self.luck_below, source, layer.luck_below, luck);
        }
    }

    fn resolve(&self, profile: &Source, [skill, luck]: [&'static str; 2]) -> Result<OptionOdds, ContentError> {
        Ok(OptionOdds {
            skill_below: required(&self.skill_below, profile, skill)?,
            luck_below: required(&self.luck_below, profile, luck)?,
        })
    }
}

const COMMON: [&str; 2] = [
    "loot.monsters.common_options.skill_below",
    "loot.monsters.common_options.luck_below",
];
const EXCELLENT: [&str; 2] = [
    "loot.monsters.excellent_options.skill_below",
    "loot.monsters.excellent_options.luck_below",
];
const ONE_IN: &str = "loot.monsters.extra_zen.one_in";
const EXCELLENT_MASK: &str = "loot.monsters.excellent_mask_below";
const REMAINDER: &str = "loot.monsters.extra_zen.remainder";
const OFFSET_FROM: &str = "loot.monsters.extra_zen.offset_from";
const OFFSET_COUNT: &str = "loot.monsters.extra_zen.offset_count";

#[derive(Default)]
struct ExtraDraft {
    one_in: Slot<NonZeroU32>,
    remainder: Slot<u32>,
    offset_from: Slot<i8>,
    offset_count: Slot<NonZeroU8>,
}

impl ExtraDraft {
    fn apply(&mut self, source: &Source, layer: ExtraLayer) {
        keep(&mut self.one_in, source, layer.one_in, ONE_IN);
        keep(&mut self.remainder, source, layer.remainder, REMAINDER);
        keep(&mut self.offset_from, source, layer.offset_from, OFFSET_FROM);
        keep(&mut self.offset_count, source, layer.offset_count, OFFSET_COUNT);
    }

    fn resolve(&self, profile: &Source) -> Result<ExtraZenRules, ContentError> {
        Ok(ExtraZenRules {
            one_in: required(&self.one_in, profile, ONE_IN)?,
            remainder: required(&self.remainder, profile, REMAINDER)?,
            offset_from: required(&self.offset_from, profile, OFFSET_FROM)?,
            offset_count: required(&self.offset_count, profile, OFFSET_COUNT)?,
        })
    }
}

/// Each number uses the last layer that declares it, and the tier list is replaced whole.
#[derive(Default)]
pub(super) struct MonsterDropDraft {
    location: Option<RuleLocation>,
    common_threshold: Slot<u32>,
    excellent_one_in: Slot<NonZeroU32>,
    excellent_mask_below: Slot<[u8; 6]>,
    zen_threshold: Slot<u32>,
    zen_extra: Slot<ExactDecimal>,
    common_options: OptionDraft,
    excellent_options: OptionDraft,
    additional: Slot<[AdditionalTier; 3]>,
    extra_zen: Option<ExtraDraft>,
}

impl MonsterDropDraft {
    pub(super) fn apply(
        &mut self,
        source: &Source,
        layer: Spanned<Table<MonsterDropLayer>>,
    ) -> Result<(), ContentError> {
        self.location = Some(RuleLocation::of(source, &layer));
        let Table(layer) = layer.into_inner();
        if let Some(extra) = layer.zen_extra {
            let amount = ExactDecimal::canonical(*extra.get_ref())
                .ok_or_else(|| source.wrong(&extra, "loot.monsters.zen_extra must be finite and not negative"))?;
            let amount = Spanned::new(extra.span(), amount);
            self.zen_extra = Some(Setting::new(source, amount, "loot.monsters.zen_extra"));
        }
        if let Some(tiers) = layer.additional {
            let tiers = three_tiers(source, tiers)?;
            self.additional = Some(Setting::new(source, tiers, "loot.monsters.additional"));
        }
        if let Some(mask) = layer.excellent_mask_below {
            let thresholds = <[u8; 6]>::try_from(mask.get_ref().as_slice())
                .map_err(|_| source.wrong(&mask, format!("{EXCELLENT_MASK} needs six thresholds")))?;
            MonsterDropRules::check_excellent_mask(thresholds)
                .map_err(|error| source.wrong(&mask, format!("{EXCELLENT_MASK}: {error}")))?;
            let thresholds = Spanned::new(mask.span(), thresholds);
            self.excellent_mask_below = Some(Setting::new(source, thresholds, EXCELLENT_MASK));
        }
        let field = "loot.monsters.common_threshold";
        keep(&mut self.common_threshold, source, layer.common_threshold, field);
        let field = "loot.monsters.excellent_one_in";
        keep(&mut self.excellent_one_in, source, layer.excellent_one_in, field);
        let field = "loot.monsters.zen_threshold";
        keep(&mut self.zen_threshold, source, layer.zen_threshold, field);
        self.common_options.apply(source, layer.common_options, COMMON);
        self.excellent_options.apply(source, layer.excellent_options, EXCELLENT);
        if let Some(Table(extra)) = layer.extra_zen {
            self.extra_zen.get_or_insert_default().apply(source, extra);
        }
        Ok(())
    }

    /// `None` when no layer declares the table.
    pub(super) fn resolve(self, profile: &Source) -> Result<Option<MonsterDropRules>, ContentError> {
        if self.location.is_none() {
            return Ok(None);
        }
        let numbers = self.numbers(profile)?;
        MonsterDropRules::new(numbers)
            .map(Some)
            .map_err(|error| self.blame(error).unwrap_or_else(|| missing(profile, "loot.monsters")))
    }

    fn numbers(&self, profile: &Source) -> Result<MonsterDropNumbers, ContentError> {
        let extra_zen = self.extra_zen.as_ref().map(|extra| extra.resolve(profile));
        Ok(MonsterDropNumbers {
            common_threshold: required(&self.common_threshold, profile, "loot.monsters.common_threshold")?,
            excellent_one_in: self.excellent_one_in.as_ref().map(|setting| setting.value),
            excellent_mask_below: self
                .excellent_mask_below
                .as_ref()
                .map(|setting| setting.value)
                .ok_or_else(|| RuleLocation::missing(self.location.as_ref(), profile, EXCELLENT_MASK))?,
            zen_threshold: required(&self.zen_threshold, profile, "loot.monsters.zen_threshold")?,
            zen_extra: required(&self.zen_extra, profile, "loot.monsters.zen_extra")?,
            extra_zen: extra_zen.transpose()?,
            common_options: self.common_options.resolve(profile, COMMON)?,
            excellent_options: self.excellent_options.resolve(profile, EXCELLENT)?,
            additional: required(&self.additional, profile, "loot.monsters.additional")?,
        })
    }

    // The rules name a kind of fault; this finds who wrote the number at fault.
    fn blame(&self, error: MonsterDropRulesError) -> Option<ContentError> {
        let reason = error.to_string();
        match error {
            MonsterDropRulesError::ExcellentNeverDrops => Some(self.excellent_one_in.as_ref()?.error(&reason)),
            MonsterDropRulesError::ExcellentMask => Some(self.excellent_mask_below.as_ref()?.error(&reason)),
            MonsterDropRulesError::ExtraRemainder { .. } => {
                let extra = self.extra_zen.as_ref()?;
                let against = extra.one_in.as_ref()?.origin();
                Some(extra.remainder.as_ref()?.error(&format!("{reason}, set at {against}")))
            }
            MonsterDropRulesError::ExtraOffsets { .. } => {
                let extra = self.extra_zen.as_ref()?;
                let against = extra.offset_count.as_ref()?.origin();
                Some(
                    extra
                        .offset_from
                        .as_ref()?
                        .error(&format!("{reason}, set at {against}")),
                )
            }
            MonsterDropRulesError::OptionOdds { below } => self.blame_odds(below, &reason),
            MonsterDropRulesError::AdditionalGrade { .. } => Some(self.additional.as_ref()?.error(&reason)),
        }
    }

    // Searched in the order the rules check them, so equal faces blame the same one.
    fn blame_odds(&self, below: u32, reason: &str) -> Option<ContentError> {
        let (common, excellent) = (&self.common_options, &self.excellent_options);
        let options = [
            &common.skill_below,
            &common.luck_below,
            &excellent.skill_below,
            &excellent.luck_below,
        ];
        let option = options.into_iter().flatten().find(|setting| setting.value == below);
        match option {
            Some(setting) => Some(setting.error(reason)),
            None => Some(self.additional.as_ref()?.error(reason)),
        }
    }
}

// A fixed array would let a fourth tier pass unread.
fn three_tiers(
    source: &Source,
    tiers: Spanned<Vec<Table<TierLayer>>>,
) -> Result<Spanned<[AdditionalTier; 3]>, ContentError> {
    let span = tiers.span();
    let read = tiers.into_inner().into_iter().map(|Table(tier)| AdditionalTier {
        below: tier.below,
        grade: tier.grade,
    });
    <[AdditionalTier; 3]>::try_from(read.collect::<Vec<_>>())
        .map(|tiers| Spanned::new(span.clone(), tiers))
        .map_err(|tiers| {
            let line = line_at(source.text.as_bytes(), span.start);
            let reason = format!("loot.monsters.additional needs 3 tiers, got {}", tiers.len());
            ContentError::new(&source.path, line, reason)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMPLETE: &str = "[monsters]
common_threshold = 70
excellent_one_in = 60
zen_threshold = 10
zen_extra = 7.0
extra_zen = { one_in = 400, remainder = 1, offset_from = -2, offset_count = 3 }
common_options = { skill_below = 6, luck_below = 4 }
excellent_options = { skill_below = 100, luck_below = 1 }
additional = [{ below = 4, grade = 3 }, { below = 8, grade = 2 }, { below = 12, grade = 1 }]
excellent_mask_below = [100, 32, 32, 0, 0, 0]
";

    #[derive(Deserialize)]
    struct File {
        monsters: Spanned<Table<MonsterDropLayer>>,
    }

    fn load(text: String) -> Result<Option<MonsterDropRules>, ContentError> {
        load_layers(&[("profile.toml", &text)])
    }

    fn load_layers(layers: &[(&str, &str)]) -> Result<Option<MonsterDropRules>, ContentError> {
        let mut draft = MonsterDropDraft::default();
        let mut sources = Vec::new();
        for &(path, text) in layers {
            let source = Source {
                path: path.into(),
                text: text.to_owned(),
            };
            let file: File = source.parse()?;
            draft.apply(&source, file.monsters)?;
            sources.push(source);
        }
        draft.resolve(&sources[0])
    }

    fn over(base: &str, world: &str) -> Result<Option<MonsterDropRules>, ContentError> {
        let world = format!("[monsters]\n{world}\n");
        load_layers(&[("repack.toml", base), ("world.toml", &world)])
    }

    #[test]
    fn a_complete_table_is_accepted() {
        assert!(load(COMPLETE.to_owned()).expect("complete").is_some());
    }

    fn without(field: &str) -> String {
        let kept = COMPLETE.lines().filter(|line| !line.starts_with(&format!("{field} =")));
        kept.collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn a_table_missing_a_required_number_names_it() {
        let required = [
            "common_threshold",
            "zen_threshold",
            "zen_extra",
            "common_options",
            "excellent_options",
            "additional",
        ];
        for field in required {
            let error = load(without(field)).expect_err(field).to_string();

            assert!(error.contains(&format!("loot.monsters.{field}")), "{error}");
        }
    }

    #[test]
    fn the_excellent_route_and_the_extra_piles_may_be_left_out() {
        for field in ["excellent_one_in", "extra_zen"] {
            let loaded = load(without(field)).expect(field);

            assert!(loaded.is_some(), "{field}");
        }
    }

    #[test]
    fn a_fourth_additional_tier_is_not_silently_dropped() {
        let extra = COMPLETE.replace("grade = 1 }]", "grade = 1 }, { below = 99, grade = 7 }]");

        let error = load(extra).expect_err("four tiers").to_string();

        assert!(error.contains("loot.monsters.additional"), "{error}");
    }

    #[test]
    fn a_later_layer_overrides_one_number_of_a_nested_table() {
        let overrides = [
            ("extra_zen = { one_in = 200 }", "one_in = 400,", "one_in = 200,"),
            (
                "common_options = { skill_below = 9 }",
                "skill_below = 6,",
                "skill_below = 9,",
            ),
            (
                "common_options = { luck_below = 9 }",
                "luck_below = 4 ",
                "luck_below = 9 ",
            ),
            (
                "excellent_options = { skill_below = 9 }",
                "skill_below = 100,",
                "skill_below = 9,",
            ),
            (
                "excellent_options = { luck_below = 9 }",
                "luck_below = 1 ",
                "luck_below = 9 ",
            ),
        ];
        for (world, from, to) in overrides {
            let layered = over(COMPLETE, world).expect(world);

            assert_eq!(layered, load(COMPLETE.replace(from, to)).expect(world), "{world}");
        }
    }

    #[test]
    fn a_nested_table_still_incomplete_after_every_layer_names_the_number() {
        let partial = [
            ("extra_zen", "extra_zen = { one_in = 200 }", "extra_zen.remainder"),
            (
                "common_options",
                "common_options = { skill_below = 9 }",
                "common_options.luck_below",
            ),
            (
                "excellent_options",
                "excellent_options = { luck_below = 9 }",
                "excellent_options.skill_below",
            ),
        ];
        for (left_out, world, named) in partial {
            let error = over(&without(left_out), world).expect_err(world).to_string();

            assert!(error.contains(&format!("loot.monsters.{named}")), "{error}");
        }
    }

    #[test]
    fn an_invalid_inherited_number_is_reported_where_it_was_written() {
        let invalid = [
            (
                "luck_below = 4 ",
                "luck_below = 101 ",
                "repack.toml:7: loot.monsters.common_options.luck_below",
            ),
            ("grade = 3", "grade = 8", "repack.toml:9: loot.monsters.additional"),
            (
                "excellent_one_in = 60",
                "excellent_one_in = 1",
                "repack.toml:3: loot.monsters.excellent_one_in",
            ),
            (
                "offset_from = -2",
                "offset_from = 126",
                "repack.toml:6: loot.monsters.extra_zen.offset_from",
            ),
        ];
        for (from, to, origin) in invalid {
            let base = COMPLETE.replace(from, to);

            let error = over(&base, "zen_threshold = 5").expect_err(origin).to_string();

            assert!(error.starts_with(origin), "{error}");
        }
    }

    #[test]
    fn an_override_that_strands_an_inherited_remainder_names_both_origins() {
        let error = over(COMPLETE, "extra_zen = { one_in = 1 }")
            .expect_err("remainder 1 of 1")
            .to_string();

        assert!(
            error.starts_with("repack.toml:6: loot.monsters.extra_zen.remainder"),
            "{error}"
        );
        assert!(error.contains("world.toml:2 loot.monsters.extra_zen.one_in"), "{error}");
    }
}
