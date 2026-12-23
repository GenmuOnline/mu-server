//! Support skills: what they give, who may receive it and how long it lasts.

use std::collections::BTreeMap;
use std::num::NonZeroU16;
use std::time::Duration;

use game::items::Requirements;
use game::recovery::{Amount, Pool, Vitals};
use game::{
    Aid, Arrival, Cell, ClassKey, Direction, Growth, MapNumber, MapRules, PlayerId, Support, SupportCast,
    SupportRefusal, Terrain, World,
};

const MAP: MapNumber = MapNumber(0);
const VIEW: u8 = 8;
const ELF: &str = "fairy_elf";

fn world() -> World {
    let terrain = Terrain::new(Box::new([0; 65_536]));
    World::new(BTreeMap::from([(
        MAP,
        MapRules {
            terrain,
            view_cells: VIEW,
            step: Duration::from_millis(10),
            start_tolerance_cells: 3,
            longest_path_steps: 14,
        },
    )]))
}

fn enter(world: &mut World, class: &str, x: u8) -> PlayerId {
    let arrival = Arrival {
        name: format!("{class}{x}"),
        class: ClassKey(class.to_owned()),
        map: MAP,
        cell: Cell { x, y: 100 },
        facing: Direction::South,
    };
    world.enter(arrival, &mut Vec::new()).expect("open terrain")
}

fn stats(energy: u16) -> Requirements {
    Requirements {
        energy,
        ..Requirements::default()
    }
}

fn divisor(value: u16) -> NonZeroU16 {
    NonZeroU16::new(value).expect("a divisor")
}

fn heal() -> Support {
    Support::Heal(Growth {
        per_level: 5,
        energy_divisor: divisor(5),
    })
}

fn cast(
    world: &mut World,
    support: &Support,
    (caster, receiver): (PlayerId, PlayerId),
    energy: u16,
) -> Result<Aid, SupportRefusal> {
    world.support(SupportCast {
        caster,
        receiver,
        support,
        stats: stats(energy),
        skill_level: 0,
    })
}

#[test]
fn a_heal_follows_the_elfs_energy() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    let friend = enter(&mut world, "dark_knight", 101);

    assert_eq!(cast(&mut world, &heal(), (elf, friend), 50), Ok(Aid::Heal(15)));
}

#[test]
fn a_heal_stops_at_the_maximum() {
    let mut vitals = Vitals::new(99, 0, 0);

    vitals.heal(15, Pool::whole(100, 0));

    assert_eq!(vitals.life, Amount::from_units(100));
}

#[test]
fn a_heal_does_not_raise_the_dead() {
    let mut vitals = Vitals::new(0, 0, 0);

    vitals.heal(15, Pool::whole(100, 0));

    assert_eq!(vitals.life, Amount::default());
}

#[test]
fn a_support_needs_a_player_in_view() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    let far = enter(&mut world, ELF, 100 + VIEW + 1);

    assert_eq!(
        cast(&mut world, &heal(), (elf, far), 50),
        Err(SupportRefusal::OutOfView)
    );
}

#[test]
fn a_heal_does_not_reach_a_dead_player() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    let friend = enter(&mut world, ELF, 101);
    world.set_fallen(friend, true);

    assert_eq!(
        cast(&mut world, &heal(), (elf, friend), 50),
        Err(SupportRefusal::ReceiverDead)
    );
}

#[test]
fn a_dead_caster_supports_nobody() {
    let mut world = world();
    let elf = enter(&mut world, ELF, 100);
    world.set_fallen(elf, true);

    assert_eq!(
        cast(&mut world, &heal(), (elf, elf), 50),
        Err(SupportRefusal::CasterDead)
    );
}
