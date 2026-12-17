use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend, style::Color};

use crate::ConsoleTheme;

use super::{Panel, PanelExit, RecentLogs, key_action, render};

fn panel() -> Panel {
    Panel {
        title: "mu-world",
        status: vec![
            ("World", String::from("Main")),
            ("Database", String::from("the database does not answer")),
            ("Players", String::from("2 / 100")),
            ("Connections", String::from("5")),
        ],
        details_title: "Closed connections",
        details: vec![("Peer left", String::from("3")), ("Bad packet", String::from("1"))],
    }
}

#[test]
fn shows_players_connections_and_closes_by_reason() {
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
    terminal
        .draw(|frame| render(frame, &panel(), &RecentLogs::new(16), ConsoleTheme::Jade))
        .unwrap();
    let screen = terminal.backend().to_string();
    assert!(
        screen
            .lines()
            .any(|line| line.contains("Players") && line.contains("2 / 100")),
        "{screen}"
    );
    assert!(
        screen
            .lines()
            .any(|line| line.contains("Connections") && line.contains('5')),
        "{screen}"
    );
    assert!(
        screen
            .lines()
            .any(|line| line.contains("Peer left") && line.contains('3')),
        "{screen}"
    );
    assert!(
        screen
            .lines()
            .any(|line| line.contains("Bad packet") && line.contains('1')),
        "{screen}"
    );
    assert!(screen.contains("the database does not answer"), "{screen}");
}

#[test]
fn recent_logs_appear_below_the_state_in_mono() {
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
    let mut logs = RecentLogs::new(2);
    logs.extend(vec![
        "older message".into(),
        "\x1b[33mINFO\x1b[0m waiting".into(),
        "renewed".into(),
    ]);
    terminal
        .draw(|frame| render(frame, &panel(), &logs, ConsoleTheme::Mono))
        .unwrap();
    let screen = terminal.backend().to_string();
    assert!(screen.find("Connections") < screen.find("INFO waiting"), "{screen}");
    assert!(screen.find("INFO waiting") < screen.find("renewed"), "{screen}");
    assert!(!screen.contains("older message"), "{screen}");
    assert!(
        terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .all(|cell| cell.fg == Color::Reset && cell.bg == Color::Reset)
    );
}

#[test]
fn ctrl_c_asks_for_the_shutdown() {
    let signal = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(key_action(signal), Some(PanelExit::Shutdown));
}

#[test]
fn a_narrow_terminal_fits_every_close_reason_and_the_latest_log() {
    let mut terminal = Terminal::new(TestBackend::new(56, 24)).unwrap();
    let mut panel = panel();
    panel.details = crate::CloseReason::ALL.map(|reason| (reason.name(), "0".into())).into();
    let mut logs = RecentLogs::new(16);
    logs.extend(["world announced".into()]);
    terminal
        .draw(|frame| render(frame, &panel, &logs, ConsoleTheme::Jade))
        .unwrap();

    let screen = terminal.backend().to_string();
    assert!(panel.details.iter().all(|(name, _)| screen.contains(name)), "{screen}");
    assert!(screen.contains("world announced"), "{screen}");
}
