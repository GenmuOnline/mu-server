pub fn monster_limits() -> game::MonsterLimits {
    game::MonsterLimits {
        birth_attempts: std::num::NonZeroU16::MIN.saturating_add(99),
        pending_messages: std::num::NonZeroU8::MIN.saturating_add(9),
    }
}
