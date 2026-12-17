use crate::terminal::Terminal;

#[test]
fn the_login_palette_prompts_for_a_ban_target_and_ranks_lift_first() {
    let mut terminal = Terminal::start(
        "mu-login",
        env!("CARGO_BIN_EXE_mu-login"),
        "[client]\nlisten = \"127.0.0.1:0\"\nobfuscation = false\nlauncher_version = \"0.97.02\"\n",
        None,
    );
    terminal.expect_prompt(0, "");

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
