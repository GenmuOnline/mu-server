//! The item a death owes the floor, over TCP and PostgreSQL.

use std::net::SocketAddr;
use std::time::Duration;

use game::{Cell, MapNumber};
use protocol::Packet;
use sqlx::PgPool;
use tokio::sync::watch;
use tokio::time::timeout;

use super::super::Config;
use super::reentry::select_knight;
use super::wire::Wire;
use super::{
    GameServices, Server, Services, Simulation, WAIT, announced_world, example, login, receive, send,
    start_with_admission,
};
use crate::death::{DeathCause, DeathFacts};
use crate::registry::Presence;
use crate::world_thread::ConnectionIdentity;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const DEATH: Cell = Cell { x: 147, y: 145 };
const LORENCIA: MapNumber = MapNumber(0);
const SLOW: Duration = Duration::from_secs(40);
/// Map, column and row of an item on the floor; all absent while the character holds it.
type Floor = (Option<i16>, Option<i16>, Option<i16>);

#[sqlx::test]
async fn a_real_manual_drop_defers_the_choice_and_transfers_with_the_paid_death(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.database.acquire_seconds = 15.try_into()?;
    config.registry.renew_seconds = 1.try_into()?;
    let mut world = TestWorld::start_with(&pool, config).await?;
    slow_commit(&pool).await?;
    send(&mut world.traveler, Packet::encrypted_short(0x23, &[147, 145, 12])?).await;
    wait_for_floor_commit_to_sleep(&pool)
        .await
        .map_err(|error| format!("waiting for the manual write: {error}"))?;

    let presence = &world.server.presence;
    let (player, _, _) = presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("active Knight")?;
    presence.kill_for_test(player).await?;
    assert!(presence.death_item_choice_is_pending_for_test(1).await);

    let reply = timeout(WAIT, async {
        loop {
            let packet = receive(&mut world.traveler).await;
            if packet.code() == 0x23 {
                break packet;
            }
        }
    })
    .await
    .map_err(|error| format!("waiting for the floor reply: {error}"))?;
    assert_eq!(reply.as_bytes(), [0xc1, 5, 0x23, 1, 12]);
    timeout(WAIT, async {
        while presence.death_item_choice_is_pending_for_test(1).await {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .map_err(|error| format!("waiting for deferred selection: {error}"))?;
    let zen: i64 = sqlx::query_scalar("SELECT zen FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await?;
    assert_eq!(zen, 990);
    assert_eq!(moves(&pool).await?, 1);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_manual_drop_compares_items_while_a_paid_death_balance_is_being_installed(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool).await?;
    let death = world
        .server
        .presence
        .report_death_for_test(DeathFacts {
            serial: 1,
            cause: DeathCause::Monster,
            rank_at_death: None,
            map: LORENCIA,
            cell: DEATH,
            save: None,
            level: 1,
            item: None,
        })
        .await;
    timeout(WAIT, death.handle.inbox.settled()).await?;
    death.handle.inbox.revived();
    // Reproduce the interval between the committed charge and the installation of its balance.
    world.server.presence.set_live_zen_for_test(1_000).await;

    send(&mut world.traveler, Packet::encrypted_short(0x23, &[147, 145, 12])?).await;
    let reply = timeout(WAIT, async {
        loop {
            let packet = receive(&mut world.traveler).await;
            if packet.code() == 0x23 {
                break packet;
            }
        }
    })
    .await?;

    assert_eq!(reply.as_bytes(), [0xc1, 5, 0x23, 1, 12]);
    assert_eq!(moves(&pool).await?, 1);
    let zen: i64 = sqlx::query_scalar("SELECT zen FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await?;
    assert_eq!(zen, 990);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_committed_drop_with_an_unloadable_inventory_keeps_the_final_checkpoint(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.presence.save_interval_seconds = 3600.try_into()?;
    config.database.acquire_seconds = 15.try_into()?;
    let world = TestWorld::start_with(&pool, config.clone()).await?;
    world.cut().await;
    sqlx::query("UPDATE characters SET level = 10, experience = 18000 WHERE name = 'Knight'")
        .execute(&pool)
        .await?;
    let mut world = TestWorld::restart(&pool, &mut config).await?;
    select_knight(&mut world.traveler).await?;
    slow_commit(&pool).await?;
    let presence = &world.server.presence;
    let (player, _, _) = presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("active Knight")?;
    presence.kill_for_test(player).await?;
    timeout(WAIT, async {
        while presence.death_balance_for_test().await != Some(990) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await?;

    let change_catalogue = async {
        wait_for_floor_commit_to_sleep(&pool).await?;
        let inventory = presence.active_inventory_for_test().await;
        let mut state = inventory.state.lock().unwrap();
        let rules = state.catalog.durability_rules().clone();
        state.catalog = std::sync::Arc::new(game::items::ItemCatalog::new(rules));
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    let (_, changed) = tokio::join!(presence.drop_death_item_for_test(LORENCIA, DEATH), change_catalogue);
    changed?;
    timeout(WAIT, async {
        while moves(&pool).await? == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    world.stop().await;

    let (zen, experience, x, y): (i64, i64, i16, i16) =
        sqlx::query_as("SELECT zen, experience, position_x, position_y FROM characters WHERE name = 'Knight'")
            .fetch_one(&pool)
            .await?;
    assert_eq!((zen, experience), (990, 17_912));
    assert_ne!((x, y), (147, 145));
    Ok(())
}

#[sqlx::test]
async fn a_cut_before_the_death_charge_commits_keeps_the_owed_item(pool: PgPool) -> TestResult {
    let (world, config, _place) = TestWorld::with_full_floor(&pool).await?;
    refuse_the_death_commit(&pool).await?;
    let (_, item) = world.report_item_death().await?;
    wait_for_refused_death_commit(&pool).await?;
    assert_eq!(floor(&pool).await?, (None, None, None));
    world.cut().await;

    sqlx::query("DROP TRIGGER refuse_death_commit ON applied_operations")
        .execute(&pool)
        .await?;
    assert_eq!(recovered_death(&pool, config, item).await?, (1_000, true, 0, 0));
    Ok(())
}

#[sqlx::test]
async fn a_cut_after_the_death_charge_keeps_an_item_that_did_not_reach_the_floor(pool: PgPool) -> TestResult {
    let (world, config, _place) = TestWorld::with_full_floor(&pool).await?;
    let (death, item) = world.report_item_death().await?;
    timeout(WAIT, death.handle.inbox.settled()).await?;
    assert!(death.item_waiting_for_floor_for_test(item).await);
    assert_eq!(floor(&pool).await?, (None, None, None));
    let confirmed_experience = 17_912_i64;
    sqlx::query("UPDATE characters SET experience = $1 WHERE name = 'Knight'")
        .bind(confirmed_experience)
        .execute(&pool)
        .await?;
    world.cut().await;

    assert_eq!(recovered_death(&pool, config, item).await?, (990, true, 1, 0));
    let experience: i64 = sqlx::query_scalar("SELECT experience FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await?;
    assert_eq!(experience, confirmed_experience);
    Ok(())
}

#[sqlx::test]
async fn a_cut_after_the_item_reaches_the_floor_keeps_the_charge_and_the_transfer(pool: PgPool) -> TestResult {
    let config = example()?;
    let world = TestWorld::start_with(&pool, config.clone()).await?;
    let (death, item) = world.report_item_death().await?;
    timeout(WAIT, death.handle.inbox.settled()).await?;
    timeout(WAIT, async {
        while moves(&pool).await? == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    world.cut().await;

    assert_eq!(recovered_death(&pool, config, item).await?, (990, false, 1, 1));
    assert_eq!(moves(&pool).await?, 1);
    Ok(())
}

async fn refuse_the_death_commit(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(
        "CREATE SEQUENCE refused_death_commits;
         CREATE FUNCTION refuse_death_commit() RETURNS trigger LANGUAGE plpgsql AS $$
           BEGIN
             PERFORM nextval('refused_death_commits');
             RAISE EXCEPTION 'the death has not committed';
           END
         $$;
         CREATE TRIGGER refuse_death_commit BEFORE INSERT ON applied_operations
           FOR EACH ROW WHEN (NEW.kind = 'inventory') EXECUTE FUNCTION refuse_death_commit();",
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn wait_for_refused_death_commit(pool: &PgPool) -> TestResult {
    timeout(WAIT, async {
        loop {
            if sqlx::query_scalar::<_, bool>("SELECT is_called FROM refused_death_commits")
                .fetch_one(pool)
                .await?
            {
                break Ok::<_, sqlx::Error>(());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await??;
    Ok(())
}

async fn recovered_death(
    pool: &PgPool,
    mut config: Config,
    item: storage::ItemId,
) -> TestResult<(i64, bool, i64, i64)> {
    let mut world = TestWorld::restart(pool, &mut config).await?;
    select_knight(&mut world.traveler).await?;
    let inventory = world.server.presence.active_inventory_for_test().await;
    let held = inventory
        .state
        .lock()
        .map_err(|_| "the recovered inventory was poisoned")?
        .slots
        .values()
        .any(|held| held.id == item);
    let id = sqlx::types::Uuid::from_u128(item.as_u128());
    let (zen, charges, losses) = sqlx::query_as(
        "SELECT zen, (SELECT count(*) FROM applied_operations
                       WHERE kind = 'inventory' AND outcome = 'applied' AND characters.id = ANY(character_ids)),
                     (SELECT count(*) FROM item_history_entries WHERE item_id = $1 AND kind = 'destroyed')
         FROM characters WHERE name = 'Knight'",
    )
    .bind(id)
    .fetch_one(pool)
    .await?;
    world.stop().await;
    Ok((zen, held, charges, losses))
}

#[sqlx::test]
async fn the_item_lands_on_the_map_of_the_death_after_the_player_has_left_it(pool: PgPool) -> TestResult {
    let world = TestWorld::start(&pool).await?;
    world.travel_to_noria().await?;

    assert!(world.server.presence.drop_death_item_for_test(LORENCIA, DEATH).await);

    assert_eq!(floor(&pool).await?, (Some(0), Some(147), Some(145)));
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn the_death_drop_refuses_a_replacement_in_the_same_slot_while_it_gets_an_operation_id(
    pool: PgPool,
) -> TestResult {
    let world = TestWorld::start(&pool).await?;
    assert!(
        world
            .server
            .presence
            .death_drop_rejects_a_replaced_slot_for_test(LORENCIA, DEATH)
            .await
    );
    assert_eq!(floor(&pool).await?, (None, None, None));
    assert_eq!(moves(&pool).await?, 0);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_death_being_settled_leaves_its_item_after_admissions_close(pool: PgPool) -> TestResult {
    let world = TestWorld::start(&pool).await?;
    world
        .registry
        .send_modify(|registry| registry.is_accepting_players = false);

    assert!(world.server.presence.drop_death_item_for_test(LORENCIA, DEATH).await);

    assert_eq!(floor(&pool).await?, (Some(0), Some(147), Some(145)));
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_confirmed_storage_rejection_ends_a_death_drop(pool: PgPool) -> TestResult {
    let world = TestWorld::start(&pool).await?;
    sqlx::query("UPDATE accounts SET has_items_locked = true")
        .execute(&pool)
        .await?;

    assert!(
        world
            .server
            .presence
            .death_drop_reports_locked_items_for_test(LORENCIA, DEATH)
            .await
    );
    assert_eq!(floor(&pool).await?, (None, None, None));
    assert_eq!(moves(&pool).await?, 0);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_drop_whose_write_fails_keeps_the_item_until_a_retry_succeeds(pool: PgPool) -> TestResult {
    let world = TestWorld::start(&pool).await?;
    sqlx::raw_sql(
        "CREATE FUNCTION refuse_floor() RETURNS trigger LANGUAGE plpgsql AS
           $$ BEGIN RAISE EXCEPTION 'the floor is out of order'; END $$;
         CREATE TRIGGER refuse_floor BEFORE UPDATE ON items
           FOR EACH ROW WHEN (NEW.location = 'ground') EXECUTE FUNCTION refuse_floor();",
    )
    .execute(&pool)
    .await?;

    assert!(!world.server.presence.drop_death_item_for_test(LORENCIA, DEATH).await);
    assert_eq!(floor(&pool).await?, (None, None, None));

    sqlx::query("DROP TRIGGER refuse_floor ON items").execute(&pool).await?;
    assert!(world.server.presence.drop_death_item_for_test(LORENCIA, DEATH).await);
    assert_eq!(floor(&pool).await?, (Some(0), Some(147), Some(145)));
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn an_item_owed_to_a_full_floor_cannot_be_dropped_by_hand_before_its_retry(pool: PgPool) -> TestResult {
    let (mut world, _config, floor_space) = TestWorld::with_full_floor(&pool).await?;
    let (death, item) = world.report_item_death().await?;
    timeout(WAIT, death.handle.inbox.settled()).await?;
    assert!(death.item_waiting_for_floor_for_test(item).await);
    death.handle.inbox.revived();
    assert_eq!(floor(&pool).await?, (None, None, None));

    assert!(
        world
            .simulation
            .handle
            .finish_ground_drop(floor_space, None)
            .await
            .is_some()
    );
    send(&mut world.traveler, Packet::encrypted_short(0x23, &[148, 145, 12])?).await;
    let reply = timeout(WAIT, async {
        loop {
            let packet = receive(&mut world.traveler).await;
            if packet.code() == 0x23 {
                break packet;
            }
        }
    })
    .await?;
    assert_eq!(reply.as_bytes(), [0xc1, 5, 0x23, 0, 12]);
    assert_eq!(floor(&pool).await?, (None, None, None));

    timeout(WAIT * 2, async {
        while floor(&pool).await? != (Some(0), Some(147), Some(145)) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    assert_eq!(moves(&pool).await?, 1);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn arrows_reserved_for_a_death_are_kept_in_the_hand(pool: PgPool) -> TestResult {
    let (world, mut config, _) = TestWorld::with_full_floor(&pool).await?;
    world.cut().await;
    equip_archer(&pool).await?;
    let mut world = TestWorld::restart(&pool, &mut config).await?;
    select_knight(&mut world.traveler).await?;
    let place = world.simulation.handle.reserve_death_drop(LORENCIA, 9, DEATH).await;
    assert!(place.is_some());
    let (death, item) = world.report_death_of_item(0).await?;
    timeout(WAIT, death.handle.inbox.settled()).await?;
    assert!(death.item_waiting_for_floor_for_test(item).await);
    death.handle.inbox.revived();

    assert_eq!(
        world.server.presence.reserve_aimed_shot_from_death_test().await,
        Some(false)
    );
    world.stop().await;
    Ok(())
}

async fn equip_archer(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(
        "UPDATE characters SET class = 'fairy_elf', strength = 30, agility = 80 WHERE name = 'Knight';
         DELETE FROM items WHERE location = 'equipment'
           AND character_id = (SELECT id FROM characters WHERE name = 'Knight');
         INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', 0, 'arrow_plus_4', 0, 2 FROM characters WHERE name = 'Knight';
         INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', 1, 'short_bow', 0, 20 FROM characters WHERE name = 'Knight';",
    )
    .execute(pool)
    .await?;
    Ok(())
}

#[sqlx::test]
async fn an_item_is_released_when_the_floor_stays_full_past_the_retry_window(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.limits.ground_items_per_map = 1;
    config.registry.renew_seconds = std::num::NonZeroU64::MIN;
    config.presence.reconnect_seconds = std::num::NonZeroU64::MIN;
    let world = TestWorld::start_with(&pool, config).await?;
    let place = world.simulation.handle.reserve_death_drop(LORENCIA, 9, DEATH).await;
    assert!(place.is_some());
    let (death, item) = world.report_item_death().await?;
    timeout(WAIT, death.handle.inbox.settled()).await?;
    timeout(WAIT, async {
        while death.handle.inbox.owes_item(item) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await?;

    let still_held: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM items WHERE id = $1 AND location = 'inventory')")
            .bind(sqlx::types::Uuid::from_u128(item.as_u128()))
            .fetch_one(&pool)
            .await?;
    assert!(still_held, "the failed drop must leave the item in the inventory");
    assert_eq!(floor(&pool).await?, (None, None, None));
    assert_eq!(moves(&pool).await?, 0);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_committed_death_drop_is_visible_while_its_receipt_is_blocked(pool: PgPool) -> TestResult {
    let mut config = impatient()?;
    config.database.acquire_seconds = 15.try_into()?;
    let mut world = TestWorld::start_with(&pool, config).await?;
    slow_commit(&pool).await?;
    let (death, _) = world.report_item_death().await?;
    timeout(WAIT, death.handle.inbox.settled()).await?;
    wait_for_floor_commit_to_sleep(&pool).await?;

    let mut blocked = pool.begin().await?;
    sqlx::query("SELECT id FROM characters WHERE name = 'Knight' FOR NO KEY UPDATE")
        .execute(&mut *blocked)
        .await?;
    assert_eq!(moves(&pool).await?, 1);
    let shown = timeout(Duration::from_secs(4), async {
        loop {
            let packet = receive(&mut world.traveler).await;
            if packet.code() == 0x20 {
                break packet;
            }
        }
    })
    .await;
    blocked.rollback().await?;
    assert!(
        shown.is_ok(),
        "the committed item must be visible without a second receipt read"
    );
    assert_eq!(moves(&pool).await?, 1);
    world.stop().await;
    Ok(())
}

async fn wait_for_floor_commit_to_sleep(pool: &PgPool) -> TestResult {
    timeout(WAIT, async {
        loop {
            let sleeping: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_stat_activity
                 WHERE datname = current_database() AND wait_event = 'PgSleep')",
            )
            .fetch_one(pool)
            .await?;
            if sleeping {
                return Ok::<_, sqlx::Error>(());
            }
            tokio::task::yield_now().await;
        }
    })
    .await??;
    Ok(())
}

#[sqlx::test]
async fn a_drop_whose_receipt_is_late_does_not_hold_the_exit_and_is_confirmed_once(pool: PgPool) -> TestResult {
    let world = TestWorld::start_with(&pool, impatient()?).await?;
    slow_commit(&pool).await?;

    let drop = world.server.presence.doubtful_death_drop_for_test(LORENCIA, DEATH);
    assert_eq!(timeout(SLOW, drop).await?, Some(true));

    assert_eq!(floor(&pool).await?, (Some(0), Some(147), Some(145)));
    assert_eq!(moves(&pool).await?, 1);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_death_drop_stops_awaiting_its_receipt_when_the_retry_window_ends(pool: PgPool) -> TestResult {
    let mut config = impatient()?;
    config.database.acquire_seconds = 6.try_into()?;
    config.presence.reconnect_seconds = std::num::NonZeroU64::MIN;
    let world = TestWorld::start_with(&pool, config).await?;
    slow_commit(&pool).await?;

    let drop = world.server.presence.doubtful_death_drop_for_test(LORENCIA, DEATH);
    let outcome = timeout(Duration::from_secs(4), drop).await?;

    world.stop().await;
    assert_eq!(
        outcome,
        Some(false),
        "the receipt stayed in doubt past the retry window"
    );
    Ok(())
}

#[sqlx::test]
async fn a_late_floor_answer_frees_the_inventory_before_it_can_be_delivered(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start_with(&pool, impatient()?).await?;
    slow_commit(&pool).await?;
    send(&mut world.traveler, Packet::encrypted_short(0x23, &[147, 145, 12])?).await;

    timeout(SLOW, world.server.presence.ground_mark_clears_during_an_exit_for_test()).await?;

    assert_eq!(moves(&pool).await?, 1);
    world.stop().await;
    Ok(())
}

/// The example world with a database deadline shorter than the slow commit.
fn impatient() -> TestResult<Config> {
    let mut config = example()?;
    config.database.acquire_seconds = 2.try_into()?;
    config.registry.renew_seconds = 1.try_into()?;
    Ok(config)
}

// The transfer is written, but its commit answers long after the deadline.
async fn slow_commit(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(
        "CREATE FUNCTION slow_floor() RETURNS trigger LANGUAGE plpgsql AS
           $$ BEGIN PERFORM pg_sleep(8); RETURN NULL; END $$;
         CREATE CONSTRAINT TRIGGER slow_floor AFTER UPDATE ON items DEFERRABLE INITIALLY DEFERRED
           FOR EACH ROW WHEN (NEW.location = 'ground') EXECUTE FUNCTION slow_floor();",
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn moves(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM item_history_entries WHERE to_ground_map IS NOT NULL")
        .fetch_one(pool)
        .await
}

/// A running world whose knight carries a kris in its backpack in Lorencia.
struct TestWorld {
    server: Server,
    simulation: Simulation,
    registry: watch::Sender<Presence>,
    traveler: Wire,
}

impl TestWorld {
    async fn start(pool: &PgPool) -> TestResult<Self> {
        Self::start_with(pool, example()?).await
    }

    async fn start_with(pool: &PgPool, config: Config) -> TestResult<Self> {
        let registry = watch::channel(Presence {
            player_count: 0,
            is_accepting_players: true,
        })
        .0;
        let (server, simulation, address, _) =
            start_with_admission(pool.clone(), 65_536, config, registry.clone()).await?;
        let traveler = enter_with_kris(pool, address).await?;
        Ok(Self {
            server,
            simulation,
            registry,
            traveler,
        })
    }

    async fn with_full_floor(pool: &PgPool) -> TestResult<(Self, Config, game::GroundDropReservation)> {
        let mut config = example()?;
        config.limits.ground_items_per_map = 1;
        let world = Self::start_with(pool, config.clone()).await?;
        let place = world
            .simulation
            .handle
            .reserve_death_drop(LORENCIA, 9, DEATH)
            .await
            .ok_or("the only place on the floor")?;
        Ok((world, config, place))
    }

    async fn report_item_death(
        &self,
    ) -> TestResult<(std::sync::Arc<crate::presence::death::DeathSession>, storage::ItemId)> {
        self.report_death_of_item(12).await
    }

    async fn report_death_of_item(
        &self,
        slot: u8,
    ) -> TestResult<(std::sync::Arc<crate::presence::death::DeathSession>, storage::ItemId)> {
        let inventory = self.server.presence.active_inventory_for_test().await;
        let item = inventory
            .state
            .lock()
            .map_err(|_| "the inventory was poisoned")?
            .slots
            .get(&slot)
            .ok_or("the item chosen for the death")?
            .id;
        let death = self
            .server
            .presence
            .report_death_for_test(DeathFacts {
                serial: 1,
                cause: DeathCause::Monster,
                rank_at_death: None,
                map: LORENCIA,
                cell: DEATH,
                save: None,
                level: 1,
                item: Some(item),
            })
            .await;
        Ok((death, item))
    }

    async fn restart(pool: &PgPool, config: &mut Config) -> TestResult<Self> {
        sqlx::query("UPDATE worlds SET last_seen_at = clock_timestamp() - interval '1 minute'")
            .execute(pool)
            .await?;
        config.client.listen = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?;
        let (database, run) = announced_world(pool, config).await?;
        let world_id = storage::WorldId::new(config.world.id);
        database.clear_sessions_of(world_id, run).await?;
        assert_eq!(
            database.clear_ground_of(world_id, run).await?,
            storage::Renewal::Renewed
        );

        let mut generation = config.load_database_generation()?;
        let rules = GameServices::prepare_rules(config, &generation)?;
        let simulation = Simulation::start(config, &mut generation, rules.experience_rule())?;
        let world = simulation.handle.clone();
        let game = GameServices::new(config, &generation, database.clone(), world.clone(), rules)?;
        let registry = watch::channel(Presence {
            player_count: 0,
            is_accepting_players: true,
        })
        .0;
        let services = Services::new(
            config,
            registry.clone(),
            database,
            (world, run),
            std::sync::Arc::new(game),
        );
        let server = Server::start(config, services, runtime::Stats::default())?;
        let traveler = login(config.client.listen, "Player", 1).await;
        Ok(Self {
            server,
            simulation,
            registry,
            traveler,
        })
    }

    async fn cut(self) {
        self.server.presence.cut_jobs_for_test();
        drop(self.server);
        drop(self.traveler);
        assert!(self.simulation.stop().await);
    }

    async fn travel_to_noria(&self) -> TestResult {
        let (player, index, _) = self
            .server
            .presence
            .trade_connection_for_test("Knight")
            .await
            .ok_or("expected the knight in the world")?;
        let identity = ConnectionIdentity { player, index };
        let world = &self.simulation.handle;
        let target = world.online_target(identity, None).await?.ok_or("expected a target")?;
        let arrival = Cell { x: 175, y: 112 };
        assert!(world.relocate(target, MapNumber(3), arrival, None).await?);
        Ok(())
    }

    async fn stop(self) {
        drop(self.traveler);
        self.server.stop(WAIT).await;
        assert!(self.simulation.stop().await);
    }
}

async fn enter_with_kris(pool: &PgPool, address: SocketAddr) -> TestResult<Wire> {
    let mut traveler = login(address, "Player", 1).await;
    send(&mut traveler, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut traveler).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET position_x = 147, position_y = 145, zen = 1000 WHERE name = 'Knight'")
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight'",
    )
    .execute(pool)
    .await?;
    select_knight(&mut traveler).await?;
    Ok(traveler)
}

async fn floor(pool: &PgPool) -> Result<Floor, sqlx::Error> {
    sqlx::query_as("SELECT ground_map, ground_x, ground_y FROM items WHERE definition = 'kris'")
        .fetch_one(pool)
        .await
}
