use std::num::{NonZeroU8, NonZeroU32};

use game::engagement::EngagementRules;

pub fn engagement_rules() -> EngagementRules {
    EngagementRules {
        noticed_turns: NonZeroU8::MIN.saturating_add(29),
        hit_turns: NonZeroU8::MIN.saturating_add(9),
        blocked_turns: NonZeroU8::MIN.saturating_add(9),
        flee_turns: NonZeroU8::MIN.saturating_add(1),
        interrupted_turns: NonZeroU8::MIN,
        rest_one_in: NonZeroU32::MIN.saturating_add(1),
        summon_neighbor_one_in: NonZeroU32::MIN.saturating_add(2),
        interrupt_min_damage: NonZeroU32::MIN.saturating_add(4),
        interrupt_one_in: NonZeroU32::MIN.saturating_add(25),
    }
}
