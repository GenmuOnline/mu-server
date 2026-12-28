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
use super::{Server, Simulation, WAIT, example, login, receive, send, start_with_admission};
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
async fn the_item_lands_on_the_map_of_the_death_after_the_player_has_left_it(pool: PgPool) -> TestResult {
    let world = TestWorld::start(&pool).await?;
    world.travel_to_noria().await?;

    assert!(world.server.presence.drop_death_item_for_test(LORENCIA, DEATH).await);

    assert_eq!(floor(&pool).await?, (Some(0), Some(147), Some(145)));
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
    let mut config = example()?;
    config.limits.ground_items_per_map = 1;
    let mut world = TestWorld::start_with(&pool, config).await?;
    let floor_space = world
        .simulation
        .handle
        .reserve_death_drop(LORENCIA, 9, DEATH)
        .await
        .ok_or("the only place on the floor")?;
    let inventory = world.server.presence.active_inventory_for_test().await;
    let item = inventory.state.lock().unwrap().slots[&12].id;
    let death = world
        .server
        .presence
        .report_death_for_test(DeathFacts {
            serial: 1,
            cause: DeathCause::Monster,
            map: LORENCIA,
            cell: DEATH,
            level: 1,
            item: Some(item),
        })
        .await;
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
    config.presence.reconnect_seconds = std::num::NonZeroU64::MIN;
    let world = TestWorld::start_with(&pool, config).await?;
    slow_commit(&pool).await?;

    let drop = world.server.presence.doubtful_death_drop_for_test(LORENCIA, DEATH);
    let outcome = timeout(SLOW, drop).await?;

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
    sqlx::query("UPDATE characters SET position_x = 147, position_y = 145 WHERE name = 'Knight'")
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
