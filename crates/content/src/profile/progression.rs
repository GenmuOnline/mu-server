use std::collections::BTreeMap;
use std::num::NonZeroU16;

use game::{ClassKey, LevelPoints, PointTier, ProgressionRules};
use serde::Deserialize;
use toml::Spanned;

use super::{Table, missing};
use crate::{ClassData, ContentError, Source, diagnostic_path, line_at};

/// A layer replaces each limit on its own and the whole tier list of a class.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProgressionLayer {
    maximum_level: Option<Spanned<NonZeroU16>>,
    maximum_stat_value: Option<NonZeroU16>,
    #[serde(default)]
    stat_points: BTreeMap<String, Spanned<Table<ClassPointsLayer>>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClassPointsLayer {
    by_level: Vec<Table<TierLayer>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TierLayer {
    from_level: u16,
    points: u16,
}

/// Where an effective value was written, to name it when a later layer contradicts it.
struct Origin {
    source: std::path::PathBuf,
    line: usize,
}

impl Origin {
    fn of<T>(source: &Source, value: &Spanned<T>) -> Self {
        Self {
            source: source.path.clone(),
            line: line_at(source.text.as_bytes(), value.span().start),
        }
    }
}

struct ClassDraft {
    points: LevelPoints,
    last_level: u16,
    origin: Origin,
}

#[derive(Default)]
pub(super) struct ProgressionDraft {
    maximum_level: Option<(u16, Origin)>,
    maximum_stat_value: Option<u16>,
    classes: BTreeMap<ClassKey, ClassDraft>,
}

impl ProgressionDraft {
    pub(super) fn apply(
        &mut self,
        source: &Source,
        layer: ProgressionLayer,
        classes: &[ClassData],
    ) -> Result<(), ContentError> {
        if let Some(level) = layer.maximum_level {
            self.maximum_level = Some((level.get_ref().get(), Origin::of(source, &level)));
        }
        if let Some(value) = layer.maximum_stat_value {
            self.maximum_stat_value = Some(value.get());
        }
        for (name, table) in layer.stat_points {
            let key = ClassKey(name);
            if !classes.iter().any(|class| class.key == key) {
                let shown = crate::escape_controls(&key.0);
                return Err(source.wrong(&table, format!("progression.stat_points.{shown}: unknown class")));
            }
            let draft = read_class(source, &key, table)?;
            self.classes.insert(key, draft);
        }
        Ok(())
    }

    /// Tiers without any limit only refine a generation that has levelling, so they give no rules.
    pub(super) fn resolve(
        self,
        profile: &Source,
        classes: &[ClassData],
    ) -> Result<Option<ProgressionRules>, ContentError> {
        if self.maximum_level.is_none() && self.maximum_stat_value.is_none() {
            return Ok(None);
        }
        let (maximum_level, cap) = self
            .maximum_level
            .ok_or_else(|| missing(profile, "progression.maximum_level"))?;
        if let Some(class) = classes.iter().find(|class| !self.classes.contains_key(&class.key)) {
            let reason = format!("progression.stat_points.{}: no stat points for this class", class.key.0);
            return Err(ContentError::new(&profile.path, 1, reason));
        }
        let mut stat_points = BTreeMap::new();
        for (key, draft) in self.classes {
            if draft.last_level > maximum_level {
                return Err(stranded(&key, &draft, maximum_level, &cap));
            }
            stat_points.insert(key, draft.points);
        }
        Ok(Some(ProgressionRules {
            maximum_level,
            maximum_stat_value: self
                .maximum_stat_value
                .ok_or_else(|| missing(profile, "progression.maximum_stat_value"))?,
            stat_points,
        }))
    }
}

fn read_class(
    source: &Source,
    key: &ClassKey,
    table: Spanned<Table<ClassPointsLayer>>,
) -> Result<ClassDraft, ContentError> {
    let origin = Origin::of(source, &table);
    let span = table.span();
    let Table(layer) = table.into_inner();
    let tiers: Vec<_> = layer
        .by_level
        .into_iter()
        .map(|Table(tier)| PointTier {
            from_level: tier.from_level,
            points: tier.points,
        })
        .collect();
    let last_level = tiers.last().map_or(0, |tier| tier.from_level);
    let points = LevelPoints::new(tiers).ok_or_else(|| {
        let reason = format!(
            "progression.stat_points.{}.by_level: levels must increase and the first be 2 or lower",
            key.0
        );
        source.wrong(&Spanned::new(span, ()), reason)
    })?;
    Ok(ClassDraft {
        points,
        last_level,
        origin,
    })
}

fn stranded(key: &ClassKey, draft: &ClassDraft, maximum_level: u16, cap: &Origin) -> ContentError {
    let reason = format!(
        "progression.stat_points.{}: a tier starts at {}, above maximum_level {maximum_level} set at {}:{}",
        key.0,
        draft.last_level,
        diagnostic_path(&cap.source),
        cap.line
    );
    ContentError::new(&draft.origin.source, draft.origin.line, reason)
}
