use crate::terminal::Terminal;

fn open_terminal() -> Terminal {
    let mut terminal = Terminal::start(
        "mu-login",
        env!("CARGO_BIN_EXE_mu-login"),
        "[client]\nlisten = \"127.0.0.1:0\"\nobfuscation = false\nlauncher_version = \"0.97.02\"\n",
        None,
    );
    terminal.expect_prompt(0, "");
    terminal
}

#[cfg(unix)]
#[test]
fn sigterm_stops_login_while_the_editor_waits_for_a_command() {
    let mut terminal = open_terminal();
    terminal.send_terminate();
    terminal.expect_successful_exit();
}

#[test]
fn the_login_palette_prompts_for_a_ban_target_and_ranks_lift_first() {
    let mut terminal = open_terminal();

    let typed = terminal.send("ban");
    terminal.expect_prompt(typed, "ban");
    let entered = terminal.send("\r");
    terminal.expect_prompt(entered, "account ban ");
    let edited = terminal.send("\x7f");
    terminal.expect_prompt(edited, "account ban");

    let cleared = terminal.send("\x15");
    terminal.expect_prompt(cleared, "");
    let typed = terminal.send("account ban");
    terminal.expect_prompt(typed, "account ban");
    let entered = terminal.send("\r");
    let menu = terminal.expect_prompt(entered, "account ban");
    assert!(menu.lines().any(|line| line.trim() == "Missing <account>"), "{menu}");

    let edited = terminal.send("\x7f");
    terminal.expect_prompt(edited, "account ba");

    let typed = terminal.send("\x15lift");
    let menu = terminal.expect_prompt(typed, "lift");
    assert!(menu.trim_start().starts_with("› account unban "), "{menu}");

    terminal.send("\x15quit\r");
    terminal.expect_successful_exit();
}

#[test]
fn character_restore_completes_and_prompts_for_the_name() {
    let mut terminal = open_terminal();

    let typed = terminal.send("character res");
    terminal.expect_prompt(typed, "character res");
    let completed = terminal.send("\t");
    terminal.expect_prompt(completed, "character restore ");
    let entered = terminal.send("\x7f\r");
    let menu = terminal.expect_prompt(entered, "character restore");
    assert!(menu.lines().any(|line| line.trim() == "Missing <name>"), "{menu}");

    terminal.send("\x15quit\r");
    terminal.expect_successful_exit();
}

#[cfg(feature = "panel")]
#[path = "../../../../tests/support/screen.rs"]
mod screen;

#[cfg(feature = "panel")]
#[sqlx::test]
async fn the_live_panel_shows_repeated_requests_and_selection_without_debug_logs(pool: sqlx::PgPool) {
    use crate::program::{announce_world_0, ask_on, free_address, greeted, list_of_world_0, url_of, wait_for_the_list};
    use crate::support::{SELECT_WORLD_0, SELECT_WORLD_1, WORLD_0_ADDRESS};
    use std::io::{Read, Write};

    announce_world_0(&pool, 42).await;
    let address = free_address();
    let config = format!(
        "[client]\nlisten = \"{address}\"\nobfuscation = {}\nlauncher_version = \"0.97.02\"\n",
        cfg!(feature = "obfuscation")
    );
    let mut terminal = Terminal::start(
        "mu-login",
        env!("CARGO_BIN_EXE_mu-login"),
        &config,
        Some(&url_of(&pool)),
    );
    terminal.expect_prompt(0, "");
    let expected = list_of_world_0(42);
    wait_for_the_list(address, &expected);
    let opened = terminal.send("panel\r");
    terminal.wait_for(opened, "live list panel", |output| {
        screen::panel_text(output)?.contains("Live requests").then_some(())
    });

    let mut client = greeted(address);
    for _ in 0..2 {
        assert_eq!(ask_on(&mut client, expected.len()), expected);
    }
    client.write_all(&SELECT_WORLD_1).unwrap();
    client.write_all(&SELECT_WORLD_0).unwrap();
    let mut reply = [0; 22];
    client.read_exact(&mut reply).unwrap();
    assert_eq!(reply, WORLD_0_ADDRESS);
    terminal.wait_for(opened, "list loads and selection", |output| {
        let panel = screen::panel_text(output)?;
        let (_, first) = panel.split_once("F4 02  #")?;
        let (id, _) = first.split_once('/')?;
        let id = id.parse::<u64>().ok()?;
        (panel.contains(&format!("F4 02  #{id}/1 0=42"))
            && panel.contains(&format!("F4 02  #{id}/2 0=42"))
            && panel.contains(&format!("F4 03  #{id} 1 unavailable"))
            && panel.contains(&format!("F4 03  #{id} 0 ready"))
            && !panel.contains("192.0.2.10"))
        .then_some(())
    });
    let closed = terminal.send("\x03");
    terminal.expect_prompt(closed, "");
    terminal.send("\x03");
    terminal.expect_successful_exit();
}

#[cfg(feature = "panel")]
#[test]
fn q_and_escape_return_to_the_login_prompt() {
    let mut terminal = open_terminal();
    for key in ["q", "\x1b"] {
        let opened = terminal.send("panel\r");
        terminal.wait_for(opened, "live panel", |output| {
            screen::panel_text(output)?.contains("Live requests").then_some(())
        });
        let closed = terminal.send(key);
        terminal.expect_prompt(closed, "");
    }
    terminal.send("quit\r");
    terminal.expect_successful_exit();
}

#[cfg(feature = "panel")]
#[sqlx::test]
async fn the_panel_fits_eight_lists_of_six_worlds_in_wide_and_narrow_terminals(pool: sqlx::PgPool) {
    use crate::program::{announce_world_0, ask_on, free_address, greeted, url_of, wait_for_the_list};
    announce_world_0(&pool, 42).await;
    sqlx::query(
        "INSERT INTO worlds (id, name, address, port, player_count, max_players, is_accepting_players, last_seen_at)
         SELECT n, 'World ' || n, '192.0.2.10', 55901 + n, 42, 100, true, now() FROM generate_series(1, 5) n",
    )
    .execute(&pool)
    .await
    .unwrap();
    let mut expected = vec![0xc2, 0, 31, 0xf4, 6, 0, 6];
    for code in 0..6 {
        expected.extend([code, 0, 42, 0]);
    }
    for width in [105, 56] {
        let address = free_address();
        let config = format!("[client]\nlisten = \"{address}\"\nobfuscation = false\nlauncher_version = \"0.97.02\"\n");
        let mut terminal = Terminal::start_with_display(
            "mu-login",
            env!("CARGO_BIN_EXE_mu-login"),
            &config,
            Some(&url_of(&pool)),
            ("error", width),
        );
        terminal.expect_prompt(0, "");
        wait_for_the_list(address, &expected);
        let opened = terminal.send("panel\r");
        terminal.wait_for(opened, "live panel", |output| {
            screen::panel_text(output)?.contains("Live requests").then_some(())
        });
        let mut client = greeted(address);
        for _ in 0..8 {
            assert_eq!(ask_on(&mut client, expected.len()), expected);
        }
        terminal.wait_for(opened, "all eight replies", |output| {
            let panel = screen::panel_text(output)?;
            (1..=8)
                .all(|n| panel.contains(&format!("/{n} 0=42, 1=42, 2=42, 3=42, 4=42, 5=42")))
                .then_some(())
        });
        let closed = terminal.send("q");
        terminal.expect_prompt(closed, "");
        terminal.send("quit\r");
        terminal.expect_successful_exit();
    }
}
