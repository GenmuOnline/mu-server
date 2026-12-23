use std::num::{NonZeroU8, NonZeroU32};
use std::path::PathBuf;
use std::time::Duration;

use game::{AttackSpeedError, AttackSpeedMode, AttackSpeedRules};
use serde::Deserialize;
use toml::Spanned;

use super::missing;
use crate::{ContentError, Source, line_at};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Observe,
    Limit,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AttackSpeedLayer {
    mode: Option<Mode>,
    credits: Option<Spanned<NonZeroU8>>,
    base_interval_milliseconds: Option<NonZeroU32>,
    milliseconds_per_speed: Option<Spanned<f64>>,
    minimum_interval_milliseconds: Option<Spanned<NonZeroU32>>,
}

/// Where a value was written, kept to report a conflict found after all layers are merged.
struct Origin {
    path: PathBuf,
    line: usize,
}

impl Origin {
    fn of<T>(source: &Source, value: &Spanned<T>) -> Self {
        Self {
            path: source.path.clone(),
            line: line_at(source.text.as_bytes(), value.span().start),
        }
    }
}

#[derive(Default)]
pub(super) struct AttackSpeedDraft {
    mode: Option<Mode>,
    credits: Option<(NonZeroU8, Origin)>,
    base: Option<NonZeroU32>,
    per_speed: Option<Duration>,
    minimum: Option<(NonZeroU32, Origin)>,
}

impl AttackSpeedDraft {
    pub(super) fn apply(&mut self, source: &Source, layer: AttackSpeedLayer) -> Result<(), ContentError> {
        self.mode = layer.mode.or(self.mode);
        self.base = layer.base_interval_milliseconds.or(self.base);
        if let Some(credits) = layer.credits {
            self.credits = Some((*credits.get_ref(), Origin::of(source, &credits)));
        }
        if let Some(minimum) = layer.minimum_interval_milliseconds {
            self.minimum = Some((*minimum.get_ref(), Origin::of(source, &minimum)));
        }
        if let Some(value) = layer.milliseconds_per_speed {
            let milliseconds = *value.get_ref();
            let step = Duration::try_from_secs_f64(milliseconds / 1000.0).map_err(|_| {
                let reason = format!("attack_speed.milliseconds_per_speed cannot be a duration, got {milliseconds}");
                source.wrong(&value, reason)
            })?;
            self.per_speed = Some(step);
        }
        Ok(())
    }

    /// A world that declares nothing has no control; a world that declares part of it is mistaken.
    pub(super) fn resolve(self, profile: &Source) -> Result<Option<AttackSpeedRules>, ContentError> {
        if self.is_empty() {
            return Ok(None);
        }
        let absent = |field| missing(profile, field);
        let mode = match self.mode.ok_or_else(|| absent("attack_speed.mode"))? {
            Mode::Observe => AttackSpeedMode::Observe,
            Mode::Limit => AttackSpeedMode::Limit,
        };
        let (credits, credits_origin) = self.credits.ok_or_else(|| absent("attack_speed.credits"))?;
        let base = self
            .base
            .ok_or_else(|| absent("attack_speed.base_interval_milliseconds"))?;
        let per_speed = self
            .per_speed
            .ok_or_else(|| absent("attack_speed.milliseconds_per_speed"))?;
        let (minimum, minimum_origin) = self
            .minimum
            .ok_or_else(|| absent("attack_speed.minimum_interval_milliseconds"))?;
        let milliseconds = |value: NonZeroU32| Duration::from_millis(value.get().into());
        AttackSpeedRules::new(mode, credits, milliseconds(base), per_speed, milliseconds(minimum))
            .map(Some)
            .map_err(|error| {
                let origin = match error {
                    AttackSpeedError::TooManyCredits(_) => credits_origin,
                    _ => minimum_origin,
                };
                ContentError::new(&origin.path, origin.line, format!("attack_speed: {error}"))
            })
    }

    fn is_empty(&self) -> bool {
        self.mode.is_none()
            && self.credits.is_none()
            && self.base.is_none()
            && self.per_speed.is_none()
            && self.minimum.is_none()
    }
}
