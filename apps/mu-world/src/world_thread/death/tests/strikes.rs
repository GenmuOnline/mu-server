use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};
use std::path::Path;
use std::time::Duration;

use game::inventory::equipment::EquipmentItem;
use game::items::{ItemInstance, OptionKind, Requirements};
use game::{
    Cell, CombatAttributes, Fact, MapNumber, MonsterKind, MonsterRules, MonsterSighting, Spawn, SpawnFacing,
    SummonRules,
};

use super::{AT, Arena, DamageOutcome, Hero};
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
        reflect_delay: millis(10),
    }
}

pub(super) async fn with_bull_fighter() -> Arena {
    with_bull_fighters(1).await
}

pub(super) async fn with_bull_fighters(count: u8) -> Arena {
    with_monsters(count, bull_fighter()).await
}

async fn with_monsters(count: u8, mut kind: MonsterKind) -> Arena {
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

#[tokio::test]
async fn an_excellent_shield_reduces_twenty_five_damage_and_reflects_one() {
    let (mut arena, mut hero, seen) = excellent_match().await;
    super::self_defense::enable(&mut arena);
    let player = hero.player;
    let sim = &mut arena.sim;
    sim.land_monster_blows(vec![Fact::MonsterStrike {
        monster: seen.monster,
        player,
    }]);
    assert_eq!(sim.clients[&player].combat.as_ref().unwrap().life(), 86.0);
    hero.expects(&[0xc1, 8, 0xd7, 0, 1, 0, 24, 0]).await;
    sim.turn(Duration::from_millis(10));
    assert_eq!(sim.world.monster_sightings(player), [seen]);

    let mut facts = Vec::new();
    sim.world.advance(Duration::from_millis(11), &mut sim.dice, &mut facts);
    let kills: Vec<_> = crate::world_thread::experience::kills_in(&facts).collect();
    assert_eq!(kills.len(), 1);
    assert_eq!(kills[0].finisher.player, player);
    assert_eq!(kills[0].finishing_damage, 1);
    sim.request_experience(kills);
    sim.land_monster_blows(facts);
    assert!(sim.world.monster_sightings(player).is_empty());
    let [high, low] = seen.index.to_be_bytes();
    hero.expects(&[0xc1, 5, 0x17, high, low]).await;
    let damage = [0xc1, 8, 0xd7, high, low, 0, 1, 0];
    assert!(!hero.seen.windows(damage.len()).any(|packet| packet == damage));
    assert_eq!(sim.experience_stats.borrow().without_experience, 1);
    super::summons::fence_summon_turn(&arena, &mut hero, 0x63).await;
    let notice = b"is marked as the aggressor";
    assert!(!hero.seen.windows(notice.len()).any(|bytes| bytes == notice));
}

#[tokio::test]
async fn a_blow_that_kills_the_shield_bearer_can_still_reflect() {
    let (mut arena, hero, seen) = excellent_match().await;
    let player = hero.player;
    assert_eq!(arena.hit(player, 86), DamageOutcome::Hurt { life: 24 });
    arena.sim.land_monster_blows(vec![Fact::MonsterStrike {
        monster: seen.monster,
        player,
    }]);
    assert!(hero.handle.inbox.is_dead());
    assert_eq!(arena.sim.world.monster_sightings(player), [seen]);

    arena.sim.turn(Duration::from_millis(11));

    assert!(arena.sim.world.monster_sightings(player).is_empty());
    assert_eq!(arena.sim.experience_stats.borrow().without_experience, 1);
}

async fn excellent_match() -> (Arena, Hero, MonsterSighting) {
    let mut attributes = excellent_shield();
    attributes.dodge = 0;
    let mut kind = bull_fighter();
    kind.min_damage = attributes.defense + 25;
    kind.life = NonZeroU32::MIN;
    let mut arena = with_monsters(1, kind).await;
    let hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    let sim = &mut arena.sim;
    let seen = sim.world.monster_sightings(player)[0];
    let combat = sim.clients.get_mut(&player).unwrap().combat.as_mut().unwrap();
    combat.refit(attributes).expect("Excellent shield attributes");
    (arena, hero, seen)
}

fn excellent_shield() -> CombatAttributes {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let generation = content::load_for_world(&folder, "repack-1.02i", None, None)
        .expect("season 1")
        .generation;
    let catalog = generation.items();
    let definition = catalog.get("small_shield").expect("small shield");
    let instance = ItemInstance {
        definition: definition.key.clone(),
        level: 0,
        durability: 22,
        // F123: 0x08 removes 4%, and 0x04 reflects 5%.
        options: [(OptionKind::Excellent, 0x0c)].into(),
    };
    let mut equipment = [None; 12];
    equipment[1] = Some(EquipmentItem {
        definition,
        instance: &instance,
    });
    let class = generation
        .classes
        .iter()
        .find(|class| class.key.0 == "dark_knight")
        .expect("knight");
    let stats = Requirements {
        level: 1,
        strength: 100,
        agility: 20,
        vitality: 25,
        energy: 10,
        command: 0,
    };
    CombatAttributes::of(
        &class.class_combat().expect("class combat"),
        stats,
        &equipment,
        catalog.durability_rules(),
    )
    .expect("worn shield")
}

#[tokio::test]
async fn a_lethal_blow_in_the_same_turn_never_announces_the_removed_walk() {
    use crate::world_thread::ToWorld;
    use game::{Direction, Path};

    let mut arena = with_bull_fighter().await;
    arena.sim.world.set_monster_rules(MonsterRules {
        decision: Duration::from_millis(150),
        rest: Duration::from_millis(100),
        ..rules()
    });
    arena.sim.world.set_walk_arrival_margin(Duration::from_millis(50));
    let walker = arena.hero("Walker", 1).await;
    let player = walker.player;
    let mut observer = arena
        .hero_at("Observer", 2, super::MIDWAY, Cell { x: 157, y: 74 })
        .await;
    assert!(matches!(arena.hit(player, 109), DamageOutcome::Hurt { .. }));
    let combat = arena.sim.clients.get_mut(&player).unwrap().combat.as_mut().unwrap();
    combat
        .refit(CombatAttributes {
            dodge: 0,
            ..*combat.attributes()
        })
        .unwrap();

    arena.sim.handle_movement_message(ToWorld::Walk {
        player,
        path: Path {
            from: AT,
            steps: vec![Direction::East],
            facing: Direction::South,
        },
    });
    arena.sim.turn(Duration::from_millis(150));
    arena.sim.handle_movement_message(ToWorld::WalkFrom {
        player,
        player_index: 1,
        received: Duration::from_millis(440),
        path: Path {
            from: Cell { x: 142, y: 74 },
            steps: vec![Direction::North],
            facing: Direction::West,
        },
    });
    arena.sim.turn(Duration::from_millis(467));

    assert!(arena.sim.is_dead(player));
    assert!(!arena.sim.pending.contains_key(&player));

    let fence = 0x64;
    super::summons::fence_summon_turn(&arena, &mut observer, fence).await;
    check_walk_interrupted_by_death(&mut observer, fence).await;
}

async fn check_walk_interrupted_by_death(observer: &mut Hero, fence: u8) {
    let appearance = [0xc2, 0, 49, 0x12, 1, 0, 1, 142, 74];
    let mut cursor = 0;
    observer.expects_after(&mut cursor, &appearance).await;
    let [x, y, facing, _] = observer.field_after(&appearance, 34).await;
    assert_eq!([x, y, facing >> 4], [142, 74, 5]);

    cursor += 49 - appearance.len();
    observer.expects_after(&mut cursor, &[0xc1, 5, 0x17, 0, 1]).await;
    observer.expects_after(&mut cursor, &[0xc1, 4, 0xfb, fence]).await;
    let withdrawn_walk = [0xc1, 8, 0xd3, 0, 1, 142, 73];
    assert!(
        !observer.seen[..cursor]
            .windows(withdrawn_walk.len())
            .any(|bytes| bytes == withdrawn_walk)
    );
}
