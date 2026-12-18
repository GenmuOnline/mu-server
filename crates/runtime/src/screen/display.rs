use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Paragraph, Wrap};

use crate::ConsoleTheme;

use super::{Panel, RecentLogs};

pub(super) fn render(frame: &mut Frame<'_>, panel: &Panel, logs: &RecentLogs, theme: ConsoleTheme) {
    let area = frame.area();
    let wide = area.width >= 72;
    let compact_details = !wide && fits_two_columns(panel, area.width);
    let summary_height = height(panel.status.len().max(8));
    let details_height = height(panel.details.len().div_ceil(if compact_details { 2 } else { 1 }));
    let rows_height = if wide {
        summary_height.max(details_height)
    } else {
        summary_height.saturating_add(details_height)
    };
    let [title, rows, recent, keys] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(rows_height.min(area.height.saturating_sub(5))),
        Constraint::Min(3),
        Constraint::Length(1),
    ])
    .areas(area);
    let [status, details] = if wide {
        let width = details_width(panel, area.width);
        Layout::horizontal([Constraint::Fill(1), Constraint::Length(width)])
            .spacing(1)
            .areas(rows)
    } else {
        Layout::vertical([Constraint::Length(summary_height), Constraint::Fill(1)]).areas(rows)
    };
    let accent = accent(theme);
    let heading = accent.add_modifier(Modifier::BOLD);
    frame.render_widget(Line::styled(panel.title, heading).centered(), title);
    frame.render_widget(rows_widget(&panel.status).block(section("Status", accent)), status);
    show_details(frame, details, panel, compact_details, accent);
    show_logs(frame, recent, section("Recent logs", accent), logs);
    let keys_hint = Line::from(vec![
        Span::styled("q / Esc / Ctrl+C", heading),
        Span::raw("  Return to console"),
    ]);
    frame.render_widget(keys_hint.centered(), keys);
}

fn fits_two_columns(panel: &Panel, width: u16) -> bool {
    if width < 48 || panel.details.len() < 2 {
        return false;
    }
    let (first, second) = panel.details.split_at(panel.details.len().div_ceil(2));
    row_text(first, " ").width() + row_text(second, " ").width() + 3 <= usize::from(width)
}

fn details_width(panel: &Panel, width: u16) -> u16 {
    let space = usize::from(width - 1);
    let normal = space * 2 / 5;
    let status = row_text(&panel.status, "  ").width() + 2;
    let wanted = row_text(&panel.details, "  ").width() + 2;
    u16::try_from(normal.max(wanted.min(space.saturating_sub(status)))).unwrap_or(width)
}

fn height(rows: usize) -> u16 {
    u16::try_from(rows).unwrap_or(u16::MAX).saturating_add(2)
}

fn show_details(frame: &mut Frame<'_>, area: Rect, panel: &Panel, compact: bool, accent: Style) {
    let visible = usize::from(area.height.saturating_sub(2)) * if compact { 2 } else { 1 };
    let hidden = panel.details.len().saturating_sub(visible);
    let block = match hidden {
        0 => section(panel.details_title, accent),
        count => section(&format!("{} (+{count})", panel.details_title), accent),
    };
    let shown = &panel.details[..visible.min(panel.details.len())];
    if !compact {
        let width = usize::from(block.inner(area).width);
        let mut rows = row_text(shown, "  ");
        for line in &mut rows.lines {
            if line.width() > width {
                *line = clipped(line, width);
            }
        }
        frame.render_widget(Paragraph::new(rows).block(block), area);
        return;
    }
    let (first, second) = shown.split_at(shown.len().div_ceil(2));
    let columns = [first, second].map(|rows| row_text(rows, " "));
    let widths = columns
        .each_ref()
        .map(|text| Constraint::Min(u16::try_from(text.width()).unwrap_or(u16::MAX)));
    let areas: [Rect; 2] = Layout::horizontal(widths).spacing(1).areas(block.inner(area));
    frame.render_widget(block, area);
    for (column, area) in columns.into_iter().zip(areas) {
        frame.render_widget(Paragraph::new(column).wrap(Wrap { trim: true }), area);
    }
}

// Stop before the last incomplete value so a partial count cannot be mistaken for a real one.
fn clipped(line: &Line<'_>, width: usize) -> Line<'static> {
    let text = line.to_string();
    let mut end = 0;
    for (index, _) in text.match_indices(' ') {
        if Span::raw(&text[..index]).width() + 2 > width {
            break;
        }
        end = index;
    }
    Line::from(format!("{} …", text[..end].trim_end_matches([',', ' '])))
}

fn rows_widget<'a>(rows: &'a [(&str, String)]) -> Paragraph<'a> {
    Paragraph::new(row_text(rows, "  ")).wrap(Wrap { trim: true })
}

fn row_text<'a>(rows: &'a [(&str, String)], gap: &str) -> Text<'a> {
    let width = rows.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
    rows.iter()
        .map(|(name, value)| {
            Line::from(vec![
                Span::raw(format!("{name:<width$}{gap}")),
                Span::styled(value, Style::default().add_modifier(Modifier::BOLD)),
            ])
        })
        .collect()
}

fn show_logs(frame: &mut Frame<'_>, area: Rect, block: Block<'_>, logs: &RecentLogs) {
    let visible = usize::from(block.inner(area).height);
    let lines: Vec<_> = logs
        .lines()
        .skip(logs.len().saturating_sub(visible))
        .map(|line| Line::raw(plain(line)))
        .collect();
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn section(title: &str, accent: Style) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .title(Line::styled(format!(" {title} "), accent.add_modifier(Modifier::BOLD)))
}

fn accent(theme: ConsoleTheme) -> Style {
    let color = match theme {
        ConsoleTheme::Jade => Color::Green,
        ConsoleTheme::Violet => Color::Magenta,
        ConsoleTheme::Amber => Color::Yellow,
        ConsoleTheme::Mono => Color::Reset,
    };
    Style::default().fg(color)
}

// The console logger inserts SGR color sequences, which occupy no cells on the panel.
fn plain(line: &str) -> String {
    let mut characters = line.chars().peekable();
    let mut text = String::with_capacity(line.len());
    while let Some(character) = characters.next() {
        if character == '\x1b' && characters.next_if_eq(&'[').is_some() {
            characters.find(|parameter| ('@'..='~').contains(parameter));
        } else if !character.is_control() {
            text.push(character);
        }
    }
    text
}
