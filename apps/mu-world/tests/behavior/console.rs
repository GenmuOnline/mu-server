use sqlx::PgPool;
use tokio::{io::AsyncReadExt, net::TcpStream};

use crate::support::{config_text, database_of, free_address, url_of, wait_for_listed};
use crate::terminal::Terminal;

mod screen;
use screen::panel_text;

const ORIGINAL_SCREEN: &str = "\x1b[?1049l";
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
async fn ctrl_c_in_the_panel_restores_the_terminal_and_retires_the_world(pool: PgPool) {
    let mut terminal = open_terminal(&pool);
    terminal.expect_prompt(0, "");
    let database = database_of(&pool).await;
    wait_for_listed(&database, |world| world.is_accepting_players).await;
    open_panel(&mut terminal);

    let stopped = terminal.send("\x03");
    terminal.wait_for(stopped, "original screen", |output| {
        output.contains(ORIGINAL_SCREEN).then_some(())
    });
    terminal.expect_successful_exit();
    let listed = crate::support::world_0(&database).await.expect("the row stays");
    assert_eq!((listed.seconds_since_seen, listed.is_accepting_players), (None, false));
}

#[sqlx::test]
async fn the_panel_shows_recent_logs_before_and_during_viewing(pool: PgPool) {
    let address = free_address();
    let mut terminal = Terminal::start_with_log_level(
        "mu-world",
        PROGRAM,
        &config_text(address),
        Some(&url_of(&pool)),
        "debug",
    );
    let listening = "listening for game clients";
    terminal.wait_for(0, listening, |output| output.contains(listening).then_some(()));
    terminal.expect_prompt(0, "");
    let opened = open_panel(&mut terminal);
    terminal.wait_for(opened, "earlier logs on the panel", |output| {
        panel_text(output)?.contains(listening).then_some(())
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

    let closed = terminal.send("q");
    let prompt = terminal.wait_for(closed, "logs on the original screen", |output| {
        (output.contains(ORIGINAL_SCREEN) && output.contains("connection closed")).then(|| output.to_owned())
    });
    assert!(
        !prompt.contains(listening),
        "the earlier log was printed again: {prompt}"
    );
    terminal.expect_prompt(closed, "");
    terminal.send("quit\r");
    terminal.expect_successful_exit();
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
    let closed = terminal.send("\x03");
    terminal.wait_for(closed, "original screen", |output| {
        output.contains(ORIGINAL_SCREEN).then_some(())
    });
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
