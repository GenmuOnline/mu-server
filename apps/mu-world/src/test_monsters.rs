use std::num::{NonZeroU8, NonZeroU32};
use std::time::Duration;

use game::{Attribute, MonsterKind};

pub(crate) fn bull_fighter() -> MonsterKind {
    MonsterKind {
        key: "bull_fighter".into(),
        number: 0,
        attribute: Attribute(2),
        level: 6,
        life: NonZeroU32::MIN.saturating_add(119),
        min_damage: 19,
        max_damage: 26,
        defense: 6,
        magic_defense: 0,
        accuracy: 30,
        evasion: 6,
        move_range: 0,
        attack_type: 0,
        attack_range: 1,
        view_range: 5,
        move_interval: Duration::from_millis(400),
        attack_interval: Duration::from_millis(1600),
        respawn: Duration::from_secs(10),
        item_rate: NonZeroU32::MIN,
        money_rate: NonZeroU32::MIN,
        max_item_level: 5,
        skill: 0,
        resistances: [0; 4],
    }
}

pub(crate) fn monster_limits() -> game::MonsterLimits {
    game::MonsterLimits {
        birth_attempts: std::num::NonZeroU16::MIN.saturating_add(99),
        pending_messages: std::num::NonZeroU8::MIN.saturating_add(9),
    }
}

pub(crate) const HIT_RULES: game::HitRules = game::HitRules {
    lucky_hit_percent: 3,
    lucky_damage_percent: 20,
    excellent_extra_percent: 20,
};

pub(crate) fn engagement_rules() -> game::engagement::EngagementRules {
    game::engagement::EngagementRules {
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
