//! The accumulated experience each level asks for.

/// Experience that leaves `level` behind; level zero asks for none.
pub fn experience_to_leave(level: u16) -> u64 {
    let level = u64::from(level);
    let over = level.saturating_sub(350);
    10 * level * level * (level + 9) + 1000 * over * over * (over + 9)
}

#[cfg(test)]
mod tests {
    use super::experience_to_leave;

    #[test]
    fn the_curve_matches_the_game_server_below_and_above_level_350() {
        assert_eq!(experience_to_leave(0), 0);
        assert_eq!(experience_to_leave(1), 100);
        assert_eq!(experience_to_leave(387), 656_059_240);
    }
}
