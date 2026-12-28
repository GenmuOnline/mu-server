use std::time::Duration;

use sqlx::PgPool;
use storage::Database;

use crate::login::start;
use crate::support::{WAIT, database_of};
use crate::world::{Player, seed};

// Keep unrelated packet tests deterministic, with one fixed spawn away from their characters.
pub(super) async fn quiet_population(database: &Database) {
    let catalog = database.population("season-1", None).await.unwrap().unwrap();
    if catalog.revision == 2 {
        let rows = r#"[{"id":"noria","monster":"stone_golem","map":3,"distance":5,"start":[207,133],"end":[207,133],"facing":254,"count":1}]"#;
        assert_eq!(
            database
                .publish_population("season-1", 2, &catalog.monsters, rows)
                .await
                .unwrap(),
            Some(3)
        );
    }
}

/// Distance zero keeps them on their cell, so no wandering interleaves with the expected packets.
pub(super) async fn at_boundary(pool: &PgPool, count: u16) {
    let database = database_of(pool).await;
    let catalog = database.population("season-1", None).await.unwrap().unwrap();
    let rows = format!(
        r#"[{{"id":"boundary","monster":"budge_dragon","map":0,"distance":0,"start":[178,116],"end":[178,116],"facing":254,"count":{count}}}]"#
    );
    assert_eq!(
        database
            .publish_population("season-1", catalog.revision, &catalog.monsters, &rows)
            .await
            .unwrap(),
        Some(catalog.revision + 1)
    );
}

#[sqlx::test]
async fn the_published_monster_appears_once_on_entry_and_return_then_leaves_at_the_boundary(pool: PgPool) {
    let cell = [193, 116];
    seed(&pool, "Player", "Knight", cell).await;
    at_boundary(&pool, 1).await;
    let world = start(&pool, "monster-boundary", "", |config| config).await;
    let appearance = [
        0xc2, 0, 21, 0x13, 1, 0, 8, 0, 2, 0, 0, 0, 0, 178, 116, 178, 116, 0xe0, 0, 0, 0,
    ];
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", cell).await;
    assert_eq!(player.client.receive().await.as_bytes(), appearance);
    // Long enough for several decision pulses.
    player.client.expect_silence(Duration::from_millis(1600)).await;
    drop(player);
    let mut returned = Player::login(&world, "Player", false).await;
    returned.enter("Knight", cell).await;
    assert_eq!(returned.client.receive().await.as_bytes(), appearance);
    returned.step_east(cell, false).await;
    returned.sees_move(returned.key, [194, 116], 0x70).await;
    returned.sees_leave([0, 8], WAIT).await;
    returned.client.expect_silence(Duration::from_millis(120)).await;
}

struct LowerBounds {
    wide_attempts: usize,
}

impl game::Dice for LowerBounds {
    fn roll(&mut self, sides: std::num::NonZeroU32) -> u32 {
        // Only the Hound and Elite Bull Fighter share the 87-cell width.
        if sides.get() == 87 {
            self.wide_attempts += 1;
            return u32::from(self.wide_attempts > 100);
        }
        0
    }
}

fn inspect_area(world: &mut game::World, map: game::MapNumber, cell: game::Cell) -> Vec<game::MonsterSighting> {
    let arrival = game::Arrival {
        name: "Watcher".into(),
        class: game::ClassKey("dark_knight".into()),
        map,
        cell,
        facing: game::Direction::South,
    };
    let player = world.enter(arrival, &mut Vec::new()).unwrap();
    let seen = world.monster_sightings(player);
    world.leave(player, &mut Vec::new());
    seen
}

async fn repack(pool: &PgPool) -> content::Generation {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let mut generation = content::load_for_database(&path, "repack-1.02i", None, None)
        .map(|server| server.generation)
        .unwrap();
    let catalog = database_of(pool)
        .await
        .population("season-1", None)
        .await
        .unwrap()
        .unwrap();
    generation.apply_population(&catalog.monsters, &catalog.rows).unwrap();
    generation
}

#[sqlx::test]
async fn the_first_nine_published_areas_each_allow_fifteen_monsters_on_the_same_cell(pool: PgPool) {
    let generation = repack(&pool).await;
    let monster_limits = generation.game_rules().monster_limits;
    let hits = generation.game_rules().combat;
    let engagement = generation.game_rules().monster_engagement;
    let mut world = game::World::new(generation.maps, hits, engagement);
    assert!(world.set_npcs(generation.npcs));
    let areas = &generation.spawns[..9];
    let mut dice = LowerBounds { wide_attempts: 0 };
    assert!(
        world
            .set_monsters(&generation.monsters, areas, &mut dice, monster_limits)
            .unwrap()
            .is_empty()
    );
    let mut indices = std::collections::BTreeSet::new();
    for (area, (x, y)) in areas.iter().zip([
        (178, 127),
        (133, 173),
        (131, 176),
        (92, 94),
        (88, 127),
        (180, 127),
        (156, 115),
        (155, 116),
        (207, 133),
    ]) {
        let cell = game::Cell { x, y };
        let visible = inspect_area(&mut world, area.map, cell);
        let mut ordinals = Vec::new();
        for sighting in visible {
            let (zone, ordinal) = world.monster_zone(sighting.monster).unwrap();
            if zone == area.id.as_deref() {
                assert_eq!(sighting.cell, cell);
                assert!(indices.insert(sighting.index));
                ordinals.push(ordinal);
            }
        }
        assert!(ordinals.into_iter().eq(1..=15));
    }
    assert!(indices.into_iter().eq(8..=142));
}

#[sqlx::test]
async fn the_first_hound_fails_on_the_wall_and_leaves_its_number_unused(pool: PgPool) {
    let generation = repack(&pool).await;
    let monster_limits = generation.game_rules().monster_limits;
    let hits = generation.game_rules().combat;
    let engagement = generation.game_rules().monster_engagement;
    let mut world = game::World::new(generation.maps, hits, engagement);
    assert!(world.set_npcs(generation.npcs));
    let mut dice = LowerBounds { wide_attempts: 0 };
    let omitted = world
        .set_monsters(
            &generation.monsters,
            &generation.spawns[..17],
            &mut dice,
            monster_limits,
        )
        .unwrap();
    assert_eq!(omitted, [game::OmittedBirth { row: 16, ordinal: 1 }]);
    assert_eq!(dice.wide_attempts, 100 + 44 + 45);
    let map = game::MapNumber(0);
    assert!(matches!(
        world.validate_arrival(map, game::Cell { x: 8, y: 11 }),
        Err(game::EnterError::BlockedCell { .. })
    ));
    let seen = inspect_area(&mut world, map, game::Cell { x: 9, y: 11 });
    assert!(seen.iter().map(|s| s.index).eq(464..=538));
    assert_eq!(world.monster_zone(seen[0].monster), Some((Some("spot_016"), 2)));
    assert_eq!(world.monster_zone(seen[44].monster), Some((Some("spot_017"), 1)));
}
