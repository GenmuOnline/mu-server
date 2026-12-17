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
