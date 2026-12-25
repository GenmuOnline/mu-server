use std::num::{NonZeroU8, NonZeroU32};
use std::time::Duration;

use game::skills::AreaLimits;
use serde::Deserialize;

use super::{Table, missing};
use crate::{ContentError, Source};

/// One layer of `[skills]`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SkillsLayer {
    area: Option<Table<AreaLayer>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AreaLayer {
    window_milliseconds: Option<NonZeroU32>,
    lists_per_cast: Option<NonZeroU8>,
    targets_per_list: Option<NonZeroU8>,
}

#[derive(Default)]
pub(super) struct AreaDraft {
    window: Option<NonZeroU32>,
    lists: Option<NonZeroU8>,
    targets: Option<NonZeroU8>,
}

impl AreaDraft {
    pub(super) fn apply(&mut self, layer: SkillsLayer) {
        let Some(Table(area)) = layer.area else {
            return;
        };
        self.window = area.window_milliseconds.or(self.window);
        self.lists = area.lists_per_cast.or(self.lists);
        self.targets = area.targets_per_list.or(self.targets);
    }

    /// A world that declares nothing has no limits; a world that declares part of them is mistaken.
    pub(super) fn resolve(self, profile: &Source) -> Result<Option<AreaLimits>, ContentError> {
        if self.window.is_none() && self.lists.is_none() && self.targets.is_none() {
            return Ok(None);
        }
        let absent = |field| missing(profile, field);
        let window = self.window.ok_or_else(|| absent("skills.area.window_milliseconds"))?;
        Ok(Some(AreaLimits {
            window: Duration::from_millis(window.get().into()),
            lists_per_cast: self.lists.ok_or_else(|| absent("skills.area.lists_per_cast"))?.get(),
            targets_per_list: self
                .targets
                .ok_or_else(|| absent("skills.area.targets_per_list"))?
                .get(),
        }))
    }
}
