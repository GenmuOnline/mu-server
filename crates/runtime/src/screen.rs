mod display;
mod logs;
#[cfg(test)]
mod tests;

use std::io::{self, Write, stderr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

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

pub(crate) fn run(read: &ReadPanel, logs: &LogSink, theme: ConsoleTheme, stopping: &AtomicBool) -> io::Result<()> {
    let mut during_panel = RecentLogs::new(logs.capacity());
    let closed = draw_until_closed(read, logs, theme, stopping, &mut during_panel);
    print_recent(&during_panel);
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
) -> io::Result<()> {
    let _mode = ScreenMode::enter()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(stderr()))?;
    while !stopping.load(Ordering::Acquire) {
        during_panel.extend(logs.take());
        let panel = read();
        terminal.draw(|frame| {
            let recent = logs.recent();
            render(frame, &panel, recent.as_deref().unwrap_or(during_panel), theme);
        })?;
        if close_requested()? {
            break;
        }
    }
    Ok(())
}

fn close_requested() -> io::Result<bool> {
    let started = Instant::now();
    while let Some(remaining) = REFRESH.checked_sub(started.elapsed())
        && event::poll(remaining)?
    {
        if let Event::Key(key) = event::read()?
            && closes_the_panel(key)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn closes_the_panel(key: KeyEvent) -> bool {
    key.kind == KeyEventKind::Press
        && matches!(
            (key.code, key.modifiers),
            (KeyCode::Char('c'), KeyModifiers::CONTROL) | (KeyCode::Char('q'), KeyModifiers::NONE) | (KeyCode::Esc, _)
        )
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
