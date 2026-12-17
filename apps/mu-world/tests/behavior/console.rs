use sqlx::PgPool;

use crate::support::{config_text, database_of, free_address, url_of, wait_for_listed};
use crate::terminal::Terminal;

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
