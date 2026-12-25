use std::num::{NonZeroU8, NonZeroU32};
use std::path::PathBuf;

use game::ExactDecimal;
use game::loot::{AdditionalTier, ExtraZenRules, MonsterDropNumbers, MonsterDropRules, OptionOdds};
use serde::Deserialize;
use toml::Spanned;

use super::{Table, missing};
use crate::{ContentError, Source, line_at};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MonsterDropLayer {
    common_threshold: Option<u32>,
    excellent_one_in: Option<NonZeroU32>,
    zen_threshold: Option<u32>,
    zen_extra: Option<Spanned<f64>>,
    common_options: Option<Table<OptionLayer>>,
    excellent_options: Option<Table<OptionLayer>>,
    additional: Option<Spanned<Vec<Table<TierLayer>>>>,
    extra_zen: Option<Table<ExtraLayer>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OptionLayer {
    skill_below: u32,
    luck_below: u32,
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
    one_in: NonZeroU32,
    remainder: u32,
    offset_from: i8,
    offset_count: NonZeroU8,
}

/// Each number uses the last layer that declares it.
#[derive(Default)]
pub(super) struct MonsterDropDraft {
    // Where the last layer declared the table, for what the rules reject.
    declared: Option<(PathBuf, usize)>,
    common_threshold: Option<u32>,
    excellent_one_in: Option<NonZeroU32>,
    zen_threshold: Option<u32>,
    zen_extra: Option<ExactDecimal>,
    common_options: Option<OptionOdds>,
    excellent_options: Option<OptionOdds>,
    additional: Option<[AdditionalTier; 3]>,
    extra_zen: Option<ExtraZenRules>,
}

impl MonsterDropDraft {
    pub(super) fn apply(
        &mut self,
        source: &Source,
        layer: Spanned<Table<MonsterDropLayer>>,
    ) -> Result<(), ContentError> {
        let line = line_at(source.text.as_bytes(), layer.span().start);
        self.declared = Some((source.path.clone(), line));
        let Table(layer) = layer.into_inner();
        if let Some(extra) = layer.zen_extra {
            let amount = ExactDecimal::canonical(*extra.get_ref())
                .ok_or_else(|| source.wrong(&extra, "loot.monsters.zen_extra must be finite and not negative"))?;
            self.zen_extra = Some(amount);
        }
        self.common_threshold = layer.common_threshold.or(self.common_threshold);
        self.excellent_one_in = layer.excellent_one_in.or(self.excellent_one_in);
        self.zen_threshold = layer.zen_threshold.or(self.zen_threshold);
        self.common_options = layer.common_options.map(odds).or(self.common_options);
        self.excellent_options = layer.excellent_options.map(odds).or(self.excellent_options);
        if let Some(tiers) = layer.additional {
            self.additional = Some(three_tiers(source, tiers)?);
        }
        let extra = |Table(extra): Table<ExtraLayer>| ExtraZenRules {
            one_in: extra.one_in,
            remainder: extra.remainder,
            offset_from: extra.offset_from,
            offset_count: extra.offset_count,
        };
        self.extra_zen = layer.extra_zen.map(extra).or(self.extra_zen);
        Ok(())
    }

    /// `None` when no layer declares the table.
    pub(super) fn resolve(self, profile: &Source) -> Result<Option<MonsterDropRules>, ContentError> {
        let Some((path, line)) = self.declared else {
            return Ok(None);
        };
        let absent = |field| missing(profile, field);
        let numbers = MonsterDropNumbers {
            common_threshold: self
                .common_threshold
                .ok_or_else(|| absent("loot.monsters.common_threshold"))?,
            excellent_one_in: self.excellent_one_in,
            zen_threshold: self
                .zen_threshold
                .ok_or_else(|| absent("loot.monsters.zen_threshold"))?,
            zen_extra: self.zen_extra.ok_or_else(|| absent("loot.monsters.zen_extra"))?,
            extra_zen: self.extra_zen,
            common_options: self
                .common_options
                .ok_or_else(|| absent("loot.monsters.common_options"))?,
            excellent_options: self
                .excellent_options
                .ok_or_else(|| absent("loot.monsters.excellent_options"))?,
            additional: self.additional.ok_or_else(|| absent("loot.monsters.additional"))?,
        };
        MonsterDropRules::new(numbers)
            .map(Some)
            .map_err(|error| ContentError::new(&path, line, format!("loot.monsters: {error}")))
    }
}

// A fixed array would let a fourth tier pass unread.
fn three_tiers(source: &Source, tiers: Spanned<Vec<Table<TierLayer>>>) -> Result<[AdditionalTier; 3], ContentError> {
    let span = tiers.span();
    let tiers = tiers.into_inner().into_iter().map(|Table(tier)| AdditionalTier {
        below: tier.below,
        grade: tier.grade,
    });
    <[AdditionalTier; 3]>::try_from(tiers.collect::<Vec<_>>()).map_err(|tiers| {
        let line = line_at(source.text.as_bytes(), span.start);
        let reason = format!("loot.monsters.additional needs 3 tiers, got {}", tiers.len());
        ContentError::new(&source.path, line, reason)
    })
}

fn odds(Table(layer): Table<OptionLayer>) -> OptionOdds {
    OptionOdds {
        skill_below: layer.skill_below,
        luck_below: layer.luck_below,
    }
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
