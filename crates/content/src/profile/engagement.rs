use std::num::{NonZeroU8, NonZeroU32};

use game::engagement::EngagementRules;
use serde::Deserialize;

#[derive(Deserialize)]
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

impl EngagementLayer {
    pub(super) fn apply(self, rules: &mut EngagementRules) {
        rules.noticed_turns = self.noticed_turns.unwrap_or(rules.noticed_turns);
        rules.hit_turns = self.hit_turns.unwrap_or(rules.hit_turns);
        rules.blocked_turns = self.blocked_turns.unwrap_or(rules.blocked_turns);
        rules.flee_turns = self.flee_turns.unwrap_or(rules.flee_turns);
        rules.interrupted_turns = self.interrupted_turns.unwrap_or(rules.interrupted_turns);
        rules.rest_one_in = self.rest_one_in.unwrap_or(rules.rest_one_in);
        rules.summon_neighbor_one_in = self.summon_neighbor_one_in.unwrap_or(rules.summon_neighbor_one_in);
        rules.interrupt_min_damage = self.interrupt_min_damage.unwrap_or(rules.interrupt_min_damage);
        rules.interrupt_one_in = self.interrupt_one_in.unwrap_or(rules.interrupt_one_in);
    }
}
