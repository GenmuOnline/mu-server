//! Who may take what a monster leaves, and for how long it lies there.

use std::collections::BTreeMap;
use std::time::Duration;

use game::{
    Arrival, Cell, ClassKey, Direction, Fact, GroundClaim, LootRefusal, MapNumber, MapRules, PlacedLoot, PlayerId,
    Terrain, World,
};

const MAP: MapNumber = MapNumber(0);
const PILE: Cell = Cell { x: 11, y: 10 };
const BLOCKED: Cell = Cell { x: 12, y: 10 };

fn at(milliseconds: u64) -> Duration {
    Duration::from_millis(milliseconds)
}

fn world() -> World {
    let Ok(mut cells): Result<Box<[u8; 65_536]>, _> = vec![0; 65_536].into_boxed_slice().try_into() else {
        panic!("terrain must have 65,536 cells");
    };
    cells[usize::from(BLOCKED.y) * 256 + usize::from(BLOCKED.x)] = 0x04;
    World::new(BTreeMap::from([(
        MAP,
        MapRules {
            terrain: Terrain::new(cells),
            view_cells: 7,
            step: at(10),
            start_tolerance_cells: 3,
            longest_path_steps: 14,
        },
    )]))
}

fn enter(world: &mut World, name: &str) -> PlayerId {
    let arrival = Arrival {
        name: name.into(),
        class: ClassKey("TestClass".into()),
        map: MAP,
        cell: Cell { x: 10, y: 10 },
        facing: Direction::South,
    };
    match world.enter(arrival, &mut Vec::new()) {
        Ok(player) => player,
        Err(error) => panic!("could not place {name}: {error}"),
    }
}

// Equipment of the repack: 30 seconds of priority out of 60 of life, appearing at 100 seconds.
fn equipment(owner: Option<PlayerId>) -> GroundClaim {
    GroundClaim::new(owner, at(100_000), at(30_000), at(60_000))
}

fn place(world: &mut World, claim: GroundClaim) -> PlacedLoot {
    match world.place_loot(MAP, PILE, claim, &mut Vec::new()) {
        Ok(loot) => loot,
        Err(refusal) => panic!("could not leave the loot: {refusal}"),
    }
}

fn may_take(world: &mut World, player: PlayerId, loot: PlacedLoot, now: u64) -> bool {
    let Some(reservation) = world.reserve_ground_pickup(player, loot.key, at(now)) else {
        return false;
    };
    assert!(world.finish_ground_pickup(reservation, false, &mut Vec::new()));
    true
}

#[test]
fn priority_ends_when_its_time_is_up() {
    let mut world = world();
    let (owner, other) = (enter(&mut world, "Owner"), enter(&mut world, "Other"));
    let loot = place(&mut world, equipment(Some(owner)));
    assert!(may_take(&mut world, owner, loot, 129_999));
    assert!(!may_take(&mut world, other, loot, 129_999));
    assert!(may_take(&mut world, other, loot, 130_000));
}

#[test]
fn life_ends_when_its_time_is_up_and_the_removal_is_told_once() {
    let mut world = world();
    let owner = enter(&mut world, "Owner");
    let loot = place(&mut world, equipment(Some(owner)));
    assert!(may_take(&mut world, owner, loot, 159_999));
    assert!(!may_take(&mut world, owner, loot, 160_000));
    let mut facts = Vec::new();
    assert_eq!(world.expire_loot(at(159_999), &mut facts), []);
    assert_eq!(world.expire_loot(at(160_000), &mut facts), [loot.identity]);
    assert_eq!(world.expire_loot(at(160_001), &mut facts), []);
    let told = facts
        .iter()
        .filter(|fact| matches!(fact, Fact::GroundDisappeared { to, keys } if *to == owner && keys == &[loot.key]));
    assert_eq!(told.count(), 1);
}

#[test]
fn loot_without_priority_is_for_anyone_as_it_appears() {
    let mut world = world();
    let (owner, other) = (enter(&mut world, "Owner"), enter(&mut world, "Other"));
    let claim = GroundClaim::new(Some(owner), at(100_000), Duration::ZERO, at(30_000));
    let loot = place(&mut world, claim);
    assert!(may_take(&mut world, other, loot, 100_000));
}

#[test]
fn loot_born_without_an_owner_is_free() {
    let mut world = world();
    let other = enter(&mut world, "Other");
    let loot = place(&mut world, equipment(None));
    assert!(may_take(&mut world, other, loot, 100_000));
}

#[test]
fn loot_of_a_departed_owner_keeps_its_times() {
    let mut world = world();
    let (owner, other) = (enter(&mut world, "Owner"), enter(&mut world, "Other"));
    let loot = place(&mut world, equipment(Some(owner)));
    world.leave(owner, &mut Vec::new());
    let newcomer = enter(&mut world, "Newcomer");
    assert!(!may_take(&mut world, other, loot, 125_000));
    assert!(!may_take(&mut world, newcomer, loot, 125_000));
    assert!(may_take(&mut world, other, loot, 130_000));
}

#[test]
fn a_departed_owners_loot_expires_on_time() {
    let mut world = world();
    let (owner, other) = (enter(&mut world, "Owner"), enter(&mut world, "Other"));
    let loot = place(&mut world, equipment(Some(owner)));
    world.leave(owner, &mut Vec::new());
    assert_eq!(world.expire_loot(at(159_999), &mut Vec::new()), []);
    assert!(may_take(&mut world, other, loot, 159_999));
    let mut facts = Vec::new();
    assert_eq!(world.expire_loot(at(160_000), &mut facts), [loot.identity]);
    let told = facts
        .iter()
        .filter(|fact| matches!(fact, Fact::GroundDisappeared { to, keys } if *to == other && keys == &[loot.key]));
    assert_eq!(told.count(), 1);
}

#[test]
fn a_third_party_waits_for_the_priority_and_stops_at_the_end_of_life() {
    let mut world = world();
    let (owner, other) = (enter(&mut world, "Owner"), enter(&mut world, "Other"));
    let loot = place(&mut world, equipment(Some(owner)));
    assert!(!may_take(&mut world, other, loot, 129_999));
    assert!(may_take(&mut world, other, loot, 130_000));
    assert!(may_take(&mut world, owner, loot, 130_000));
    assert!(may_take(&mut world, other, loot, 159_999));
    assert!(!may_take(&mut world, other, loot, 160_000));
}

// Public access is a claim without priority.
#[test]
fn public_loot_is_for_anyone_until_its_life_ends() {
    let mut world = world();
    let (owner, other) = (enter(&mut world, "Owner"), enter(&mut world, "Other"));
    let claim = GroundClaim::new(Some(owner), at(100_000), Duration::ZERO, at(60_000));
    let loot = place(&mut world, claim);
    for now in [129_999, 130_000, 159_999] {
        assert!(may_take(&mut world, owner, loot, now), "{now}");
        assert!(may_take(&mut world, other, loot, now), "{now}");
    }
    assert!(!may_take(&mut world, owner, loot, 160_000));
    assert!(!may_take(&mut world, other, loot, 160_000));
}

#[test]
fn priority_as_long_as_the_life_never_opens_to_others() {
    let mut world = world();
    let (owner, other) = (enter(&mut world, "Owner"), enter(&mut world, "Other"));
    let claim = GroundClaim::new(Some(owner), at(100_000), at(60_000), at(60_000));
    let loot = place(&mut world, claim);
    assert!(may_take(&mut world, owner, loot, 159_999));
    assert!(!may_take(&mut world, other, loot, 159_999));
    assert!(!may_take(&mut world, other, loot, 160_000));
    assert!(!may_take(&mut world, owner, loot, 160_000));
}

#[test]
fn a_reservation_outlives_the_deadline() {
    let mut world = world();
    let owner = enter(&mut world, "Owner");
    let loot = place(&mut world, equipment(Some(owner)));
    let reservation = world
        .reserve_ground_pickup(owner, loot.key, at(159_900))
        .expect("in time");
    assert_eq!(world.expire_loot(at(161_000), &mut Vec::new()), []);
    assert!(world.finish_ground_pickup(reservation, true, &mut Vec::new()));
}

#[test]
fn a_failed_late_pickup_does_not_reopen_the_item() {
    let mut world = world();
    let owner = enter(&mut world, "Owner");
    let loot = place(&mut world, equipment(Some(owner)));
    let reservation = world
        .reserve_ground_pickup(owner, loot.key, at(159_900))
        .expect("in time");
    assert!(world.finish_ground_pickup(reservation, false, &mut Vec::new()));
    assert!(!may_take(&mut world, owner, loot, 161_000));
    assert_eq!(world.expire_loot(at(161_000), &mut Vec::new()), [loot.identity]);
}

#[test]
fn an_item_a_player_dropped_does_not_expire_with_the_loot() {
    let mut world = world();
    let owner = enter(&mut world, "Owner");
    let drop = world.reserve_ground_drop(owner, 42, PILE).expect("room");
    assert!(world.confirm_ground_drop(drop, &mut Vec::new()));
    assert_eq!(world.expire_loot(Duration::MAX, &mut Vec::new()), []);
}

#[test]
fn an_unknown_map_is_named_as_such() {
    let mut world = world();
    let refused = world.place_loot(MapNumber(9), PILE, equipment(None), &mut Vec::new());
    assert_eq!(refused, Err(LootRefusal::UnknownMap));
}

#[test]
fn a_blocked_cell_or_a_full_floor_takes_no_loot() {
    let mut world = world();
    assert!(world.set_ground_capacity(1));
    let claim = equipment(None);
    let blocked = world.place_loot(MAP, BLOCKED, claim, &mut Vec::new());
    assert_eq!(blocked, Err(LootRefusal::Blocked));
    place(&mut world, claim);
    assert_eq!(
        world.place_loot(MAP, PILE, claim, &mut Vec::new()),
        Err(LootRefusal::Full)
    );
}
