//! Who of the finisher's party counts when the death is confirmed.

use super::*;

/// The hero and a second knight stand by the monster; `prepare` moves or changes the third.
fn third_member(prepare: impl FnOnce(&mut Band)) -> Vec<u64> {
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT, KNIGHT]);
    prepare(&mut band);
    band.hunt();
    assert_eq!(piles(&band.arena), [31]);
    band.paid()
}

const COUNTED: [u64; 3] = [12, 12, 12];
const EXCLUDED: [u64; 3] = [14, 14, 0];

#[test]
fn a_member_nine_cells_from_the_monster_counts() {
    let paid = third_member(|band| band.place(2, MAP, 110, 100));

    assert_eq!(paid, COUNTED);
}

#[test]
fn a_member_ten_cells_from_the_monster_does_not_count() {
    let paid = third_member(|band| band.place(2, MAP, 111, 100));

    assert_eq!(paid, EXCLUDED);
}

#[test]
fn distance_to_the_monster_is_euclidean_and_truncated() {
    // 9.89 cells and 10.63 cells from the monster at (101, 100).
    let inside = third_member(|band| band.place(2, MAP, 108, 107));
    let outside = third_member(|band| band.place(2, MAP, 108, 108));

    assert_eq!((inside, outside), (COUNTED.to_vec(), EXCLUDED.to_vec()));
}

#[test]
fn a_member_on_another_map_does_not_count() {
    let paid = third_member(|band| band.place(2, OTHER_MAP, 101, 100));

    assert_eq!(paid, EXCLUDED);
}

#[test]
fn a_member_who_lost_the_connection_does_not_count() {
    let paid = third_member(|band| {
        let player = band.members[2];
        band.arena.sim.detach(player);
    });

    assert_eq!(paid, EXCLUDED);
}

#[test]
fn a_member_on_the_way_out_does_not_count() {
    let paid = third_member(|band| {
        let player = band.members[2];
        band.arena.sim.stop_for_exit(player);
    });

    assert_eq!(paid, EXCLUDED);
}

#[test]
fn a_dead_member_still_connected_nine_cells_away_counts() {
    let paid = third_member(|band| {
        band.place(2, MAP, 110, 100);
        fall(&mut band.arena, band.members[2]);
    });

    assert_eq!(paid, COUNTED);
}

/// Kills a member with a monster's blow, under death rules that leave a fresh character its experience.
fn fall(arena: &mut Arena, player: PlayerId) {
    let share = LevelTier {
        from_level: 6,
        percent: 2,
    };
    let rank = RankPenalty {
        experience: LevelTiers::new(vec![share]).expect("tiers"),
        zen: LevelTiers::default(),
        main_vault_zen: LevelTiers::default(),
        item_drop: None::<ItemDrop>,
    };
    let area = RespawnArea::new(Cell { x: 130, y: 110 }, Cell { x: 131, y: 111 }).expect("area");
    let rules = DeathRules {
        respawn_after: Duration::from_secs(3),
        respawn_pulse_milliseconds: NonZeroU32::new(1000).expect("pulse"),
        hero_system: false,
        respawn_attempts: 50,
        respawn_areas: BTreeMap::from([(MAP, area)]),
        ranks: std::array::from_fn(|_| rank.clone()),
    };
    let handle = DeathHandle::new(Arc::new(rules), Arc::new(|| Some(0)), 10);
    arena.sim.clients.get_mut(&player).expect("a client").death = Some(handle);
    arena.sim.damage_player(player, 500, DeathCause::Monster);
    assert!(arena.sim.is_dead(player), "the member lives");
}

/// A level 65 monster finished from ten cells away by a member of this level.
fn level_65_finished_from_afar(finisher_level: u16) -> (Vec<u64>, Vec<u32>) {
    let strong = MonsterKind { level: 65, ..monster() };
    let mut band = Band::facing(season_one(), strong, &[("dark_knight", finisher_level), KNIGHT, KNIGHT]);
    band.place(0, MAP, 111, 100);
    let finisher = band.members[0];
    band.confirm_blow_of(finisher, finisher_level);
    // The level of the death is the one that prices it, whatever the finisher grows to later.
    dress(&mut band.arena, finisher, 30 - finisher_level);
    band.answer(1_050);
    (band.paid(), piles(&band.arena))
}

#[test]
fn an_excluded_finisher_of_level_ten_still_sets_the_high_level_total() {
    let (paid, floor) = level_65_finished_from_afar(10);

    assert_eq!(paid, [0, 849, 849]);
    assert_eq!(floor, [1_423]);
}

#[test]
fn an_excluded_finisher_of_level_twenty_lowers_the_high_level_total() {
    let (paid, floor) = level_65_finished_from_afar(20);

    assert_eq!(paid, [0, 848, 848]);
    assert_eq!(floor, [1_421]);
}

#[test]
fn an_excluded_finisher_takes_no_part_and_leaves_the_zen_of_the_whole_total() {
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT, KNIGHT]);
    band.place(0, MAP, 111, 100);
    band.confirm_blow_of(band.members[0], 10);

    band.answer(1_050);

    assert_eq!(band.paid(), [0, 14, 14]);
    assert_eq!(piles(&band.arena), [31]);
}

#[test]
fn a_party_with_nobody_near_is_settled_with_nothing() {
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT]);
    band.place(0, MAP, 111, 100);
    band.place(1, MAP, 111, 100);
    band.confirm_blow_of(band.members[0], 10);

    band.answer(1_050);

    assert_eq!(band.paid(), [0, 0]);
    assert_eq!(piles(&band.arena), Vec::<u32>::new());
    assert_eq!(counts(&band.arena), (1, 0, 0));
    assert_eq!(losses(&band.arena), (0, 0));
}
