//! The jump of a character within its map, as players see it.

mod engagement_rules;
mod monster_limits;

use std::collections::BTreeMap;
use std::num::{NonZeroU16, NonZeroU32};
use std::time::Duration;

use game::{
    Arrival, Attribute, Cell, ClassKey, Dice, Direction, Fact, MapNumber, MapRules, MonsterKind, Npc, NpcKind, Path,
    PlayerId, Sighting, Spawn, SpawnFacing, TeleportOrder, TeleportRefusal, Terrain, World,
};

const MAP: MapNumber = MapNumber(0);
const REACH: u8 = 8;
const START: Cell = cell(100, 100);

const fn cell(x: u8, y: u8) -> Cell {
    Cell { x, y }
}

fn world(attributes: &[(Cell, u8)]) -> World {
    let Ok(mut cells): Result<Box<[u8; 65_536]>, _> = vec![0; 65_536].into_boxed_slice().try_into() else {
        panic!("terrain must have 65,536 cells");
    };
    for &(cell, attribute) in attributes {
        cells[usize::from(cell.y) * 256 + usize::from(cell.x)] = attribute;
    }
    let rules = MapRules {
        terrain: Terrain::new(cells),
        view_cells: 10,
        step: Duration::from_millis(10),
        start_tolerance_cells: 3,
        longest_path_steps: 14,
    };
    World::new(
        BTreeMap::from([(MAP, rules)]),
        hit_rules::REPACK,
        engagement_rules::engagement_rules(),
    )
}

fn enter(world: &mut World, name: &str, at: Cell) -> PlayerId {
    let arrival = Arrival {
        name: name.into(),
        class: ClassKey("dark_wizard".into()),
        map: MAP,
        cell: at,
        facing: Direction::South,
    };
    match world.enter(arrival, &mut Vec::new()) {
        Ok(player) => player,
        Err(error) => panic!("could not place {name} at {at:?}: {error}"),
    }
}

fn sighting(player: PlayerId, name: &str, at: Cell) -> Sighting {
    Sighting {
        player,
        name: name.into(),
        class: ClassKey("dark_wizard".into()),
        cell: at,
        target: at,
        facing: Direction::South,
    }
}

struct NoRolls;

impl Dice for NoRolls {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        panic!("unexpected roll with {sides} sides");
    }
}

const LOST: Cell = cell(91, 100);
const NEAR: Cell = cell(99, 100);
const FOUND: Cell = cell(117, 100);
const KEPT: Cell = cell(103, 100);

struct Furniture {
    near_npc: u16,
    lost_npc: u16,
    found_npc: u16,
    lost_monster: u16,
    lost_item: u16,
    kept_monster: u16,
    kept_item: u16,
}

fn npc(at: Cell) -> Npc {
    Npc {
        key: "vault".into(),
        kind: NpcKind::Vault,
        map: MAP,
        cell: at,
        facing: Direction::South,
        class: 240,
        interaction_range: 5,
    }
}

fn dragon_at(at: Cell) -> Spawn {
    Spawn {
        id: None,
        monster: "dragon".into(),
        map: MAP,
        start: at,
        end: at,
        distance: 0,
        facing: SpawnFacing::from(0),
        count: NonZeroU16::MIN,
        life: None,
        respawn: None,
    }
}

fn dragon() -> MonsterKind {
    MonsterKind {
        key: "dragon".into(),
        number: 2,
        attribute: Attribute(0),
        level: 1,
        life: NonZeroU32::MIN,
        min_damage: 1,
        max_damage: 1,
        defense: 0,
        magic_defense: 0,
        accuracy: 1,
        evasion: 1,
        move_range: 0,
        attack_type: 0,
        attack_range: 1,
        view_range: 1,
        move_interval: Duration::from_secs(1),
        attack_interval: Duration::from_secs(1),
        respawn: Duration::from_secs(10),
        item_rate: NonZeroU32::MIN,
        money_rate: NonZeroU32::MIN,
        max_item_level: 0,
        skill: 0,
        resistances: [0; 4],
    }
}

fn drop_item(world: &mut World, owner: PlayerId, item: u128, at: Cell) -> u16 {
    let Some(reservation) = world.reserve_ground_drop(owner, item, at) else {
        panic!("could not reserve a drop at {at:?}");
    };
    assert!(world.confirm_ground_drop(reservation, &mut Vec::new()));
    reservation.key
}

fn monster_on(world: &World, viewer: PlayerId, at: Cell) -> u16 {
    let seen = world.monster_sightings(viewer);
    let Some(monster) = seen.iter().find(|monster| monster.cell == at) else {
        panic!("no monster in view at {at:?}");
    };
    monster.index
}

/// A wizard with an NPC, a monster and an item beside them, behind them and ahead.
fn furnished_world() -> (World, PlayerId, Furniture) {
    let mut world = world(&[]);
    assert!(world.set_npcs(vec![npc(NEAR), npc(LOST), npc(FOUND)]));
    let spawns = [dragon_at(LOST), dragon_at(FOUND), dragon_at(KEPT)];
    assert_eq!(
        world.set_monsters(&[dragon()], &spawns, &mut NoRolls, monster_limits::monster_limits()),
        Ok(Vec::new())
    );
    let wizard = enter(&mut world, "wizard", START);
    let lost_monster = monster_on(&world, wizard, LOST);
    let kept_monster = monster_on(&world, wizard, KEPT);
    let kept_item = drop_item(&mut world, wizard, 3, KEPT);
    let lost_item = drop_item(&mut world, wizard, 1, LOST);
    drop_item(&mut world, wizard, 2, FOUND);
    let furniture = Furniture {
        near_npc: 1,
        lost_npc: 2,
        found_npc: 3,
        lost_monster,
        lost_item,
        kept_monster,
        kept_item,
    };
    (world, wizard, furniture)
}

fn to(at: Cell) -> TeleportOrder {
    TeleportOrder { to: at, reach: REACH }
}

fn assert_refused(world: &mut World, player: PlayerId, order: TeleportOrder, refusal: TeleportRefusal) {
    let before = world.where_is(player);
    let mut facts = Vec::new();
    assert_eq!(world.teleport(player, order, &mut facts), Err(refusal));
    assert_eq!(world.where_is(player), before);
    assert_eq!(facts, []);
}

#[test]
fn a_teleport_moves_up_to_eight_cells_along_each_axis() {
    for destination in [cell(108, 100), cell(100, 92), cell(92, 108), cell(108, 108)] {
        let mut world = world(&[]);
        let wizard = enter(&mut world, "wizard", START);

        assert_eq!(world.teleport(wizard, to(destination), &mut Vec::new()), Ok(()));

        assert_eq!(world.where_is(wizard), Some((MAP, destination)));
    }
}

#[test]
fn a_teleport_nine_cells_away_is_refused() {
    let mut world = world(&[]);
    let wizard = enter(&mut world, "wizard", START);

    for destination in [cell(109, 100), cell(91, 100), cell(100, 109), cell(100, 91)] {
        assert_refused(&mut world, wizard, to(destination), TeleportRefusal::OutOfReach);
    }
}

#[test]
fn a_teleport_needs_a_cell_without_any_attribute() {
    let destination = cell(104, 100);
    for attribute in [0x01, 0x02, 0x04, 0x08] {
        let mut world = world(&[(destination, attribute)]);
        let wizard = enter(&mut world, "wizard", START);

        assert_refused(&mut world, wizard, to(destination), TeleportRefusal::ClosedCell);
    }
}

#[test]
fn a_teleport_out_of_a_safe_zone_is_refused() {
    let mut world = world(&[(START, 0x01)]);
    let wizard = enter(&mut world, "wizard", START);

    assert_refused(&mut world, wizard, to(cell(104, 100)), TeleportRefusal::FromSafeZone);
}

#[test]
fn a_teleport_out_of_an_occupied_origin_is_allowed() {
    let mut world = world(&[(START, 0x02)]);
    let wizard = enter(&mut world, "wizard", START);

    assert_eq!(world.teleport(wizard, to(cell(104, 100)), &mut Vec::new()), Ok(()));
}

#[test]
fn a_teleport_may_land_where_another_player_stands() {
    let mut world = world(&[]);
    let wizard = enter(&mut world, "wizard", START);
    let other = enter(&mut world, "other", cell(104, 100));

    assert_eq!(world.teleport(wizard, to(cell(104, 100)), &mut Vec::new()), Ok(()));

    assert_eq!(world.where_is(wizard), world.where_is(other));
}

#[test]
fn a_dead_character_does_not_teleport() {
    let mut world = world(&[]);
    let wizard = enter(&mut world, "wizard", START);
    world.set_fallen(wizard, true);

    assert_refused(&mut world, wizard, to(cell(104, 100)), TeleportRefusal::Dead);
}

#[test]
fn a_character_who_left_does_not_teleport() {
    let mut world = world(&[]);
    let wizard = enter(&mut world, "wizard", START);
    world.leave(wizard, &mut Vec::new());

    assert_refused(&mut world, wizard, to(cell(104, 100)), TeleportRefusal::UnknownPlayer);
}

fn told(facts: &[Fact], player: PlayerId) -> Vec<Fact> {
    let addressed =
        |fact: &&Fact| matches!(fact, Fact::Appeared { to, .. } | Fact::Disappeared { to, .. } if *to == player);
    facts.iter().filter(addressed).cloned().collect()
}

#[test]
fn a_teleport_tells_each_player_only_what_changed_for_them() {
    let mut world = world(&[]);
    let wizard = enter(&mut world, "wizard", START);
    let kept = enter(&mut world, "kept", cell(103, 100));
    let lost = enter(&mut world, "lost", cell(90, 100));
    let found = enter(&mut world, "found", cell(118, 100));
    let destination = cell(108, 100);
    let mut facts = Vec::new();

    assert_eq!(world.teleport(wizard, to(destination), &mut facts), Ok(()));

    let gone = |to, who| Fact::Disappeared { to, who: vec![who] };
    let seen = |to, who| Fact::Appeared { to, who: vec![who] };
    let arrived = sighting(wizard, "wizard", destination);
    let found_there = sighting(found, "found", cell(118, 100));
    assert_eq!(told(&facts, wizard), [gone(wizard, lost), seen(wizard, found_there)]);
    assert_eq!(told(&facts, kept), [gone(kept, wizard), seen(kept, arrived.clone())]);
    assert_eq!(told(&facts, lost), [gone(lost, wizard)]);
    assert_eq!(told(&facts, found), [seen(found, arrived)]);
    assert_eq!(facts.len(), 6, "{facts:?}");
}

#[test]
fn a_teleport_keeps_the_monsters_npcs_and_items_still_in_view() {
    let (mut world, wizard, cast) = furnished_world();
    let mut facts = Vec::new();

    assert_eq!(world.teleport(wizard, to(cell(108, 100)), &mut facts), Ok(()));

    let expected = [
        Fact::NpcRangeLost {
            to: wizard,
            keys: vec![cast.near_npc],
        },
        Fact::NpcsDisappeared {
            to: wizard,
            keys: vec![cast.lost_npc],
        },
        Fact::MonstersDisappeared {
            to: wizard,
            keys: vec![cast.lost_monster],
        },
        Fact::GroundDisappeared {
            to: wizard,
            keys: vec![cast.lost_item],
        },
        Fact::NpcsAppeared {
            to: wizard,
            npcs: vec![cast.found_npc],
        },
    ];
    for fact in &expected {
        assert!(facts.contains(fact), "missing {fact:?} in {facts:?}");
    }
    assert!(facts.iter().any(|fact| matches!(fact,
        Fact::MonstersAppeared { monsters, .. } if monsters.len() == 1 && monsters[0].cell == FOUND)));
    assert!(facts.iter().any(|fact| matches!(fact,
        Fact::GroundAppeared { items, new: false, .. } if items.len() == 1 && items[0].cell == FOUND)));
    assert_eq!(facts.len(), expected.len() + 2, "{facts:?}");
    // Seven facts in all, none of them about what stayed in view.
    assert!(
        world
            .monster_sightings(wizard)
            .iter()
            .any(|seen| seen.index == cast.kept_monster)
    );
    assert!(
        world
            .ground_sightings(wizard)
            .iter()
            .any(|seen| seen.key == cast.kept_item)
    );
}

#[test]
fn a_teleport_drops_the_walk_in_progress() {
    let mut world = world(&[]);
    let wizard = enter(&mut world, "wizard", START);
    let witness = enter(&mut world, "witness", cell(102, 100));
    let path = Path {
        from: START,
        steps: vec![Direction::South; 3],
        facing: Direction::South,
    };
    world.walk(wizard, path, Duration::ZERO, &mut Vec::new());
    assert!(world.is_walking(wizard));
    let destination = cell(104, 100);
    let mut facts = Vec::new();

    assert_eq!(world.teleport(wizard, to(destination), &mut facts), Ok(()));
    world.advance(Duration::from_secs(1), &mut NoRolls, &mut facts);

    assert_eq!(world.where_is(wizard), Some((MAP, destination)));
    let arrived = Fact::Appeared {
        to: witness,
        who: vec![sighting(wizard, "wizard", destination)],
    };
    assert!(facts.contains(&arrived), "{facts:?}");
}

mod hit_rules;
