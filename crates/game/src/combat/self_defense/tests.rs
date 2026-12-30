use super::*;

fn fixture() -> (SelfDefense, [PlayerId; 8]) {
    let mut players = slotmap::SlotMap::with_key();
    let ids = std::array::from_fn(|_| players.insert(()));
    (
        SelfDefense::new(SelfDefenseRules {
            duration: Duration::from_secs(30),
            sweep_milliseconds: NonZeroU64::new(1000).unwrap(),
            capacity: NonZeroUsize::new(5).unwrap(),
        }),
        ids,
    )
}

fn visible(aggressor: PlayerId, victim: PlayerId) -> Aggression {
    Aggression {
        aggressor,
        victim,
        aggressor_hidden: false,
        victim_hidden: false,
    }
}

#[test]
fn the_sweep_keeps_the_equal_deadline_until_the_next_pass() {
    let (mut marks, [a, b, ..]) = fixture();
    marks.record(visible(a, b), Duration::ZERO);
    for milliseconds in [29_999, 30_000, 30_001] {
        assert!(marks.sweep(Duration::from_millis(milliseconds)).is_empty());
        assert!(marks.protects(b, a));
    }
    assert_eq!(marks.sweep(Duration::from_secs(31)), [visible(a, b)]);
    assert!(!marks.protects(b, a));
}

#[test]
fn the_aggressor_cannot_use_their_own_mark_or_get_a_reciprocal_mark() {
    let (mut marks, [a, b, ..]) = fixture();
    assert!(marks.record(visible(a, b), Duration::ZERO));
    assert!(!marks.record(visible(b, a), Duration::ZERO));
    assert!(marks.protects(b, a));
    assert!(!marks.protects(a, b));
}

#[test]
fn a_full_list_can_renew_without_replacing_a_victim() {
    let (mut marks, [a, b, c, d, e, f, g, _]) = fixture();
    for victim in [b, c, d, e, f] {
        assert!(marks.record(visible(a, victim), Duration::ZERO));
    }
    assert!(!marks.record(visible(a, g), Duration::from_secs(2)));
    assert!(!marks.record(visible(a, b), Duration::from_secs(2)));
    assert_eq!(marks.sweep(Duration::from_secs(31)).len(), 4);
    assert!(marks.protects(b, a));
    assert!(!marks.protects(g, a));
    assert!(marks.sweep(Duration::from_secs(32)).is_empty());
    assert_eq!(marks.sweep(Duration::from_secs(33)), [visible(a, b)]);
}

#[test]
fn respawn_clears_only_outgoing_marks() {
    let (mut marks, [a, b, c, ..]) = fixture();
    marks.record(visible(a, b), Duration::ZERO);
    marks.record(visible(c, a), Duration::ZERO);
    assert_eq!(marks.clear_outgoing(a), [visible(a, b)]);
    assert!(marks.protects(a, c));
    assert!(!marks.protects(b, a));
}

#[test]
fn final_exit_clears_both_directions() {
    let (mut marks, [a, b, c, ..]) = fixture();
    marks.record(visible(a, b), Duration::ZERO);
    marks.record(visible(c, a), Duration::ZERO);
    assert_eq!(marks.remove_player(a).len(), 2);
    assert!(!marks.protects(b, a));
    assert!(!marks.protects(a, c));
}

#[test]
fn retirement_keeps_concealment_from_different_blows_on_both_sides() {
    let (mut marks, [a, b, ..]) = fixture();
    let open = visible(a, b);
    assert!(marks.record(
        Aggression {
            aggressor_hidden: true,
            ..open
        },
        Duration::ZERO
    ));
    assert!(!marks.record(
        Aggression {
            victim_hidden: true,
            ..open
        },
        Duration::from_secs(1)
    ));
    assert!(!marks.record(open, Duration::from_secs(2)));
    assert_eq!(
        marks.sweep(Duration::from_secs(33)),
        [Aggression {
            aggressor_hidden: true,
            victim_hidden: true,
            ..open
        }]
    );
}
