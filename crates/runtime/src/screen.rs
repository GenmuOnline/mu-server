mod display;
mod logs;
#[cfg(test)]
mod tests;

use std::io::{self, Write, stderr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossterm::cursor::Show;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode};
use ratatui::{Terminal, backend::CrosstermBackend};

use crate::{ConsoleTheme, LogSink};

use display::render;
pub(crate) use logs::RecentLogs;

const REFRESH: Duration = Duration::from_millis(100);

/// What the operator sees, supplied by the program that owns the console.
#[derive(Debug)]
pub struct Panel {
    pub title: &'static str,
    pub status: Vec<(&'static str, String)>,
    pub details_title: &'static str,
    pub details: Vec<(&'static str, String)>,
}

pub(crate) type ReadPanel = Box<dyn Fn() -> Panel + Send>;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PanelExit {
    Close,
    Shutdown,
}

pub(crate) fn run(
    read: &ReadPanel,
    logs: &LogSink,
    theme: ConsoleTheme,
    stopping: &AtomicBool,
) -> io::Result<PanelExit> {
    let mut during_panel = RecentLogs::new(logs.capacity());
    let closed = draw_until_closed(read, logs, theme, stopping, &mut during_panel);
    if !stopping.load(Ordering::Acquire) && !matches!(closed, Ok(PanelExit::Shutdown)) {
        print_recent(&during_panel);
    }
    closed
}

fn print_recent(logs: &RecentLogs) {
    let mut terminal = stderr().lock();
    for line in logs.lines() {
        if writeln!(terminal, "{line}").is_err() {
            break;
        }
    }
}

fn draw_until_closed(
    read: &ReadPanel,
    logs: &LogSink,
    theme: ConsoleTheme,
    stopping: &AtomicBool,
    during_panel: &mut RecentLogs,
) -> io::Result<PanelExit> {
    let _mode = ScreenMode::enter()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(stderr()))?;
    while !stopping.load(Ordering::Acquire) {
        during_panel.extend(logs.take());
        let recent = logs.recent();
        let panel = read();
        terminal.draw(|frame| render(frame, &panel, &recent, theme))?;
        if let Some(action) = next_action()? {
            return Ok(action);
        }
    }
    Ok(PanelExit::Close)
}

fn next_action() -> io::Result<Option<PanelExit>> {
    if event::poll(REFRESH)?
        && let Event::Key(key) = event::read()?
    {
        return Ok(key_action(key));
    }
    Ok(None)
}

fn key_action(key: KeyEvent) -> Option<PanelExit> {
    if key.kind != KeyEventKind::Press {
        return None;
    }
    match (key.code, key.modifiers) {
        (KeyCode::Char('c'), KeyModifiers::CONTROL) => Some(PanelExit::Shutdown),
        (KeyCode::Char('q'), KeyModifiers::NONE) | (KeyCode::Esc, _) => Some(PanelExit::Close),
        _ => None,
    }
}

struct ScreenMode;

impl ScreenMode {
    fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        let mode = Self;
        execute!(stderr(), EnterAlternateScreen)?;
        Ok(mode)
    }
}

impl Drop for ScreenMode {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(stderr(), LeaveAlternateScreen, Show);
    }
}
