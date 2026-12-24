use std::time::Duration;

use sqlx::{PgPool, Postgres, Transaction};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

use crate::login::{VERSION, greet, start};
use crate::program::{Running, type_into};
use crate::support::{Client, PASSWORD, WAIT, account, database_of, session_count, wait_for_listed};
use crate::world::{OPEN_CELL, Player, seed};

const SETTINGS: &str = "[registry]\nrenew_seconds = 1\nclose_after_seconds = 3\ntakeover_seconds = 30\n\
                         [shutdown]\nnotice = \"Closing in {seconds} s\"";

#[sqlx::test]
async fn admissions_close_while_a_renewal_is_blocked_and_reopen_when_it_succeeds(pool: PgPool) {
    seed(&pool, "Playing", "Knight", OPEN_CELL).await;
    account(&pool, "Arriving").await;
    let world = start(&pool, "blocked-renewal", SETTINGS, crate::support::delay_resources).await;
    let mut player = Player::login(&world, "Playing", false).await;
    player.enter("Knight", OPEN_CELL).await;
    let mut waiting = greet(&world).await;
    let lock = hold_renewals(&pool).await;
    let database = database_of(&pool).await;
    wait_for_listed(&database, |world| world.seconds_since_seen.is_some_and(|age| age >= 4)).await;

    request_login(&mut waiting).await;
    expect_unavailable(&mut waiting).await;
    let mut new = greet(&world).await;
    request_login(&mut new).await;
    expect_unavailable(&mut new).await;
    assert_eq!(session_count(&pool).await, 1);

    player.step_east(OPEN_CELL, false).await;
    player
        .sees_move(player.key, [OPEN_CELL[0] + 1, OPEN_CELL[1]], 0x70)
        .await;

    lock.commit().await.expect("release the waiting renewal");
    wait_for_listed(&database, |world| {
        world.is_accepting_players && world.seconds_since_seen.is_some_and(|age| age < 2)
    })
    .await;
    expect_admission_to_reopen(&world).await;
}

#[sqlx::test]
async fn a_successful_renewal_cannot_reopen_admissions_during_shutdown(pool: PgPool) {
    account(&pool, "Arriving").await;
    let mut world = start(&pool, "shutdown-during-renewal", SETTINGS, |config| config).await;
    let mut waiting = greet(&world).await;
    let lock = hold_renewals(&pool).await;
    let database = database_of(&pool).await;
    wait_for_listed(&database, |world| world.seconds_since_seen.is_some_and(|age| age >= 4)).await;
    request_login(&mut waiting).await;
    expect_unavailable(&mut waiting).await;

    type_into(&mut world, "shutdown 30\n");
    let notice = waiting.receive().await;
    assert_eq!(notice.code(), 0x0d);
    assert_eq!(&notice.as_bytes()[13..], b"Closing in 30 s\0");
    lock.commit()
        .await
        .expect("release the waiting renewal during shutdown");
    wait_for_listed(&database, |world| {
        !world.is_accepting_players && world.seconds_since_seen.is_some_and(|age| age < 2)
    })
    .await;

    request_login(&mut waiting).await;
    waiting.expect_login_result(4).await;
    assert!(
        timeout(WAIT, TcpStream::connect(world.address))
            .await
            .expect("the connection attempt gets an answer")
            .is_err()
    );
    assert_eq!(session_count(&pool).await, 0);
}

async fn request_login(client: &mut Client) {
    client.login("Arriving", PASSWORD, VERSION, true).await;
}

async fn expect_unavailable(client: &mut Client) {
    let notice = client.receive().await;
    assert_eq!(notice.code(), 0x0d, "expected a notice, got {notice:?}");
    client.expect_login_result(7).await;
}

async fn expect_admission_to_reopen(world: &Running) {
    timeout(WAIT, async {
        loop {
            let mut client = greet(world).await;
            request_login(&mut client).await;
            let mut reply = client.receive().await;
            while reply.code() == 0x0d {
                reply = client.receive().await;
            }
            match reply.as_bytes() {
                [0xc1, 5, 0xf1, 1, 1] => return,
                [0xc1, 5, 0xf1, 1, 7] => sleep(Duration::from_millis(50)).await,
                other => panic!("unexpected login reply: {other:02x?}"),
            }
        }
    })
    .await
    .expect("a new login succeeds after the registry recovers");
}

async fn hold_renewals(pool: &PgPool) -> Transaction<'static, Postgres> {
    // A statement trigger waits before the update can lock the row that login reads.
    sqlx::raw_sql(
        "CREATE FUNCTION wait_to_renew() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             PERFORM pg_advisory_xact_lock_shared(1);
             RETURN NULL;
         END;
         $$;
         CREATE TRIGGER wait_to_renew BEFORE UPDATE OF last_seen_at ON worlds
             FOR EACH STATEMENT EXECUTE FUNCTION wait_to_renew();",
    )
    .execute(pool)
    .await
    .expect("intercept world renewals");
    let mut lock = pool.begin().await.expect("start the lock transaction");
    sqlx::query("SELECT pg_advisory_xact_lock(1)")
        .execute(&mut *lock)
        .await
        .expect("delay registry updates");
    lock
}

#[sqlx::test]
async fn vip_world_checks_password_then_requires_a_current_membership(pool: PgPool) {
    use std::num::NonZeroU32;
    use storage::{VipSchedule, VipTerms, WorldId};

    let player = account(&pool, "Arriving").await;
    let profile = std::env::temp_dir().join(format!(
        "vip-admission-{}-{}.toml",
        pool.connect_options().get_database().unwrap(),
        std::process::id()
    ));
    std::fs::write(&profile, "[vip]\npackages = [{ key = 'gold', name = 'Gold' }]\n").unwrap();
    let world = start(&pool, "vip-admission", "", |config| {
        config.replace(
            "[world]",
            &format!("[world]\nvip_profile = {:?}\nrequired_vip = 'gold'", profile),
        )
    })
    .await;
    std::fs::remove_file(profile).unwrap();
    let mut client = greet(&world).await;
    client.login("Arriving", b"wrong", VERSION, true).await;
    client.expect_login_result(0).await;
    request_login(&mut client).await;
    let notice = client.receive().await;
    assert_eq!(notice.code(), 0x0d);
    client.expect_login_result(10).await;
    assert_eq!(session_count(&pool).await, 0);

    let database = database_of(&pool).await;
    database
        .grant_vip(
            player,
            VipTerms {
                package: "gold",
                world: Some(WorldId::new(0)),
                days: NonZeroU32::new(30).unwrap(),
                schedule: VipSchedule::Consecutive,
            },
        )
        .await
        .unwrap();
    request_login(&mut client).await;
    client.expect_login_result(1).await;

    let global = account(&pool, "Global").await;
    database
        .grant_vip(
            global,
            VipTerms {
                package: "gold",
                world: None,
                days: NonZeroU32::new(30).unwrap(),
                schedule: VipSchedule::Consecutive,
            },
        )
        .await
        .unwrap();
    let mut global_client = greet(&world).await;
    global_client.login("Global", PASSWORD, VERSION, true).await;
    global_client.expect_login_result(1).await;

    account(&pool, "Admin").await;
    sqlx::query("INSERT INTO account_roles (account_id, role, granted_by) SELECT id, 'administrator', 'console' FROM accounts WHERE login_name = 'Admin'").execute(&pool).await.unwrap();
    let mut admin = greet(&world).await;
    admin.login("Admin", PASSWORD, VERSION, true).await;
    admin.expect_login_result(1).await;

    account(&pool, "Future").await;
    sqlx::query("INSERT INTO account_vip_grants (account_id, package, starts_at, expires_at) SELECT id, 'gold', now() + interval '1 day', now() + interval '2 days' FROM accounts WHERE login_name = 'Future'").execute(&pool).await.unwrap();
    let mut future = greet(&world).await;
    future.login("Future", PASSWORD, VERSION, true).await;
    assert_eq!(future.receive().await.code(), 0x0d);
    future.expect_login_result(10).await;
}

#[sqlx::test]
async fn console_grants_renew_consecutively_and_reports_active_bonuses(pool: PgPool) {
    use crate::support::{config_text, free_address, url_of};
    use crate::terminal::Terminal;

    account(&pool, "Nora").await;
    let profile = std::env::temp_dir().join(format!(
        "vip-console-{}-{}.toml",
        pool.connect_options().get_database().unwrap(),
        std::process::id()
    ));
    std::fs::write(&profile, "[vip]\npackages = [{ key = 'gold', name = 'Gold', experience_bonus_percent = 20, item_drop_bonus_percent = 10 }]\n").unwrap();
    let config = config_text(free_address()).replace("[world]", &format!("[world]\nvip_profile = {:?}", profile));
    let mut terminal = Terminal::start(
        "mu-world",
        env!("CARGO_BIN_EXE_mu-world"),
        &config,
        Some(&url_of(&pool)),
    );
    terminal.expect_prompt(0, "");
    wait_for_listed(&database_of(&pool).await, |world| world.is_accepting_players).await;
    let first = terminal.send("vip grant Nora gold 30\r");
    terminal.wait_for(first, "first VIP grant", |output| {
        output.contains("VIP gold granted to Nora").then_some(())
    });
    let second = terminal.send("vip grant Nora gold 30\r");
    terminal.wait_for(second, "second VIP grant", |output| {
        output.contains("VIP gold granted to Nora").then_some(())
    });
    let status = terminal.send("vip status Nora\r");
    terminal.wait_for(status, "VIP status", |output| {
        (output.contains("gold (world, active)")
            && output.contains("gold (world, scheduled)")
            && output.contains("experience +20%, item drop +10%"))
        .then_some(())
    });
    terminal.send("quit\r");
    terminal.expect_successful_exit();
    std::fs::remove_file(profile).unwrap();
}

#[sqlx::test]
async fn an_operator_can_quit_while_a_vip_grant_waits_for_an_account_lock(pool: PgPool) {
    use crate::support::{config_text, free_address, url_of};
    use crate::terminal::Terminal;

    account(&pool, "Locked").await;
    let profile = std::env::temp_dir().join(format!(
        "vip-lock-{}-{}.toml",
        pool.connect_options().get_database().unwrap(),
        std::process::id()
    ));
    std::fs::write(&profile, "[vip]\npackages = [{ key = 'gold', name = 'Gold' }]\n").unwrap();
    let config = config_text(free_address()).replace("[world]", &format!("[world]\nvip_profile = {:?}", profile));
    let mut terminal = Terminal::start(
        "mu-world",
        env!("CARGO_BIN_EXE_mu-world"),
        &config,
        Some(&url_of(&pool)),
    );
    terminal.expect_prompt(0, "");
    std::fs::remove_file(profile).unwrap();
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM accounts WHERE login_name = 'Locked' FOR UPDATE")
        .fetch_one(&mut *lock)
        .await
        .unwrap();
    terminal.send("vip grant Locked gold 30\r");
    timeout(WAIT, async {
        loop {
            let waiting: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock' AND query LIKE '%accounts%')")
                .fetch_one(&pool).await.unwrap();
            if waiting { break; }
            sleep(Duration::from_millis(20)).await;
        }
    }).await.expect("the VIP grant waits for the lock");
    terminal.send("quit\r");
    terminal.expect_successful_exit();
    lock.rollback().await.unwrap();
}

#[sqlx::test]
async fn piped_vip_commands_finish_in_order_before_quit(pool: PgPool) {
    use crate::program::{read_stdout, wait_for_exit};
    account(&pool, "Nora").await;
    let profile = std::env::temp_dir().join(format!(
        "vip-pipe-{}-{}.toml",
        pool.connect_options().get_database().unwrap(),
        std::process::id()
    ));
    std::fs::write(&profile, "[vip]\npackages = [{ key = 'gold', name = 'Gold' }]\n").unwrap();
    let mut world = start(&pool, "vip-pipe", "", |config| {
        config.replace("[world]", &format!("[world]\nvip_profile = {:?}", profile))
    })
    .await;
    std::fs::remove_file(profile).unwrap();
    type_into(
        &mut world,
        "vip grant Nora gold 30\nvip grant Nora gold 30\nvip status Nora\nquit\n",
    );
    assert!(wait_for_exit(&mut world).success());
    let output = read_stdout(&mut world);
    assert_eq!(output.matches("VIP gold granted to Nora").count(), 2, "{output}");
    assert!(
        output.contains("gold (world, active)") && output.contains("gold (world, scheduled)"),
        "{output}"
    );
}
