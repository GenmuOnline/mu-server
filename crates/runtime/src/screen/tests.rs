use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend, style::Color};

use crate::ConsoleTheme;

use super::{Panel, RecentLogs, closes_the_panel, render};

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
fn ctrl_c_returns_to_the_console_like_q_and_escape() {
    let signal = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert!(closes_the_panel(signal));
}

#[test]
fn the_panel_labels_ctrl_c_as_a_return_key() {
    let mut terminal = Terminal::new(TestBackend::new(48, 24)).unwrap();
    terminal
        .draw(|frame| render(frame, &panel(), &RecentLogs::new(16), ConsoleTheme::Mono))
        .unwrap();
    let screen = terminal.backend().to_string();
    assert!(screen.contains("q / Esc / Ctrl+C  Return to console"), "{screen}");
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

#[test]
fn a_48_column_panel_keeps_each_count_beside_its_close_reason() {
    let mut terminal = Terminal::new(TestBackend::new(48, 24)).unwrap();
    let mut panel = panel();
    panel.details = crate::CloseReason::ALL
        .into_iter()
        .enumerate()
        .map(|(index, reason)| (reason.name(), (100 + index).to_string()))
        .collect();
    terminal
        .draw(|frame| render(frame, &panel, &RecentLogs::new(16), ConsoleTheme::Jade))
        .unwrap();

    let screen = terminal.backend().to_string();
    for (reason, count) in panel.details {
        let value = screen.lines().find_map(|line| {
            let (_, rest) = line.split_once(reason)?;
            rest.trim_start().split([' ', '│']).next()
        });
        assert_eq!(value, Some(count.as_str()), "{reason}\n{screen}");
    }
}

#[test]
fn eight_long_requests_stay_on_screen_at_both_terminal_widths() {
    let mut panel = panel();
    panel.details_title = "Live requests";
    panel.details = (1..=8)
        .map(|n| ("F4 02", format!("#7/{n} 0=42, 1=42, 2=42, 3=42, 4=42, 5=42")))
        .collect();
    for width in [105, 56] {
        let mut terminal = Terminal::new(TestBackend::new(width, 29)).unwrap();
        terminal
            .draw(|frame| render(frame, &panel, &RecentLogs::new(8), ConsoleTheme::Mono))
            .unwrap();
        let screen = terminal.backend().to_string();
        for (_, request) in &panel.details {
            assert!(screen.contains(request), "{screen}");
        }
    }
}

#[test]
fn the_panel_marks_clipped_values_and_requests_below_the_fold() {
    let mut terminal = Terminal::new(TestBackend::new(56, 24)).unwrap();
    let mut panel = panel();
    panel.details_title = "Live requests";
    panel.details = (1..=10)
        .map(|n| {
            (
                "F4 02",
                format!("#7/{n} 0=42, 1=42, 2=42, 3=42, 4=42, 5=42, 6=42, 7=42, 8=42, 9=42"),
            )
        })
        .collect();
    terminal
        .draw(|frame| render(frame, &panel, &RecentLogs::new(8), ConsoleTheme::Mono))
        .unwrap();
    let screen = terminal.backend().to_string();
    assert!(screen.contains("Live requests (+3)"), "{screen}");
    assert_eq!(screen.matches('…').count(), 7, "{screen}");
}

#[test]
fn a_short_two_column_panel_keeps_the_newest_requests_together() {
    let mut terminal = Terminal::new(TestBackend::new(56, 24)).unwrap();
    let mut panel = panel();
    panel.details_title = "Live requests";
    panel.details = (1..=16).rev().map(|n| ("F4 02", format!("#7/{n} 0=42"))).collect();
    terminal
        .draw(|frame| render(frame, &panel, &RecentLogs::new(8), ConsoleTheme::Mono))
        .unwrap();
    let screen = terminal.backend().to_string();
    assert!(screen.contains("Live requests (+2)"), "{screen}");
    for n in 3..=16 {
        assert!(screen.contains(&format!("#7/{n} 0=42")), "{screen}");
    }
}
