//! Account penalties over TCP and PostgreSQL with the hit injected directly into the world.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::EnterWorld;
use sqlx::PgPool;
use tokio::sync::{oneshot, watch};
use tokio::time::timeout;

use super::reentry::{reservation, select_knight};
use super::scrolls::{
    hold_advisory_lock_seven, lose_the_selection_without_saying_whose, return_to_the_knight, wait_for_a_second_waiter,
};
use super::wire::Wire;
use super::{Server, Simulation, WAIT, example, login, receive, send, start_arranged, start_with_config};
use crate::config::{Config, DeathZenModuleConfig};
use crate::death_zen::DeathZen;
use crate::luau_module::Scripts;
use crate::registry::Presence;
use crate::world_thread::{DamageOutcome, DeathCause, ToWorld};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const EXTRA_VAULTS: u16 = 3;
const CARRIED: i64 = 100_000;
// A level 10 Knight loads as a hero: 2 % of the 4420 experience of the level.
const EXPERIENCE: i64 = 18_000;
const EXPERIENCE_AFTER: i64 = 17_912;
/// Main vault, an extra the account did not select and the selected one. Vault 3 was never used.
const VAULTS: [(i16, i64); 3] = [(0, 40_000), (1, 20_000), (2, 30_000)];
/// The rule below takes a tenth from the main vault and a fifth from the selected one.
const VAULTS_AFTER: [(i16, i64); 3] = [(0, 36_000), (1, 20_000), (2, 24_000)];

// It also names the never used vault, whose half is nothing and must not create it.
const TAKES_FROM_THE_VAULTS: &str = r#"
MUna.on_death_zen_loss(function(death)
    local losses = {}
    local seen = 0
    for _, vault in ipairs(death.vaults) do
        seen += 1
        if vault.position == 0 then
            losses[0] = vault.zen // 10
        elseif vault.selected then
            losses[vault.position] = vault.zen // 5
        elseif vault.position == 3 then
            losses[3] = vault.zen // 2
        end
    end
    assert(seen == 4, "the whole account is expected")
    return death.carried_zen // 20, losses
end)
"#;

// Passes the startup samples, which use the dearest level, and fails for this character.
const FAILS_AT_THE_REAL_LEVEL: &str = r#"
MUna.on_death_zen_loss(function(death)
    assert(death.level ~= 10, "fails only in play")
    local losses = {}
    for _, vault in ipairs(death.vaults) do
        losses[vault.position] = vault.zen
    end
    return death.carried_zen, losses
end)
"#;

#[sqlx::test]
async fn an_expired_drop_projection_does_not_discard_paid_experience_on_exit(pool: PgPool) -> TestResult {
    let rule = RuleFile::write("exit-with-expired-drop", TAKES_FROM_THE_VAULTS)?;
    let mut config = config_with(&rule)?;
    config.presence.save_interval_seconds = 3600.try_into()?;
    let mut world = TestWorld::start_with(&pool, config).await?;

    world.kill_knight().await?;
    assert_eq!(zen_told(&mut world.traveler).await?, 95_000);
    let saved = || {
        sqlx::query_as::<_, (i64, i64)>("SELECT experience, save_version FROM characters WHERE name = 'Knight'")
            .fetch_one(&pool)
    };
    let (experience, paid_version) = saved().await?;
    assert_eq!(experience, EXPERIENCE_AFTER);
    world.server.presence.expire_death_drop_projection_for_test().await;
    world.stop().await;

    assert_eq!(stored_carried(&pool).await?, 95_000);
    assert_eq!(saved().await?, (EXPERIENCE_AFTER, paid_version + 1));
    Ok(())
}

#[sqlx::test]
async fn a_scripted_death_charges_the_backpack_the_main_and_the_selected_vault(pool: PgPool) -> TestResult {
    let rule = RuleFile::write("vaults", TAKES_FROM_THE_VAULTS)?;
    let mut world = TestWorld::start(&pool, &rule).await?;

    world.kill_knight().await?;

    assert_eq!(zen_told(&mut world.traveler).await?, 95_000);
    assert_eq!(stored_carried(&pool).await?, 95_000);
    assert_eq!(stored_vaults(&pool).await?, VAULTS_AFTER);
    assert_eq!(world.respawn().await?, (EXPERIENCE_AFTER, 95_000));

    world.stop().await;
    assert_eq!(stored_experience(&pool).await?, EXPERIENCE_AFTER);
    assert_eq!(stored_carried(&pool).await?, 95_000);
    assert_eq!(stored_vaults(&pool).await?, VAULTS_AFTER);
    Ok(())
}

#[sqlx::test]
async fn a_manual_drop_awaiting_its_receipt_does_not_hold_the_death_charge(pool: PgPool) -> TestResult {
    use crate::character_inventory::GroundRequestKind;

    let rule = RuleFile::write("manual-drop-pending", TAKES_FROM_THE_VAULTS)?;
    let mut world = TestWorld::start(&pool, &rule).await?;
    let presence = world.server.presence.clone();
    assert!(
        presence
            .set_ground_mark_for_test("Knight", Some(GroundRequestKind::Drop))
            .await
    );

    world.kill_knight().await?;
    assert_eq!(zen_told(&mut world.traveler).await?, 95_000);
    assert_eq!(world.respawn().await?, (EXPERIENCE_AFTER, 95_000));
    assert!(presence.set_ground_mark_for_test("Knight", None).await);
    world.stop().await;

    assert_eq!(stored_carried(&pool).await?, 95_000);
    Ok(())
}

#[sqlx::test]
async fn a_second_death_can_charge_and_respawn_while_the_first_drop_awaits_its_receipt(pool: PgPool) -> TestResult {
    let rule = RuleFile::write("drop-in-doubt", TAKES_FROM_THE_VAULTS)?;
    let mut world = TestWorld::start(&pool, &rule).await?;
    world.kill_knight().await?;
    assert_eq!(zen_told(&mut world.traveler).await?, 95_000);
    assert!(world.server.presence.set_ground_pending_for_test("Knight", true).await);
    assert_eq!(world.respawn().await?, (EXPERIENCE_AFTER, 95_000));

    world.kill_knight().await?;
    let returned = async {
        wait_for_carried(&pool, 90_250).await?;
        second_respawn_while_drop_is_pending(&mut world).await
    }
    .await;
    assert!(world.server.presence.set_ground_pending_for_test("Knight", false).await);
    world.stop().await;

    assert_eq!(returned?, 90_250);
    assert_eq!(stored_carried(&pool).await?, 90_250);
    Ok(())
}

async fn second_respawn_while_drop_is_pending(world: &mut TestWorld) -> TestResult<u32> {
    assert_eq!(zen_told(&mut world.traveler).await?, 90_250);
    world
        .simulation
        .handle
        .send(ToWorld::Time(Duration::from_secs(200)))
        .map_err(|_| "the world stopped")?;
    let packet = receive_matching(&mut world.traveler, 0xf3, 0x04).await?;
    Ok(u32::from_le_bytes(packet.as_bytes()[20..24].try_into()?))
}

#[sqlx::test]
async fn a_rule_that_fails_in_play_leaves_the_whole_charge_to_the_profile(pool: PgPool) -> TestResult {
    let rule = RuleFile::write("fails", FAILS_AT_THE_REAL_LEVEL)?;
    let mut world = TestWorld::start(&pool, &rule).await?;

    world.kill_knight().await?;

    // 1 % of the backpack, and no vault: the profile has no main_vault_zen.
    assert_eq!(zen_told(&mut world.traveler).await?, 99_000);
    assert_eq!(stored_carried(&pool).await?, 99_000);
    assert_eq!(stored_vaults(&pool).await?, VAULTS);

    world.stop().await;
    assert_eq!(stored_experience(&pool).await?, EXPERIENCE_AFTER);
    assert_eq!(stored_carried(&pool).await?, 99_000);
    assert_eq!(stored_vaults(&pool).await?, VAULTS);
    Ok(())
}

#[sqlx::test]
async fn a_disconnected_character_is_charged_while_it_stays_in_the_world(pool: PgPool) -> TestResult {
    let rule = RuleFile::write("offline", TAKES_FROM_THE_VAULTS)?;
    let TestWorld {
        server,
        simulation,
        address,
        account,
        traveler,
    } = TestWorld::start(&pool, &rule).await?;
    drop(traveler);
    let (player, _) = reservation(&server, account).await;

    kill(&simulation, player).await?;
    wait_for_carried(&pool, 95_000).await?;
    assert_eq!(stored_vaults(&pool).await?, VAULTS_AFTER);

    // The account can come back afterwards and is not charged again.
    let mut returned = login(address, "Player", 1).await;
    select_knight(&mut returned).await?;
    drop(returned);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    assert_eq!(stored_experience(&pool).await?, EXPERIENCE_AFTER);
    assert_eq!(stored_carried(&pool).await?, 95_000);
    assert_eq!(stored_vaults(&pool).await?, VAULTS_AFTER);
    Ok(())
}

#[sqlx::test]
async fn a_periodic_save_keeps_the_experience_until_the_zen_is_charged(pool: PgPool) -> TestResult {
    let rule = RuleFile::write("periodic", TAKES_FROM_THE_VAULTS)?;
    let mut config = config_with(&rule)?;
    config.presence.save_interval_seconds = 1.try_into()?;
    let mut world = TestWorld::start_with(&pool, config).await?;
    refuse_charges(&pool).await?;

    world.kill_knight().await?;
    tokio::time::sleep(Duration::from_secs(3)).await;

    assert_eq!(stored_carried(&pool).await?, CARRIED);
    assert_eq!(stored_experience(&pool).await?, EXPERIENCE);

    sqlx::raw_sql("DROP TRIGGER refuse_charge ON characters")
        .execute(&pool)
        .await?;
    assert_eq!(zen_told(&mut world.traveler).await?, 95_000);
    world.stop().await;
    assert_eq!(stored_experience(&pool).await?, EXPERIENCE_AFTER);
    Ok(())
}

#[sqlx::test]
async fn growth_that_waited_for_the_zen_is_stored_as_soon_as_it_is_charged(pool: PgPool) -> TestResult {
    let rule = RuleFile::write("growth", TAKES_FROM_THE_VAULTS)?;
    let mut world = TestWorld::start(&pool, &rule).await?;
    refuse_charges(&pool).await?;
    world.kill_knight().await?;
    // A level with one of its points already spent, as the simulation leaves it to be stored.
    let inventory = world.server.presence.active_inventory_for_test().await;
    inventory.live.reach(storage::StatPoints {
        level: 11,
        strength: 29,
        agility: 20,
        vitality: 25,
        energy: 10,
        command: 0,
        unspent_stat_points: 4,
    });
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(stored_growth(&pool).await?, (10, EXPERIENCE, 28, 0));

    sqlx::raw_sql("DROP TRIGGER refuse_charge ON characters")
        .execute(&pool)
        .await?;
    assert_eq!(zen_told(&mut world.traveler).await?, 95_000);

    // The periodic save is minutes away and the server is still running.
    let waited = timeout(WAIT, async {
        while stored_growth(&pool).await? != (11, EXPERIENCE_AFTER, 29, 4) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await;
    match waited {
        Ok(read) => read?,
        Err(_) => panic!("stored {:?}", stored_growth(&pool).await?),
    }
    world.stop().await;
    Ok(())
}

/// Level, experience, strength and free points as stored.
async fn stored_growth(pool: &PgPool) -> Result<(i32, i64, i32, i32), sqlx::Error> {
    sqlx::query_as("SELECT level, experience, strength, unspent_stat_points FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
}

#[sqlx::test]
async fn a_level_held_back_by_a_debt_is_saved_as_soon_as_the_zen_is_charged(pool: PgPool) -> TestResult {
    let mut config = example()?;
    // No periodic save can stand in for the one the settlement owes.
    config.presence.save_interval_seconds = 3600.try_into()?;
    // The refused charge is tried again after this, well inside what the test waits for it.
    config.registry.renew_seconds = 1.try_into()?;
    let (server, simulation, address, _) = start_beside_a_still_monster(&pool, config).await?;
    let mut knight = login(address, "Player", 1).await;
    send(&mut knight, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut knight).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query(
        "UPDATE characters SET position_x = 178, position_y = 116, strength = 2000, agility = 2000, zen = $1
         WHERE name = 'Knight'",
    )
    .bind(CARRIED)
    .execute(&pool)
    .await?;
    select_knight(&mut knight).await?;
    let monster = timeout(WAIT, async {
        loop {
            let packet = receive(&mut knight).await;
            if packet.code() == 0x13 {
                break [packet.as_bytes()[5] & 0x7f, packet.as_bytes()[6]];
            }
        }
    })
    .await?;
    refuse_charges(&pool).await?;
    assert!(server.presence.owe_zen_for_test("Knight").await);

    let swing = Packet::short(0xd7, &[monster[0], monster[1], 0x78, 3])?;
    for _ in 0..5 {
        send(&mut knight, swing.clone()).await;
    }
    receive_matching_code(&mut knight, 0x16).await?;
    // Time for the save that the level asks for, which the debt holds back.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(stored_level(&pool).await?, (1, 0, 0));

    sqlx::raw_sql("DROP TRIGGER refuse_charge ON characters")
        .execute(&pool)
        .await?;
    zen_told(&mut knight).await?;

    // Level, experience and free points, long before the periodic save would write them.
    timeout(Duration::from_secs(3), async {
        while stored_level(&pool).await? != (2, 100, 5) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    drop(knight);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_scroll_is_not_spent_on_a_level_held_back_by_a_debt(pool: PgPool) -> TestResult {
    let generation = GenerationCopy::asking_level_two_for_fire_ball()?;
    let mut config = example()?;
    config.world.generation.clone_from(&generation.0);
    config.presence.save_interval_seconds = 3600.try_into()?;
    let (server, simulation, mut wizard) = wizard_leveled_under_a_debt(&pool, config).await?;

    assert_eq!(use_the_scroll(&mut wizard).await?[2..4], [0x26, 0xfd]);
    assert_eq!(stored_level(&pool).await?, (1, 0, 0));
    assert_eq!(scrolls_and_fire_balls(&pool).await?, (1, 0));

    drop(wizard);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

/// A Dark Wizard with the energy and the scroll of Fire Ball, whose level 2 a Zen debt keeps unsaved.
async fn wizard_leveled_under_a_debt(pool: &PgPool, config: Config) -> TestResult<(Server, Simulation, Wire)> {
    let (server, simulation, address, _) = start_beside_a_still_monster(pool, config).await?;
    let mut wizard = login(address, "Player", 1).await;
    create_wizard_owing_a_level(pool, &mut wizard).await?;
    let monster = enter_beside_the_monster(&mut wizard).await?;
    server.presence.give_up_zen_for_test("Knight").await;
    swing_until_paid(&mut wizard, monster).await?;
    Ok((server, simulation, wizard))
}

/// A Dark Wizard one monster away from level 2, carrying Zen and the scroll of Fire Ball.
async fn create_wizard_owing_a_level(pool: &PgPool, client: &mut Wire) -> TestResult {
    send(client, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(client).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query(
        "UPDATE characters SET class = 'dark_wizard', energy = 40, position_x = 178, position_y = 116,
         strength = 2000, agility = 2000, zen = $1 WHERE name = 'Knight'",
    )
    .bind(CARRIED)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', 0, 'scroll_of_fire_ball', 0, 1 FROM characters WHERE name = 'Knight'",
    )
    .execute(pool)
    .await?;
    Ok(())
}

#[sqlx::test]
async fn a_point_of_a_level_held_back_by_a_debt_does_not_stop_a_lesson_already_allowed(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.presence.save_interval_seconds = 3600.try_into()?;
    let (server, simulation, mut wizard) = wizard_leveled_under_a_debt(&pool, config).await?;
    send(&mut wizard, Packet::short(0xf3, &[6, 2])?).await;
    assert_eq!(receive_matching(&mut wizard, 0xf3, 0x06).await?.as_bytes()[4], 0x12);

    assert_eq!(use_the_scroll(&mut wizard).await?[2..4], [0xf3, 0x11]);

    assert_eq!(scrolls_and_fire_balls(&pool).await?, (0, 1));
    assert_eq!(stored_level(&pool).await?, (1, 0, 0));
    let vitality: i32 = sqlx::query_scalar("SELECT vitality FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await?;
    assert_eq!(vitality, 25);

    drop(wizard);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn an_entry_cut_before_its_reply_still_follows_the_level_and_the_vip_bonus(pool: PgPool) -> TestResult {
    // At this rate only a huge VIP bonus can pay the experience of a level.
    let generation = GenerationCopy::paying_only_through_vip()?;
    let mut config = example()?;
    config.world.generation.clone_from(&generation.0);
    config.world.vip_profile = Some(generation.0.join("vip.toml"));
    let (server, simulation, address, account) = start_beside_a_still_monster(&pool, config.clone()).await?;
    let mut knight = login(address, "Player", 1).await;
    send(&mut knight, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut knight).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query(
        "UPDATE characters SET position_x = 178, position_y = 116, strength = 2000, agility = 2000
         WHERE name = 'Knight'",
    )
    .execute(&pool)
    .await?;
    let terms = storage::VipTerms {
        package: "gold",
        world: None,
        days: std::num::NonZeroU32::MIN,
        schedule: storage::VipSchedule::Consecutive,
    };
    database_of(&pool, &config).await?.grant_vip(account, terms).await?;

    let resume = super::pause_count_update(&simulation.handle).await;
    let select = Packet::short(0xf3, b"\x03Knight\0\0\0\0")?;
    send(&mut knight, select.clone()).await;
    assert_eq!(&receive(&mut knight).await.as_bytes()[2..4], &[0xf3, 3]);
    drop(knight);
    timeout(WAIT, async {
        while !server.clients.outboxes().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    resume.send(()).map_err(|_| "the world must still be paused")?;
    reservation(&server, account).await;

    let mut returned = login(address, "Player", 1).await;
    send(&mut returned, select).await;
    let monster = receive_matching_code(&mut returned, 0x13).await?;
    let monster = [monster.as_bytes()[5] & 0x7f, monster.as_bytes()[6]];
    let swing = Packet::short(0xd7, &[monster[0], monster[1], 0x78, 3])?;
    for _ in 0..5 {
        send(&mut returned, swing.clone()).await;
    }
    let level = timeout(WAIT, async {
        loop {
            let packet = receive(&mut returned).await;
            if packet.as_bytes().get(2..4) == Some(&[0xf3, 5]) {
                return packet;
            }
        }
    })
    .await?;

    assert_eq!(level.as_bytes()[4..6], [2, 0]);
    drop(returned);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_use_vetoed_before_studying_writes_no_progress(pool: PgPool) -> TestResult {
    let (server, simulation, mut wizard, _) = wizard_with_unsaved_level(&pool, example()?, REFUSES).await?;
    assert!(server.presence.set_ground_pending_for_test("Knight", true).await);

    assert_eq!(use_the_scroll(&mut wizard).await?[2..4], [0x26, 0xfd]);

    // Only the save that the level itself asked for.
    assert_eq!(level_writes(&pool).await?, 1);
    assert!(server.presence.set_ground_pending_for_test("Knight", false).await);
    // The exit save retries without end while the store refuses the level.
    sqlx::query("DROP TRIGGER refuse_level ON characters")
        .execute(&pool)
        .await?;
    drop(wizard);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_use_does_not_wait_without_limit_for_another_writer(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.database.acquire_seconds = std::num::NonZeroU64::MIN;
    let (server, simulation, mut wizard, _) = wizard_with_unsaved_level(&pool, config, REFUSES).await?;
    let (held, holding) = oneshot::channel();
    let (release, released) = oneshot::channel();
    let presence = server.presence.clone();
    let writer = tokio::spawn(async move { presence.hold_checkpoint_for_test(held, released).await });
    holding.await?;

    assert_eq!(use_the_scroll(&mut wizard).await?[2..4], [0x26, 0xfd]);
    assert_eq!(scrolls_and_fire_balls(&pool).await?, (1, 0));

    release.send(()).map_err(|()| "the writer stopped")?;
    writer.await?;
    // The exit save retries without end while the store refuses the level.
    sqlx::query("DROP TRIGGER refuse_level ON characters")
        .execute(&pool)
        .await?;
    drop(wizard);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

const REFUSES: &str = "RAISE EXCEPTION 'not yet';";
/// Reject the automatic save so the test can hold the next attempt past the lesson's deadline.
const WAITS_AFTER_REFUSING: &str = "IF currval('level_writes') = 1 THEN RAISE EXCEPTION 'not yet'; END IF;
    PERFORM set_config('lock_timeout', '0', true); PERFORM pg_advisory_xact_lock(7); RETURN NEW;";

/// A Dark Wizard holding Fire Ball's scroll, whose level 2 the store has just failed to take.
async fn wizard_with_unsaved_level(
    pool: &PgPool,
    mut config: Config,
    on_level_write: &str,
) -> TestResult<(Server, Simulation, Wire, SocketAddr)> {
    config.presence.save_interval_seconds = 3600.try_into()?;
    config.registry.renew_seconds = 60.try_into()?;
    config.registry.takeover_seconds = 120.try_into()?;
    let (server, simulation, address, _) = start_beside_a_still_monster(pool, config).await?;
    let mut wizard = login(address, "Player", 1).await;
    send(&mut wizard, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut wizard).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    seed_wizard_whose_level_writes(pool, on_level_write).await?;
    fell_the_monster(&mut wizard).await?;
    timeout(WAIT, async {
        while level_writes(pool).await? == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    Ok((server, simulation, wizard, address))
}

async fn seed_wizard_whose_level_writes(pool: &PgPool, on_write: &str) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "UPDATE characters SET class = 'dark_wizard', energy = 40, position_x = 178, position_y = 116,
             strength = 2000, agility = 2000 WHERE name = 'Knight';
         INSERT INTO items (character_id, location, slot, definition, level, durability)
             SELECT id, 'inventory', 0, 'scroll_of_fire_ball', 0, 1 FROM characters WHERE name = 'Knight';
         CREATE SEQUENCE level_writes;
         CREATE FUNCTION refuse_level() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN PERFORM nextval('level_writes'); {on_write} END $$;
         CREATE TRIGGER refuse_level BEFORE UPDATE OF level ON characters
             FOR EACH ROW WHEN (OLD.level IS DISTINCT FROM NEW.level) EXECUTE FUNCTION refuse_level();"
    )))
    .execute(pool)
    .await?;
    Ok(())
}

/// Enters the world and returns once the monster beside it paid its experience.
async fn fell_the_monster(client: &mut Wire) -> TestResult {
    let monster = enter_beside_the_monster(client).await?;
    swing_until_paid(client, monster).await
}

/// Selects the character, listed with its skills, and returns the number of the monster it sees.
async fn enter_beside_the_monster(client: &mut Wire) -> TestResult<[u8; 2]> {
    send(client, Packet::short(0xf3, b"\x03Knight\0\0\0\0")?).await;
    let monster = receive_matching_code(client, 0x13).await?;
    Ok([monster.as_bytes()[5] & 0x7f, monster.as_bytes()[6]])
}

async fn swing_until_paid(client: &mut Wire, [high, low]: [u8; 2]) -> TestResult {
    let swing = Packet::short(0xd7, &[high, low, 0x78, 3])?;
    for _ in 0..5 {
        send(client, swing.clone()).await;
    }
    receive_matching_code(client, 0x16).await?;
    Ok(())
}

async fn level_writes(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT CASE WHEN is_called THEN last_value ELSE 0 END FROM level_writes")
        .fetch_one(pool)
        .await
}

async fn waits_behind(pool: &PgPool, blocker: i32) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT FROM pg_stat_activity WHERE $1 = ANY(pg_blocking_pids(pid)))")
        .bind(blocker)
        .fetch_one(pool)
        .await
}

#[sqlx::test]
async fn a_late_level_write_does_not_stop_a_lesson_the_saved_level_allows(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.database.acquire_seconds = std::num::NonZeroU64::MIN;
    let (server, simulation, mut wizard, _) = wizard_with_unsaved_level(&pool, config, WAITS_AFTER_REFUSING).await?;
    let (lock, blocker) = hold_advisory_lock_seven(&pool).await?;
    // The spend queues behind the level write only once the lesson has stopped waiting for it.
    let release = async {
        wait_for_a_second_waiter(&pool, blocker).await?;
        lock.commit().await?;
        Ok::<(), Box<dyn std::error::Error>>(())
    };

    let (answer, ()) = tokio::try_join!(use_the_scroll(&mut wizard), release)?;

    assert_eq!(answer[2..4], [0xf3, 0x11]);
    assert_eq!(scrolls_and_fire_balls(&pool).await?, (0, 1));
    // The write answered after its deadline, so it was not committed.
    assert_eq!(stored_level(&pool).await?.0, 1);
    assert_eq!(level_writes(&pool).await?, 2);

    // The attempt is kept, so a later save still stores the level.
    sqlx::query("DROP TRIGGER refuse_level ON characters")
        .execute(&pool)
        .await?;
    drop(wizard);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    assert_eq!(stored_level(&pool).await?, (2, 100, 5));
    Ok(())
}

#[sqlx::test]
async fn a_late_level_write_keeps_the_scroll_that_needs_that_level(pool: PgPool) -> TestResult {
    let generation = GenerationCopy::asking_level_two_for_fire_ball()?;
    let mut config = example()?;
    config.world.generation.clone_from(&generation.0);
    config.database.acquire_seconds = std::num::NonZeroU64::MIN;
    let (server, simulation, mut wizard, _) = wizard_with_unsaved_level(&pool, config, WAITS_AFTER_REFUSING).await?;
    let (lock, blocker) = hold_advisory_lock_seven(&pool).await?;

    assert_eq!(use_the_scroll(&mut wizard).await?[2..4], [0x26, 0xfd]);
    assert!(waits_behind(&pool, blocker).await?);
    assert_eq!(level_writes(&pool).await?, 2);
    assert_eq!(scrolls_and_fire_balls(&pool).await?, (1, 0));

    lock.commit().await?;
    // Waits for the held write to end before it can drop the trigger.
    sqlx::query("DROP TRIGGER refuse_level ON characters")
        .execute(&pool)
        .await?;
    assert_eq!(stored_level(&pool).await?.0, 1);
    drop(wizard);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_return_does_not_bring_back_a_level_whose_lost_selection_had_no_known_owner(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.database.acquire_seconds = std::num::NonZeroU64::MIN;
    let (server, simulation, mut wizard, address) = wizard_with_unsaved_level(&pool, config, REFUSES).await?;
    let scroll = Packet::encrypted_short(0x26, &[12, 0, 0])?;
    let use_it = async {
        send(&mut wizard, scroll).await;
        Ok(())
    };
    let unanswered = lose_the_selection_without_saying_whose(&pool, use_it).await?;
    timeout(WAIT, async { while let Ok(Some(_)) = wizard.next().await {} }).await?;
    unanswered.commit().await?;
    sqlx::query("DROP TRIGGER refuse_level ON characters")
        .execute(&pool)
        .await?;

    let (returned, entry) = return_to_the_knight(address).await?;

    assert_eq!(EnterWorld::read(&entry)?.map(|entry| entry.experience), Some(0));
    drop(returned);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

/// Uses the first backpack cell and returns the refusal or the list addition that answers it.
async fn use_the_scroll(client: &mut Wire) -> TestResult<Vec<u8>> {
    send(client, Packet::encrypted_short(0x26, &[12, 0, 0])?).await;
    Ok(timeout(WAIT, async {
        loop {
            let packet = receive(client).await;
            let bytes = packet.as_bytes();
            if (packet.code() == 0x26 && bytes[3] == 0xfd) || bytes.get(2..4) == Some(&[0xf3, 0x11]) {
                return bytes.to_vec();
            }
        }
    })
    .await?)
}

async fn scrolls_and_fire_balls(pool: &PgPool) -> Result<(i64, i64), sqlx::Error> {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM items WHERE definition = 'scroll_of_fire_ball'),
         (SELECT count(*) FROM character_skills WHERE skill_key = 'fire_ball')",
    )
    .fetch_one(pool)
    .await
}

/// The packaged generation, copied for one test so that a skill can ask for a level.
pub(super) struct GenerationCopy(pub(super) PathBuf);

impl GenerationCopy {
    pub(super) fn of_the_packaged(label: &str) -> std::io::Result<Self> {
        let packaged = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../generations/season-1"));
        let copy = Self(std::env::temp_dir().join(format!("mu-{label}-{}", std::process::id())));
        copy_tree(&packaged, &copy.0)?;
        Ok(copy)
    }

    fn paying_only_through_vip() -> std::io::Result<Self> {
        let copy = Self::of_the_packaged("cut-entry")?;
        let profile = copy.0.join("profiles/repack-1.02i.toml");
        let rated = std::fs::read_to_string(&profile)?.replacen(
            "monster_multiplier = 1000.0",
            "monster_multiplier = 0.000001",
            1,
        );
        std::fs::write(profile, rated)?;
        std::fs::write(
            copy.0.join("vip.toml"),
            "[vip]\npackages = [{ key = 'gold', name = 'Gold', experience_bonus_percent = 100000 }]\n",
        )?;
        Ok(copy)
    }

    fn asking_level_two_for_fire_ball() -> std::io::Result<Self> {
        let copy = Self::of_the_packaged("debt-scroll")?;
        let skills = copy.0.join("content/skills.toml");
        let demanding = std::fs::read_to_string(&skills)?
            .replace("requires = { energy = 40 }", "requires = { level = 2, energy = 40 }");
        std::fs::write(skills, demanding)?;
        Ok(copy)
    }
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

impl Drop for GenerationCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn start_beside_a_still_monster(
    pool: &PgPool,
    config: Config,
) -> TestResult<(Server, Simulation, SocketAddr, storage::AccountId)> {
    let database = database_of(pool, &config).await?;
    let catalog = database.population("season-1", None).await?.ok_or("no population")?;
    let monsters = regex::Regex::new(r#""move_range": ?\d+"#)?.replace_all(&catalog.monsters, r#""move_range": 0"#);
    let monsters = regex::Regex::new(r#""attribute": ?\d+"#)?
        .replace_all(&monsters, r#""attribute": 0"#)
        .into_owned();
    let rows = r#"[{"id":"still","monster":"budge_dragon","map":0,"distance":5,"start":[179,116],"end":[179,116],"facing":254,"count":1}]"#;
    let registry = watch::channel(Presence {
        player_count: 0,
        is_accepting_players: true,
    })
    .0;
    let mut applied = Ok(());
    let started = start_arranged(pool.clone(), 65_536, config, registry, |generation| {
        applied = generation.apply_population(&monsters, rows);
    })
    .await?;
    applied?;
    Ok(started)
}

async fn database_of(pool: &PgPool, config: &Config) -> TestResult<storage::Database> {
    let base = std::env::var("DATABASE_URL")?;
    let (server, _) = base.rsplit_once('/').ok_or("invalid test database URL")?;
    let name = pool
        .connect_options()
        .get_database()
        .ok_or("missing test database name")?
        .to_owned();
    let database = storage::Database::connect(&format!("{server}/{name}"), (&config.database).into()).await?;
    database.migrate().await?;
    Ok(database)
}

async fn receive_matching_code(client: &mut Wire, code: u8) -> TestResult<Packet> {
    Ok(timeout(WAIT, async {
        loop {
            let packet = receive(client).await;
            if packet.code() == code {
                return packet;
            }
        }
    })
    .await?)
}

async fn stored_level(pool: &PgPool) -> Result<(i32, i64, i32), sqlx::Error> {
    sqlx::query_as("SELECT level, experience, unspent_stat_points FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
}

async fn refuse_charges(pool: &PgPool) -> TestResult {
    sqlx::raw_sql(
        "CREATE FUNCTION refuse_charge() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN RAISE EXCEPTION 'not yet'; END $$;
         CREATE TRIGGER refuse_charge BEFORE UPDATE OF zen ON characters
             FOR EACH ROW WHEN (OLD.zen IS DISTINCT FROM NEW.zen) EXECUTE FUNCTION refuse_charge();",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// A copy of the generation that holds one Luau module for one test.
struct RuleFile(PathBuf);

impl RuleFile {
    fn write(name: &str, source: &str) -> TestResult<Self> {
        let folder = std::env::temp_dir().join(format!("mu-death-e2e-{}-{name}", std::process::id()));
        let rule = Self(folder);
        copy_tree(&example()?.world.generation, &rule.0)?;
        std::fs::write(rule.module(), source)?;
        Ok(rule)
    }

    fn module(&self) -> PathBuf {
        self.0.join("scripts/rule.luau")
    }
}

impl Drop for RuleFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn config_with(rule: &RuleFile) -> TestResult<Config> {
    let mut config = example()?;
    config.world.generation = rule.0.clone();
    config.vaults.extra_count = EXTRA_VAULTS;
    // The knight stands in a safe zone: the cut has to outlive the offline test.
    config.presence.safe_zone_seconds = 60.try_into()?;
    config.death_zen_module = Some(DeathZenModuleConfig {
        path: rule.module(),
        memory_bytes: 1_048_576.try_into()?,
        execution_milliseconds: 2_000.try_into()?,
        concurrent_evaluations: 1.try_into()?,
        waiting_evaluations: 1,
    });
    // A rule that does not load charges the profile too, which would let a test pass for the wrong reason.
    let generation = config.load_database_generation()?;
    let rules = generation.game_rules().death.as_ref();
    let scripts = Scripts::of(&config.world.generation);
    let loaded = DeathZen::prepare(config.death_zen_module.as_ref(), &scripts, rules, EXTRA_VAULTS)?;
    assert!(loaded.is_scripted(), "the test rule did not load");
    Ok(config)
}

/// A running world with the knight of the account playing in Lorencia.
struct TestWorld {
    server: Server,
    simulation: Simulation,
    address: SocketAddr,
    account: storage::AccountId,
    traveler: Wire,
}

impl TestWorld {
    async fn start(pool: &PgPool, rule: &RuleFile) -> TestResult<Self> {
        Self::start_with(pool, config_with(rule)?).await
    }

    async fn start_with(pool: &PgPool, config: Config) -> TestResult<Self> {
        let (server, simulation, address, account) = start_with_config(pool.clone(), 65_536, config).await?;
        let mut traveler = login(address, "Player", 1).await;
        send(&mut traveler, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
        assert_eq!(&receive(&mut traveler).await.as_bytes()[2..5], &[0xf3, 1, 1]);
        prepare_account(pool).await?;
        select_knight(&mut traveler).await?;
        Ok(Self {
            server,
            simulation,
            address,
            account,
            traveler,
        })
    }

    async fn kill_knight(&self) -> TestResult {
        let (player, _, _) = self
            .server
            .presence
            .trade_connection_for_test("Knight")
            .await
            .ok_or("expected the knight in the world")?;
        kill(&self.simulation, player).await
    }

    /// Moves the world past the respawn delay and returns the experience and Zen the client is told.
    async fn respawn(&mut self) -> TestResult<(i64, i64)> {
        self.simulation
            .handle
            .send(ToWorld::Time(Duration::from_secs(100)))
            .map_err(|_| "the world stopped")?;
        let packet = receive_matching(&mut self.traveler, 0xf3, 0x04).await?;
        let bytes = packet.as_bytes();
        let experience = u32::from_le_bytes(bytes[16..20].try_into()?);
        let zen = u32::from_le_bytes(bytes[20..24].try_into()?);
        Ok((experience.into(), zen.into()))
    }

    async fn stop(self) {
        drop(self.traveler);
        self.server.stop(WAIT).await;
        assert!(self.simulation.stop().await);
    }
}

async fn prepare_account(pool: &PgPool) -> TestResult {
    sqlx::query(
        "UPDATE characters SET position_x = 147, position_y = 145, level = 10, experience = $1, zen = $2
         WHERE name = 'Knight'",
    )
    .bind(EXPERIENCE)
    .bind(CARRIED)
    .execute(pool)
    .await?;
    for (position, zen) in VAULTS {
        sqlx::query("INSERT INTO vaults (account_id, position, zen) SELECT id, $1, $2 FROM accounts WHERE login_name = 'Player'")
            .bind(position)
            .bind(zen)
            .execute(pool)
            .await?;
    }
    sqlx::query("UPDATE accounts SET selected_vault_position = 2 WHERE login_name = 'Player'")
        .execute(pool)
        .await?;
    Ok(())
}

async fn kill(simulation: &Simulation, player: game::PlayerId) -> TestResult {
    let (outcome, hit) = oneshot::channel();
    simulation
        .handle
        .send(ToWorld::Damage {
            player,
            amount: u32::MAX,
            cause: DeathCause::Monster,
            outcome,
        })
        .map_err(|_| "the world stopped")?;
    assert_eq!(timeout(WAIT, hit).await??, DamageOutcome::Killed);
    Ok(())
}

async fn receive_matching(client: &mut Wire, code: u8, subcode: u8) -> TestResult<Packet> {
    Ok(timeout(WAIT, async {
        loop {
            let packet = receive(client).await;
            if packet.code() == code && packet.as_bytes().get(3) == Some(&subcode) {
                return packet;
            }
        }
    })
    .await?)
}

/// The balance of the next `ZenBalance`, which follows the charge.
async fn zen_told(client: &mut Wire) -> TestResult<u32> {
    let packet = receive_matching(client, 0x22, 0xfe).await?;
    Ok(u32::from_be_bytes(packet.as_bytes()[4..8].try_into()?))
}

async fn wait_for_carried(pool: &PgPool, expected: i64) -> TestResult {
    timeout(WAIT, async {
        while stored_carried(pool).await? != expected {
            tokio::task::yield_now().await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    Ok(())
}

async fn stored_carried(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT zen FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
}

async fn stored_experience(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT experience FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
}

async fn stored_vaults(pool: &PgPool) -> Result<Vec<(i16, i64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT vaults.position, vaults.zen FROM vaults JOIN accounts ON accounts.id = vaults.account_id
         WHERE accounts.login_name = 'Player' ORDER BY vaults.position",
    )
    .fetch_all(pool)
    .await
}
