use std::num::{NonZeroU8, NonZeroU16};
use std::time::Duration;

use game::{Cell, Fact, MapNumber, MonsterRules, Spawn, SpawnFacing, SummonRules};

use super::{AT, Arena};
use crate::test_monsters::bull_fighter;

const MAP: MapNumber = MapNumber(0);

pub(super) fn rules() -> MonsterRules {
    let millis = Duration::from_millis;
    MonsterRules {
        hunt_game_masters: false,
        summon: SummonRules {
            leash_cells: NonZeroU8::MIN.saturating_add(13),
            roam_cells: NonZeroU8::MIN.saturating_add(14),
            step: millis(200),
            follow_wait: millis(1000),
        },
        decision: millis(500),
        path_step: millis(300),
        path_nodes: 14,
        path_retreats: 9,
        rest: millis(500),
        stuck_rest: millis(1000),
        destination_attempts: NonZeroU8::MIN,
        diagonal_percent: NonZeroU16::MIN.saturating_add(129),
        chase: millis(400),
        blocked: millis(400),
        flee: millis(800),
        reaction: millis(100),
    }
}

pub(super) async fn with_bull_fighter() -> Arena {
    with_bull_fighters(1).await
}

pub(super) async fn with_bull_fighters(count: u8) -> Arena {
    let mut arena = Arena::new().await;
    let spawns: Vec<_> = (1..=count)
        .map(|offset| {
            let den = Cell {
                x: AT.x + offset,
                y: AT.y,
            };
            Spawn {
                id: None,
                monster: "bull_fighter".into(),
                map: MAP,
                start: den,
                end: den,
                distance: 0,
                facing: SpawnFacing::from(0),
                count: NonZeroU16::MIN,
                life: None,
                respawn: None,
            }
        })
        .collect();
    let mut kind = bull_fighter();
    kind.accuracy = 1;
    kind.max_damage = kind.min_damage;
    let sim = &mut arena.sim;
    assert_eq!(
        sim.world
            .set_monsters(&[kind], &spawns, &mut sim.dice, crate::test_monsters::monster_limits()),
        Ok(Vec::new())
    );
    sim.world.set_monster_rules(rules());
    arena
}

#[tokio::test]
async fn a_blow_lowers_life_once_and_the_next_can_kill_only_once() {
    let mut arena = with_bull_fighter().await;
    let mut hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    let monster = arena.sim.world.monster_sightings(player)[0].monster;
    let combat = arena
        .sim
        .clients
        .get_mut(&player)
        .expect("joined")
        .combat
        .as_mut()
        .expect("combat");
    let mut attributes = *combat.attributes();
    attributes.dodge = 0;
    attributes.defense = 3;
    combat.refit(attributes).expect("unevasive");
    let order = || Fact::MonsterStrike { monster, player };
    arena.sim.land_monster_blows(vec![order()]);
    hero.expects(&[0xc1, 7, 0x26, 0xff, 0, 94, 0]).await;
    assert!(hero.handle.inbox.pop().is_none());
    arena.hit(player, 90);
    arena.sim.land_monster_blows(vec![order(), order()]);
    hero.expects(&[0xc1, 5, 0x17, 0, 1]).await;
    hero.expects(&[0xc1, 7, 0x26, 0xff, 0, 0, 0]).await;
    let death = hero.handle.inbox.pop().expect("a single death");
    assert_eq!(death.serial, 1);
    assert!(hero.handle.inbox.pop().is_none());
    arena.sim.turn(Duration::from_secs(4));
    assert!(!arena.sim.is_dead(player));
    arena.sim.land_monster_blows(vec![order()]);
    let combat = arena.sim.clients[&player].combat.as_ref().expect("combat");
    assert_eq!(combat.life(), 94.0);
}

#[tokio::test]
async fn a_missed_blow_shows_a_miss_without_taking_life() {
    let mut arena = with_bull_fighter().await;
    let mut hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    let monster = arena.sim.world.monster_sightings(player)[0].monster;
    let combat = arena
        .sim
        .clients
        .get_mut(&player)
        .expect("joined")
        .combat
        .as_mut()
        .expect("combat");
    let mut attributes = *combat.attributes();
    attributes.dodge = 1;
    combat.refit(attributes).expect("evasive");
    arena
        .sim
        .land_monster_blows(vec![Fact::MonsterStrike { monster, player }]);
    hero.expects(&[0xc1, 8, 0xd7, 0, 1, 0, 0, 4]).await;
    assert_eq!(
        arena.sim.clients[&player].combat.as_ref().expect("combat").life(),
        110.0
    );
    assert!(hero.handle.inbox.pop().is_none());
}
