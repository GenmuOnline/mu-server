//! The one text the console and the log give for each outcome of a reload.

use std::time::Duration;

use game::{ExactDecimal, KillRates};
use tracing::{info, warn};

pub(super) const UNCHANGED: &str = "the file is good; the reward rates did not change";

#[derive(Clone, Copy)]
pub(super) struct Applied {
    pub(super) previous: KillRates,
    pub(super) applied: KillRates,
    pub(super) rates_changed: bool,
    pub(super) rules_changed: bool,
    pub(super) world: i16,
    pub(super) turn: u64,
    pub(super) now: Duration,
}

pub(super) fn applied(change: &Applied, restart: Option<&str>) -> String {
    let headline = match (change.rates_changed, change.rules_changed) {
        (true, true) => "reward rates and MUna rules applied",
        (true, false) => "reward rates applied",
        _ => "MUna rules applied",
    };
    let [previous_xp, previous_common_chance, previous_zen] = decimals(change.previous);
    let [applied_xp, applied_common_chance, applied_zen] = decimals(change.applied);
    let (world, turn) = (change.world, change.turn);
    let now_ms = change.now.as_millis();
    info!(
        %previous_xp, %previous_common_chance, %previous_zen,
        %applied_xp, %applied_common_chance, %applied_zen,
        world, turn, %now_ms, restart_to_apply = restart,
        "{headline}"
    );
    let line = format!(
        "{headline} previous_xp={previous_xp} previous_common_chance={previous_common_chance} \
         previous_zen={previous_zen} applied_xp={applied_xp} applied_common_chance={applied_common_chance} \
         applied_zen={applied_zen} world={world} turn={turn} now_ms={now_ms}"
    );
    with_restart(line, restart)
}

pub(super) fn unchanged(restart: Option<&str>) -> String {
    info!(restart_to_apply = restart, "{UNCHANGED}");
    with_restart(UNCHANGED.to_owned(), restart)
}

pub(super) fn refused(reason: &str) -> String {
    warn!(reason, "reload refused");
    format!("reload refused: {reason}")
}

fn with_restart(line: String, restart: Option<&str>) -> String {
    match restart {
        Some(names) => format!("{line}\nrestart to apply: {names}"),
        None => line,
    }
}

fn decimals(rates: KillRates) -> [String; 3] {
    [
        rates.monster_experience_multiplier(),
        rates.common_chance_multiplier(),
        rates.zen_amount_multiplier(),
    ]
    .map(decimal)
}

fn decimal(value: f64) -> String {
    // Rates are finite and never negative, so the plain writing is never needed.
    ExactDecimal::canonical(value).map_or_else(|| value.to_string(), |decimal| decimal.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multipliers_read_as_the_canonical_decimal() {
        for (value, text) in [
            (1.0, "1.0"),
            (1.5, "1.5"),
            (2500.0, "2500.0"),
            (0.0, "0.0"),
            (-0.0, "0.0"),
            (0.1, "0.1"),
            (1e16, "10000000000000000.0"),
            (1e-5, "0.00001"),
            (0.428_571_428_571_428_55, "0.42857142857142855"),
            // Both decimals ending in 2 and 3 are as close to two to the minus twenty five.
            (2.0_f64.powi(-25), "2.9802322387695312e-8"),
        ] {
            assert_eq!(decimal(value), text);
        }
        assert_eq!(decimal(1e300), format!("1{}.0", "0".repeat(300)));
    }
}
