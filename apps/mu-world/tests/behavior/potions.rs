//! What a player sees and keeps after using a potion.

use std::time::Duration;

use protocol::Packet;
use sqlx::PgPool;

use crate::characters::Generation;
use crate::login::start;
use crate::program::Running;
use crate::support::WAIT;
use crate::world::{OPEN_CELL, Player, seed};

/// The first cell of the backpack as the client numbers it.
const FIRST_CELL: u8 = 12;
const NOTHING_USED: [u8; 7] = [0xc1, 7, 0x26, 0xfd, 0, 40, 0];
const CURED: [u8; 7] = [0xc1, 7, 0x26, 0xff, 0, 110, 0];

/// A hurt level 1 knight holding one stack in the first backpack cell.
async fn seed_stack(pool: &PgPool, definition: &str, units: i32) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET current_health = 40, current_mana = 1 WHERE name = 'Knight'")
        .execute(pool)
        .await
        .unwrap();
    give_potions(pool, definition, units).await;
}

async fn give_potions(pool: &PgPool, definition: &str, units: i32) {
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', 0, $1, 0, $2 FROM characters WHERE name = 'Knight'",
    )
    .bind(definition)
    .bind(units)
    .execute(pool)
    .await
    .unwrap();
}

async fn playing(pool: &PgPool, label: &str) -> (Running, Player) {
    let running = start(pool, label, "", |config| config).await;
    let player = enter(&running).await;
    (running, player)
}

/// Enters and returns once the entry and the inventory arrived.
async fn enter(running: &Running) -> Player {
    let mut player = Player::login(running, "Player", false).await;
    player.select("Knight").await;
    assert_eq!(&player.client.receive().await.as_bytes()[2..4], &[0xf3, 3]);
    assert_eq!(&player.client.receive().await.as_bytes()[3..5], &[0xf3, 0x10]);
    player.client.expect_empty_skill_list().await;
    player
}

async fn use_item(player: &mut Player, slot: u8, target: u8) {
    let request = Packet::encrypted_short(0x26, &[slot, target, 0]).unwrap();
    player.client.send(request).await;
}

/// The next packet that is not mana or AG returning by itself.
async fn next_item_or_life(player: &mut Player) -> Vec<u8> {
    loop {
        let packet = player.client.receive().await;
        if packet.code() != 0x27 {
            return packet.as_bytes().to_vec();
        }
    }
}

async fn stored_units(pool: &PgPool) -> Option<i32> {
    sqlx::query_scalar("SELECT durability FROM items WHERE location = 'inventory' AND slot = 0")
        .fetch_optional(pool)
        .await
        .unwrap()
}

async fn history(pool: &PgPool, kind: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM item_history_entries WHERE kind = $1")
        .bind(kind)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn a_potion_spends_one_stored_unit_and_cures_on_the_next_pulse(pool: PgPool) {
    seed_stack(&pool, "large_healing_potion", 255).await;
    let (_running, mut player) = playing(&pool, "drink-life").await;

    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(
        next_item_or_life(&mut player).await,
        [0xc1, 6, 0x2a, FIRST_CELL, 254, 1]
    );
    assert_eq!(next_item_or_life(&mut player).await, CURED);
    assert_eq!(stored_units(&pool).await, Some(254));
    assert_eq!(history(&pool, "modified").await, 1);
}

#[sqlx::test]
async fn a_mana_potion_tells_the_new_mana_at_once(pool: PgPool) {
    seed_stack(&pool, "large_mana_potion", 2).await;
    let (_running, mut player) = playing(&pool, "drink-mana").await;

    use_item(&mut player, FIRST_CELL, 0).await;

    let mana = player.client.receive().await;
    assert_eq!(mana.as_bytes(), [0xc1, 8, 0x27, 0xff, 0, 20, 0, 12]);
    assert_eq!(next_item_or_life(&mut player).await, [0xc1, 6, 0x2a, FIRST_CELL, 1, 1]);
}

async fn refusing_full(pool: &PgPool, label: &str) -> (Running, Player) {
    let generation = Generation::copy(label);
    let running = refuse_full_world(pool, label, &generation).await;
    let player = enter(&running).await;
    (running, player)
}

async fn refuse_full_world(pool: &PgPool, label: &str, generation: &Generation) -> Running {
    generation.write(
        "refuse-full.toml",
        &format!("[recovery]\nrefuse_full = true\n{}", crate::support::DELAYED_RESOURCES),
    );
    let settings = generation.path("refuse-full.toml");
    start(pool, label, "", |config| {
        generation.apply(config).replacen(
            "[world]",
            &format!("[world]\ncontent_settings = '{}'", settings.display()),
            1,
        )
    })
    .await
}

#[sqlx::test]
async fn a_world_can_refuse_a_life_potion_at_full_life_without_spending_it(pool: PgPool) {
    seed_stack(&pool, "large_healing_potion", 2).await;
    sqlx::query("UPDATE characters SET current_health = 110")
        .execute(&pool)
        .await
        .unwrap();
    let (_running, mut player) = refusing_full(&pool, "refuse-full-life").await;

    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(next_item_or_life(&mut player).await, [0xc1, 7, 0x26, 0xfd, 0, 110, 0]);
    assert_eq!(stored_units(&pool).await, Some(2));
    assert_eq!(history(&pool, "modified").await, 0);
}

#[sqlx::test]
async fn a_world_can_refuse_a_mana_potion_at_full_mana_without_spending_it(pool: PgPool) {
    seed_stack(&pool, "large_mana_potion", 2).await;
    sqlx::query("UPDATE characters SET current_mana = 20")
        .execute(&pool)
        .await
        .unwrap();
    let (_running, mut player) = refusing_full(&pool, "refuse-full-mana").await;

    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(next_item_or_life(&mut player).await, NOTHING_USED);
    assert_eq!(stored_units(&pool).await, Some(2));
    assert_eq!(history(&pool, "modified").await, 0);
}

#[sqlx::test]
async fn a_life_potion_uses_the_total_maximum_with_gear(pool: PgPool) {
    crate::combat::seed_shielded_knight(&pool).await;
    give_potions(&pool, "large_healing_potion", 2).await;
    sqlx::query("UPDATE characters SET current_health = 133")
        .execute(&pool)
        .await
        .unwrap();
    let generation = Generation::copy("drink-equipped");
    let running = refuse_full_world(&pool, "drink-equipped", &generation).await;
    let mut player = Player::login(&running, "Player", false).await;
    let (vitals, _) = crate::combat::enter(&mut player).await;
    assert_eq!(&vitals[..4], &[133, 135, 26, 26]);

    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(next_item_or_life(&mut player).await, [0xc1, 6, 0x2a, FIRST_CELL, 1, 1]);
    assert_eq!(next_item_or_life(&mut player).await, [0xc1, 7, 0x26, 0xff, 0, 135, 0]);
    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(next_item_or_life(&mut player).await, [0xc1, 7, 0x26, 0xfd, 0, 135, 0]);
    assert_eq!(stored_units(&pool).await, Some(1));
}

#[sqlx::test]
async fn the_bundled_profile_still_spends_a_potion_at_full_life(pool: PgPool) {
    seed_stack(&pool, "large_healing_potion", 2).await;
    sqlx::query("UPDATE characters SET current_health = 110")
        .execute(&pool)
        .await
        .unwrap();
    let (_running, mut player) = playing(&pool, "drink-at-full").await;

    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(next_item_or_life(&mut player).await, [0xc1, 6, 0x2a, FIRST_CELL, 1, 1]);
    assert_eq!(stored_units(&pool).await, Some(1));
    assert_eq!(history(&pool, "modified").await, 1);
}

#[sqlx::test]
async fn the_last_unit_takes_the_item_away_for_good(pool: PgPool) {
    seed_stack(&pool, "large_healing_potion", 1).await;
    let (_running, mut player) = playing(&pool, "drink-last").await;

    use_item(&mut player, FIRST_CELL, 0).await;
    assert_eq!(next_item_or_life(&mut player).await, [0xc1, 5, 0x28, FIRST_CELL, 1]);
    assert_eq!(next_item_or_life(&mut player).await, CURED);
    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(next_item_or_life(&mut player).await[..4], [0xc1, 7, 0x26, 0xfd]);
    assert_eq!(stored_units(&pool).await, None);
    assert_eq!(history(&pool, "destroyed").await, 1);
}

#[sqlx::test]
async fn an_empty_cell_or_the_item_as_its_own_target_uses_nothing(pool: PgPool) {
    seed_stack(&pool, "large_healing_potion", 3).await;
    let (_running, mut player) = playing(&pool, "drink-nothing").await;

    use_item(&mut player, FIRST_CELL + 1, 0).await;
    assert_eq!(next_item_or_life(&mut player).await, NOTHING_USED);
    use_item(&mut player, FIRST_CELL, FIRST_CELL).await;
    assert_eq!(next_item_or_life(&mut player).await, NOTHING_USED);

    assert_eq!(stored_units(&pool).await, Some(3));
}

#[sqlx::test]
async fn a_locked_account_uses_nothing(pool: PgPool) {
    seed_stack(&pool, "large_healing_potion", 3).await;
    let (_running, mut player) = playing(&pool, "drink-locked").await;
    sqlx::query("UPDATE characters SET has_items_locked = true")
        .execute(&pool)
        .await
        .unwrap();

    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(next_item_or_life(&mut player).await, NOTHING_USED);
    assert_eq!(stored_units(&pool).await, Some(3));
}

#[sqlx::test]
async fn a_failed_write_keeps_the_unit_and_the_next_use_works(pool: PgPool) {
    seed_stack(&pool, "large_healing_potion", 3).await;
    let (_running, mut player) = playing(&pool, "drink-failed-write").await;
    sqlx::raw_sql(
        "CREATE FUNCTION refuse_spend() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN RAISE EXCEPTION 'simulated failure'; END $$;
         CREATE TRIGGER refuse_spend BEFORE UPDATE ON items FOR EACH ROW EXECUTE FUNCTION refuse_spend();",
    )
    .execute(&pool)
    .await
    .unwrap();

    use_item(&mut player, FIRST_CELL, 0).await;
    assert_eq!(next_item_or_life(&mut player).await, NOTHING_USED);
    assert_eq!(stored_units(&pool).await, Some(3));

    sqlx::raw_sql("DROP TRIGGER refuse_spend ON items")
        .execute(&pool)
        .await
        .unwrap();
    use_item(&mut player, FIRST_CELL, 0).await;
    assert_eq!(next_item_or_life(&mut player).await, [0xc1, 6, 0x2a, FIRST_CELL, 2, 1]);
}

#[sqlx::test]
async fn a_cut_in_the_middle_of_a_use_spends_one_unit_and_the_return_shows_it(pool: PgPool) {
    seed_stack(&pool, "large_healing_potion", 3).await;
    let (running, mut player) = playing(&pool, "drink-and-cut").await;
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM items FOR UPDATE")
        .fetch_all(&mut *lock)
        .await
        .unwrap();

    use_item(&mut player, FIRST_CELL, 0).await;
    wait_until_blocked(&pool).await;
    drop(player);
    lock.commit().await.unwrap();
    // The cure arrives with a pulse of the world, not with the write.
    tokio::time::sleep(Duration::from_millis(2500)).await;

    let mut returned = Player::login(&running, "Player", false).await;
    returned.select("Knight").await;
    let entry = returned.client.receive().await;
    assert_eq!(&entry.as_bytes()[26..28], &[110, 0], "cured once before the return");
    let inventory = returned.client.receive().await;
    returned.client.expect_empty_skill_list().await;
    // One entry: its slot and the seven item bytes, with the units in the third.
    assert_eq!(inventory.as_bytes()[5], 1);
    assert_eq!(inventory.as_bytes()[9], 2);
    assert_eq!(stored_units(&pool).await, Some(2));
    assert_eq!(history(&pool, "modified").await, 1);
}

/// A ring that loses one unit of durability every second.
pub(super) fn wearing_ring(label: &str) -> Generation {
    let generation = Generation::copy(label);
    let shipped = include_str!("../../../../generations/season-1/content/wear.toml");
    let fast = shipped
        .replacen("periodic_limit = 564", "periodic_limit = 1", 1)
        .replacen("periodic_interval = 10", "periodic_interval = 1", 1);
    generation.write("content/wear.toml", &fast);
    generation
}

#[sqlx::test]
async fn a_potion_after_unsaved_wear_saves_the_wear_and_keeps_the_connection(pool: PgPool) {
    seed_stack(&pool, "large_healing_potion", 3).await;
    sqlx::query("UPDATE characters SET level = 100 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', 10, 'wizard_ring', 0, 30 FROM characters WHERE name = 'Knight'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let generation = wearing_ring("drink-worn");
    let running = start(&pool, "drink-worn", "", |config| generation.apply(config)).await;
    let mut player = enter(&running).await;
    while next_item_or_life(&mut player).await[2..4] != [0x2a, 10] {}

    use_item(&mut player, FIRST_CELL, 0).await;

    loop {
        let packet = next_item_or_life(&mut player).await;
        if packet[2..4] == [0x2a, FIRST_CELL] {
            assert_eq!(packet, [0xc1, 6, 0x2a, FIRST_CELL, 2, 1]);
            break;
        }
    }
    let stored: i32 = sqlx::query_scalar("SELECT durability::int4 FROM items WHERE definition = 'wizard_ring'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(stored < 30, "the wear was written before the potion was spent");
}

#[sqlx::test]
async fn a_full_potion_refusal_leaves_pending_wear_unsaved_and_asks_for_no_operation_id(pool: PgPool) {
    seed_stack(&pool, "large_healing_potion", 2).await;
    // Count ID requests from the world's fresh database connections, including any that never write an item.
    sqlx::raw_sql(
        "UPDATE characters SET level = 100, current_health = 1000;
         INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', 10, 'wizard_ring', 0, 30 FROM characters;
         CREATE SEQUENCE public.operation_ids_requested START 1;
         CREATE FUNCTION public.uuidv7() RETURNS uuid LANGUAGE plpgsql AS $$
         BEGIN
             PERFORM nextval('public.operation_ids_requested');
             RETURN pg_catalog.uuidv7();
         END $$;
         DO $$
         BEGIN
             EXECUTE format('ALTER DATABASE %I SET search_path TO public, pg_catalog', current_database());
         END $$;",
    )
    .execute(&pool)
    .await
    .unwrap();
    let generation = wearing_ring("refuse-full-with-wear");
    let running = refuse_full_world(&pool, "refuse-full-with-wear", &generation).await;
    let mut player = enter(&running).await;
    while next_item_or_life(&mut player).await[2..4] != [0x2a, 10] {}
    let before = operation_ids_requested(&pool).await;

    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(next_item_or_life(&mut player).await, [0xc1, 7, 0x26, 0xfd, 1, 52, 0]);
    let after = operation_ids_requested(&pool).await;
    let wear: i32 = sqlx::query_scalar("SELECT durability FROM items WHERE definition = 'wizard_ring'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        (wear, after - before),
        (30, 0),
        "stored wear and requested operation IDs"
    );
    assert_eq!(stored_units(&pool).await, Some(2));
}

async fn operation_ids_requested(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT CASE WHEN is_called THEN last_value ELSE 0 END FROM operation_ids_requested")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn wait_until_blocked(pool: &PgPool) {
    tokio::time::timeout(WAIT, async {
        loop {
            let blocked: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM pg_stat_activity
                 WHERE datname = current_database() AND wait_event_type = 'Lock'
                   AND query LIKE '%UPDATE items SET level%')",
            )
            .fetch_one(pool)
            .await
            .unwrap();
            if blocked {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the use did not reach the locked item");
}

#[sqlx::test]
async fn a_full_stack_of_255_keeps_every_unit_across_a_restart(pool: PgPool) {
    seed_stack(&pool, "large_healing_potion_11", 255).await;
    let (mut running, mut player) = playing(&pool, "drink-full-stack").await;
    use_item(&mut player, FIRST_CELL, 0).await;
    assert_eq!(
        next_item_or_life(&mut player).await,
        [0xc1, 6, 0x2a, FIRST_CELL, 254, 1]
    );
    drop(player);
    crate::program::type_into(&mut running, "quit\n");
    assert!(crate::program::wait_for_exit(&mut running).success());

    let running = start(&pool, "drink-full-stack-again", "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    let inventory = player.client.receive().await;
    player.client.expect_empty_skill_list().await;

    assert_eq!(inventory.as_bytes()[9], 254);
}
