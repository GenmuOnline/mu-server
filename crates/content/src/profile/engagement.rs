use std::num::{NonZeroU8, NonZeroU32};

use game::engagement::EngagementRules;
use serde::Deserialize;
use toml::Spanned;

use super::Table;
use crate::{ContentError, Source};

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EngagementLayer {
    noticed_turns: Option<NonZeroU8>,
    hit_turns: Option<NonZeroU8>,
    blocked_turns: Option<NonZeroU8>,
    flee_turns: Option<NonZeroU8>,
    interrupted_turns: Option<NonZeroU8>,
    rest_one_in: Option<NonZeroU32>,
    summon_neighbor_one_in: Option<NonZeroU32>,
    interrupt_min_damage: Option<NonZeroU32>,
    interrupt_one_in: Option<NonZeroU32>,
}

#[derive(Default)]
pub(super) struct EngagementDraft {
    values: EngagementLayer,
    declaration: Option<(std::path::PathBuf, usize)>,
}

impl EngagementDraft {
    pub(super) fn apply(&mut self, source: &Source, layer: Spanned<Table<EngagementLayer>>) {
        self.declaration = Some((
            source.path.clone(),
            crate::line_at(source.text.as_bytes(), layer.span().start),
        ));
        let Table(layer) = layer.into_inner();
        self.values.noticed_turns = layer.noticed_turns.or(self.values.noticed_turns);
        self.values.hit_turns = layer.hit_turns.or(self.values.hit_turns);
        self.values.blocked_turns = layer.blocked_turns.or(self.values.blocked_turns);
        self.values.flee_turns = layer.flee_turns.or(self.values.flee_turns);
        self.values.interrupted_turns = layer.interrupted_turns.or(self.values.interrupted_turns);
        self.values.rest_one_in = layer.rest_one_in.or(self.values.rest_one_in);
        self.values.summon_neighbor_one_in = layer.summon_neighbor_one_in.or(self.values.summon_neighbor_one_in);
        self.values.interrupt_min_damage = layer.interrupt_min_damage.or(self.values.interrupt_min_damage);
        self.values.interrupt_one_in = layer.interrupt_one_in.or(self.values.interrupt_one_in);
    }

    pub(super) fn resolve(self, profile: &Source) -> Result<EngagementRules, ContentError> {
        let (path, line) = self
            .declaration
            .as_ref()
            .map_or((profile.path.as_path(), 1), |(path, line)| (path.as_path(), *line));
        let absent = |key| ContentError::new(path, line, format!("missing rule monsters.engagement.{key}"));
        let rules = self.values;
        Ok(EngagementRules {
            noticed_turns: rules.noticed_turns.ok_or_else(|| absent("noticed_turns"))?,
            hit_turns: rules.hit_turns.ok_or_else(|| absent("hit_turns"))?,
            blocked_turns: rules.blocked_turns.ok_or_else(|| absent("blocked_turns"))?,
            flee_turns: rules.flee_turns.ok_or_else(|| absent("flee_turns"))?,
            interrupted_turns: rules.interrupted_turns.ok_or_else(|| absent("interrupted_turns"))?,
            rest_one_in: rules.rest_one_in.ok_or_else(|| absent("rest_one_in"))?,
            summon_neighbor_one_in: rules
                .summon_neighbor_one_in
                .ok_or_else(|| absent("summon_neighbor_one_in"))?,
            interrupt_min_damage: rules
                .interrupt_min_damage
                .ok_or_else(|| absent("interrupt_min_damage"))?,
            interrupt_one_in: rules.interrupt_one_in.ok_or_else(|| absent("interrupt_one_in"))?,
        })
    }
}
