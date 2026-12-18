use sqlx::PgPool;
use tokio::{io::AsyncReadExt, net::TcpStream};

use crate::support::{config_text, database_of, free_address, url_of, wait_for_listed};
use crate::terminal::Terminal;

#[path = "../../../../tests/support/screen.rs"]
mod screen;
use screen::panel_text;

const ORIGINAL_SCREEN: &str = "\x1b[?1049l";
const HIDE_CURSOR: &str = "\x1b[?25l";
const LISTENING: &str = "listening for game clients";
const PROGRAM: &str = env!("CARGO_BIN_EXE_mu-world");

#[sqlx::test]
async fn a_world_panel_returns_to_the_same_console(pool: PgPool) {
    let mut terminal = open_terminal(&pool);
    terminal.expect_prompt(0, "");
    wait_for_listed(&database_of(&pool).await, |world| world.is_accepting_players).await;

    for close in ["q", "\x1b"] {
        open_panel(&mut terminal);
        let closed = terminal.send(close);
        terminal.wait_for(closed, "original screen", |output| {
            output.contains(ORIGINAL_SCREEN).then_some(())
        });
        terminal.expect_prompt(closed, "");
    }
    let typed = terminal.send("status\r");
    terminal.wait_for(typed, "world status", |output| {
        output.contains("players: 0 of 100, accepting players").then_some(())
    });
    terminal.send("quit\r");
    terminal.expect_successful_exit();
}

#[sqlx::test]
async fn pasting_unrelated_text_does_not_repaint_the_panel_for_each_character(pool: PgPool) {
    let mut terminal = open_terminal(&pool);
    terminal.expect_prompt(0, "");
    wait_for_listed(&database_of(&pool).await, |world| world.is_accepting_players).await;
    open_panel(&mut terminal);

    let text = "x".repeat(128);
    let pasted = terminal.send(&format!("{text}q"));
    let frames = terminal.wait_for(pasted, "return after pasting text", |output| {
        let (panel, _) = output.split_once(ORIGINAL_SCREEN)?;
        // Ratatui hides the cursor at the end of every panel frame.
        Some(panel.matches(HIDE_CURSOR).count())
    });
    assert!(frames < text.len(), "{frames} frames before q took effect");
    terminal.expect_prompt(pasted, "");
    terminal.send("quit\r");
    terminal.expect_successful_exit();
}

#[sqlx::test]
async fn ctrl_c_returns_to_the_console_and_a_second_ctrl_c_retires_the_world(pool: PgPool) {
    let mut terminal = panel_after_a_connection_closes(&pool).await;
    let database = database_of(&pool).await;
    wait_for_listed(&database, |world| world.is_accepting_players).await;

    let closed = terminal.send("\x03");
    expect_recent_logs_on_original_screen(&mut terminal, closed);
    terminal.expect_prompt(closed, "");
    let listed = crate::support::world_0(&database)
        .await
        .expect("the world stays listed");
    assert!(listed.is_accepting_players);

    terminal.send("\x03");
    terminal.expect_successful_exit();
    let listed = crate::support::world_0(&database).await.expect("the row stays");
    assert_eq!((listed.seconds_since_seen, listed.is_accepting_players), (None, false));
}

#[cfg(unix)]
#[sqlx::test]
async fn sigterm_keeps_the_logs_seen_while_the_panel_was_open(pool: PgPool) {
    let mut terminal = panel_after_a_connection_closes(&pool).await;
    let stopped = terminal.send_terminate();
    expect_recent_logs_on_original_screen(&mut terminal, stopped);
    terminal.expect_successful_exit();
    crate::program::assert_left_closed(&pool).await;
}

#[sqlx::test]
async fn the_panel_shows_recent_logs_before_and_during_viewing(pool: PgPool) {
    let mut terminal = panel_after_a_connection_closes(&pool).await;
    let closed = terminal.send("q");
    expect_recent_logs_on_original_screen(&mut terminal, closed);
    terminal.expect_prompt(closed, "");
    terminal.send("quit\r");
    terminal.expect_successful_exit();
}

async fn panel_after_a_connection_closes(pool: &PgPool) -> Terminal {
    let address = free_address();
    let mut terminal =
        Terminal::start_with_log_level("mu-world", PROGRAM, &config_text(address), Some(&url_of(pool)), "debug");
    terminal.wait_for(0, LISTENING, |output| output.contains(LISTENING).then_some(()));
    terminal.expect_prompt(0, "");
    let opened = open_panel(&mut terminal);
    terminal.wait_for(opened, "earlier logs on the panel", |output| {
        panel_text(output)?.contains(LISTENING).then_some(())
    });

    let mut client = TcpStream::connect(address).await.unwrap();
    client.read_exact(&mut [0; 12]).await.unwrap();
    terminal.wait_for(opened, "one open connection", |output| {
        row_shows(&panel_text(output)?, "Connections", "1").then_some(())
    });
    drop(client);
    terminal.wait_for(opened, "a new log below the status", |output| {
        let screen = panel_text(output)?;
        (screen.contains("connection closed") && row_shows(&screen, "peer left", "1")).then_some(())
    });

    terminal
}

fn expect_recent_logs_on_original_screen(terminal: &mut Terminal, closed: usize) {
    terminal.wait_for(closed, "logs on the original screen", |output| {
        let (_, restored) = output.split_once(ORIGINAL_SCREEN)?;
        assert!(
            !restored.contains(LISTENING),
            "the earlier log was printed again: {restored}"
        );
        restored.contains("connection closed").then_some(())
    });
}

#[sqlx::test]
async fn the_open_panel_reports_a_database_that_stops_answering(pool: PgPool) {
    let config = format!(
        "{}\n[registry]\nrenew_seconds = 1\ntakeover_seconds = 3\n",
        config_text(free_address())
    );
    let mut terminal = Terminal::start("mu-world", PROGRAM, &config, Some(&url_of(&pool)));
    terminal.expect_prompt(0, "");
    wait_for_listed(&database_of(&pool).await, |world| world.is_accepting_players).await;
    let opened = open_panel(&mut terminal);

    sqlx::raw_sql(
        "CREATE FUNCTION disconnect_renewal() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN RAISE SQLSTATE '08006'; END $$;
         CREATE TRIGGER disconnect_renewal BEFORE UPDATE ON worlds
         FOR EACH ROW EXECUTE FUNCTION disconnect_renewal()",
    )
    .execute(&pool)
    .await
    .unwrap();
    terminal.wait_for(opened, "database unavailable on the panel", |output| {
        panel_text(output)?
            .contains("the database does not answer")
            .then_some(())
    });

    sqlx::query("DROP TRIGGER disconnect_renewal ON worlds")
        .execute(&pool)
        .await
        .unwrap();
    terminal.wait_for(opened, "registration restored on the open panel", |output| {
        row_shows(&panel_text(output)?, "Database", "registered").then_some(())
    });
    let closed = terminal.send("q");
    terminal.wait_for(closed, "original screen", |output| {
        output.contains(ORIGINAL_SCREEN).then_some(())
    });
    terminal.expect_prompt(closed, "");
    terminal.send("quit\r");
    terminal.expect_successful_exit();
}

fn open_terminal(pool: &PgPool) -> Terminal {
    Terminal::start("mu-world", PROGRAM, &config_text(free_address()), Some(&url_of(pool)))
}

fn open_panel(terminal: &mut Terminal) -> usize {
    let opened = terminal.send("panel\r");
    terminal.wait_for(opened, "full-screen panel", |output| {
        let screen = panel_text(output)?;
        [
            "Main",
            "registered",
            "Players",
            "Connections",
            "peer left",
            "Last turn",
            "Recent logs",
        ]
        .iter()
        .all(|expected| screen.contains(expected))
        .then_some(())
    });
    opened
}

fn row_shows(screen: &str, label: &str, value: &str) -> bool {
    screen
        .lines()
        .flat_map(|line| line.split('│'))
        .any(|cell| cell.trim().strip_prefix(label).is_some_and(|rest| rest.trim() == value))
}

#[sqlx::test]
async fn the_world_palette_completes_before_enter_runs_a_command(pool: PgPool) {
    let config = config_text(free_address());
    let mut terminal = Terminal::start(
        "mu-world",
        env!("CARGO_BIN_EXE_mu-world"),
        &config,
        Some(&url_of(&pool)),
    );
    terminal.expect_prompt(0, "");

    let typed = terminal.send("s");
    terminal.expect_prompt(typed, "s");
    let entered = terminal.send("\r");
    terminal.expect_prompt(entered, "status");
    let edited = terminal.send("\x7f");
    terminal.expect_prompt(edited, "statu");

    let typed = terminal.send("\x15s");
    terminal.expect_prompt(typed, "s");
    let selected = terminal.send("\x1b[B");
    let menu = terminal.expect_prompt(selected, "s");
    assert!(menu.lines().any(|line| line.trim_start().starts_with("› shutdown ")));
    let entered = terminal.send("\r");
    terminal.expect_prompt(entered, "shutdown");
    let edited = terminal.send("\x7f");
    terminal.expect_prompt(edited, "shutdow");

    wait_for_listed(&database_of(&pool).await, |world| world.is_accepting_players).await;
    let entered = terminal.send("\x15status\r");
    terminal.wait_for(entered, "world status", |output| {
        output
            .contains("\r\nplayers: 0 of 100, accepting players\r\n")
            .then_some(())
    });
    terminal.expect_prompt(entered, "");

    let entered = terminal.send("stop\r");
    terminal.wait_for(entered, "unknown command `stop`", |output| {
        output.contains("\r\nunknown command `stop`").then_some(())
    });
    terminal.expect_prompt(entered, "");

    terminal.send("quit\r");
    terminal.expect_successful_exit();
}
