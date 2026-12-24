use std::net::SocketAddr;

use sqlx::PgPool;
use tokio::time::{sleep, timeout};

use crate::login::VERSION;
use crate::support::{
    Client, PASSWORD, WAIT, account, config_text, database_of, free_address, session_count, url_of, wait_for_listed,
};
use crate::terminal::Terminal;

#[sqlx::test]
async fn vip_bonuses_follow_active_terms_and_gold_still_allows_reconnection(pool: PgPool) {
    account(&pool, "Nora").await;
    let profile = std::env::temp_dir().join(format!(
        "vip-effects-{}-{}.toml",
        pool.connect_options().get_database().unwrap(),
        std::process::id()
    ));
    std::fs::write(&profile, "[vip]\nexperience_stacking = { sum_cap_percent = 50 }\npackages = [{ key = 'gold', name = 'Gold', experience_bonus_percent = 30, allow_overlap = true }, { key = 'hunter', name = 'Hunter', item_drop_bonus_percent = 10 }]\n").unwrap();
    let address = free_address();
    let config = config_text(address).replace(
        "[world]",
        &format!("[world]\nvip_profile = {:?}\nrequired_vip = 'gold'", profile),
    );
    let mut terminal = Terminal::start(
        "mu-world",
        env!("CARGO_BIN_EXE_mu-world"),
        &config,
        Some(&url_of(&pool)),
    );
    terminal.expect_prompt(0, "");
    wait_for_listed(&database_of(&pool).await, |world| world.is_accepting_players).await;

    grant(&mut terminal, "vip grant Nora gold 30\r", "gold");
    expect_bonuses(&mut terminal, "experience +30%, item drop +0%");
    login_and_disconnect(&pool, address).await;

    grant(&mut terminal, "vip grant Nora hunter 30\r", "hunter");
    expect_bonuses(&mut terminal, "experience +30%, item drop +10%");
    login_and_disconnect(&pool, address).await;

    sqlx::query("UPDATE account_vip_grants SET starts_at = now() - interval '2 days', expires_at = now() - interval '1 day' WHERE package = 'hunter'")
        .execute(&pool).await.unwrap();
    expect_bonuses(&mut terminal, "experience +30%, item drop +0%");
    login_and_disconnect(&pool, address).await;

    grant(&mut terminal, "vip grant Nora gold 30 global\r", "gold");
    expect_bonuses(&mut terminal, "experience +30%, item drop +0%");

    grant(&mut terminal, "vip grant Nora gold 30 world overlap\r", "gold");
    expect_bonuses(&mut terminal, "experience +50%, item drop +0%");
    terminal.send("quit\r");
    terminal.expect_successful_exit();
    std::fs::remove_file(profile).unwrap();
}

fn grant(terminal: &mut Terminal, command: &str, package: &str) {
    let since = terminal.send(command);
    terminal.wait_for(since, "VIP grant", |output| {
        output.contains(&format!("VIP {package} granted to Nora")).then_some(())
    });
}

fn expect_bonuses(terminal: &mut Terminal, expected: &str) {
    let since = terminal.send("vip status Nora\r");
    terminal.wait_for(since, "VIP bonuses", |output| output.contains(expected).then_some(()));
}

async fn login_and_disconnect(pool: &PgPool, address: SocketAddr) {
    let mut client = Client::connect(address, false).await;
    assert_eq!(&client.receive().await.as_bytes()[..5], &[0xc1, 12, 0xf1, 0, 1]);
    client.login("Nora", PASSWORD, VERSION, true).await;
    client.expect_login_result(1).await;
    drop(client);
    timeout(WAIT, async {
        while session_count(pool).await != 0 {
            sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("session closes after disconnect");
}
