use nu_ansi_term::{Color, Style};

use crate::console::{CommandSpec, ConsoleTheme};

const SIDE_BY_SIDE_WIDTH: usize = 56;
const CHOICE_ROWS: usize = 5;
const MENU_ROWS: usize = 10;
const DIVIDER: &str = " │ ";
const HINTS: &str = "  ↑ ↓  Select     Tab  Complete     Esc  Close";

pub(super) struct Options {
    pub theme: ConsoleTheme,
    pub right_completion: Option<&'static str>,
}

pub(super) fn render(choices: &[&CommandSpec], selected: usize, width: u16, rows: u16, options: Options) -> String {
    let width = usize::from(width);
    let rows = usize::from(rows).min(MENU_ROWS);
    if choices.is_empty() || width == 0 || rows == 0 {
        return String::new();
    }

    let selected = selected.min(choices.len() - 1);
    let side_by_side = width >= SIDE_BY_SIDE_WIDTH;
    let list_width = if side_by_side { (width * 2 / 5).min(28) } else { width };
    let list_rows = if side_by_side || rows == 1 { rows } else { rows - 1 };
    let list_rows = choices.len().min(list_rows).min(CHOICE_ROWS);
    let first = (selected + 1).saturating_sub(list_rows);
    let colors = appearance(options.theme);
    let list = choices[first..first + list_rows]
        .iter()
        .enumerate()
        .map(|(index, command)| {
            let active = index + first == selected;
            let label = choice_label(command.name, active, list_width);
            (label, active)
        });
    let required_rows = if side_by_side { list_rows } else { list_rows + 2 };
    let hints = usize::from(width >= 11 && rows > 3 && rows > required_rows);
    let description_width = if side_by_side {
        width - list_width - DIVIDER.chars().count()
    } else {
        width
    };
    let description = details(choices[selected], description_width);
    let menu_rows = rows - hints;
    let mut output = if side_by_side {
        columns(list, &description, list_width, menu_rows, colors)
    } else {
        list.map(|(label, active)| paint(&label, active.then_some(colors.accent).flatten()))
            .chain(
                description
                    .into_iter()
                    .map(|(line, primary)| paint(&line, colors.detail(primary))),
            )
            .take(menu_rows)
            .collect()
    };
    if hints > 0 {
        output.push(paint(&key_hints(width, options.right_completion), colors.muted));
    }
    output.join("\r\n")
}

fn key_hints(width: usize, right_completion: Option<&str>) -> String {
    let hint = match width {
        0..=23 => "↑↓  Tab  Esc",
        24..=35 => "↑↓ Select  Tab  Esc Close",
        36..=44 => "↑↓ Select  Tab Complete  Esc Close",
        _ => HINTS,
    };
    let mut hint = clipped(hint, width);
    if let Some(command) = right_completion {
        let right = format!("     →  {command}");
        if hint.chars().count() + right.chars().count() <= width {
            hint.push_str(&right);
        }
    }
    hint
}

pub(super) fn selection_notice(command: &CommandSpec, width: u16, theme: ConsoleTheme, argument: &str) -> String {
    let width = usize::from(width);
    let label = choice_label(command.name, true, width);
    let notice = format!("{DIVIDER}Missing {argument}");
    let mut output = paint(&label, appearance(theme).accent);
    if label.chars().count() + notice.chars().count() <= width {
        output.push_str(&notice);
    }
    output
}

fn columns(
    mut list: impl Iterator<Item = (String, bool)>,
    description: &[(String, bool)],
    left_width: usize,
    rows: usize,
    colors: Appearance,
) -> Vec<String> {
    (0..rows)
        .map_while(|row| {
            let left = list.next();
            let right = description.get(row);
            if left.is_none() && right.is_none() {
                return None;
            }
            let (label, active) = left.unwrap_or_default();
            let padding = " ".repeat(left_width.saturating_sub(label.chars().count()));
            let label = paint(&label, active.then_some(colors.accent).flatten());
            let detail = right.map_or_else(String::new, |(text, primary)| paint(text, colors.detail(*primary)));
            let divider = paint(DIVIDER, colors.muted);
            Some(format!("{label}{padding}{divider}{detail}").trim_end().to_owned())
        })
        .collect()
}

fn choice_label(name: &str, active: bool, width: usize) -> String {
    let marker = match (active, width) {
        (true, 1..=3) => "› ",
        (true, _) => "  › ",
        (false, _) => "    ",
    };
    clipped(&format!("{marker}{name}"), width)
}

fn details(command: &CommandSpec, width: usize) -> Vec<(String, bool)> {
    let usage = wrap(&command.usage(), width);
    let summary = wrap(command.summary, width);
    let example = (!command.example.is_empty()).then(|| wrap(&format!("Example  {}", command.example), width));
    usage
        .into_iter()
        .map(|line| (line, true))
        .chain(summary.into_iter().map(|line| (line, false)))
        .chain(example.into_iter().flatten().map(|line| (line, false)))
        .collect()
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&clipped(word, width));
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn clipped(text: &str, width: usize) -> String {
    text.chars().take(width).collect::<String>().trim_end().to_owned()
}

#[derive(Clone, Copy)]
struct Appearance {
    accent: Option<Style>,
    muted: Option<Style>,
}

impl Appearance {
    fn detail(self, primary: bool) -> Option<Style> {
        if primary { self.accent } else { None }
    }
}

fn appearance(theme: ConsoleTheme) -> Appearance {
    let accent = match theme {
        ConsoleTheme::Jade => Color::Cyan,
        ConsoleTheme::Violet => Color::Magenta,
        ConsoleTheme::Amber => Color::Yellow,
        ConsoleTheme::Mono => {
            return Appearance {
                accent: None,
                muted: None,
            };
        }
    };
    Appearance {
        accent: Some(accent.bold()),
        muted: Some(Color::DarkGray.normal()),
    }
}

fn paint(text: &str, style: Option<Style>) -> String {
    style.map_or_else(|| text.to_owned(), |style| style.paint(text).to_string())
}

#[cfg(test)]
mod tests {
    use super::Options;
    use crate::console::{CommandSpec, ConsoleTheme};

    const BAN: CommandSpec = CommandSpec {
        name: "account ban",
        arguments: "<account> [days]",
        summary: "Omit days to ban until lifted.",
        example: "account ban Nora 7",
    };
    const SHUTDOWN: CommandSpec = CommandSpec {
        name: "shutdown",
        arguments: "[seconds]",
        summary: "Omit seconds to stop immediately.",
        example: "shutdown 30",
    };
    const PASSWORD: CommandSpec = CommandSpec {
        name: "account password",
        arguments: "<account>",
        summary: "Change an account password. The new password is prompted for privately.",
        example: "account password Nora",
    };

    fn render(choices: &[&CommandSpec], selected: usize, width: u16, rows: u16, theme: ConsoleTheme) -> String {
        super::render(
            choices,
            selected,
            width,
            rows,
            Options {
                theme,
                right_completion: None,
            },
        )
    }

    #[test]
    fn wide_windows_show_help_beside_the_selected_command() {
        let output = render(&[&BAN, &SHUTDOWN], 0, 80, 8, ConsoleTheme::Mono);
        assert!(output.lines().next().unwrap().contains("account ban <account> [days]"));
        assert!(output.contains(BAN.summary));
        assert!(output.contains(BAN.example));
        assert!(output.contains("Tab  Complete"));
    }

    #[test]
    fn narrow_windows_put_help_below_the_commands() {
        let output = render(&[&BAN, &SHUTDOWN], 0, 34, 8, ConsoleTheme::Mono);
        let mut lines = output.lines();
        assert_eq!(lines.next(), Some("  › account ban"));
        assert_eq!(lines.next(), Some("    shutdown"));
        assert!(lines.next().unwrap().contains("account ban <account> [days]"));
    }

    #[test]
    fn selection_is_visible_without_color_in_one_row() {
        let output = render(&[&BAN, &SHUTDOWN], 1, 12, 1, ConsoleTheme::Mono);
        assert_eq!(output, "  › shutdown");
    }

    #[test]
    fn help_wraps_without_losing_argument_markers() {
        let output = render(&[&BAN], 0, 20, 7, ConsoleTheme::Mono);
        assert!(output.contains("account ban\r\n<account> [days]"));
        assert!(output.lines().all(|line| line.chars().count() <= 20));
    }

    #[test]
    fn tall_narrow_windows_show_the_complete_summary_and_example() {
        let output = render(&[&PASSWORD], 0, 23, 23, ConsoleTheme::Mono);
        let text = output.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(text.contains(PASSWORD.summary));
        assert!(text.contains(PASSWORD.example));
        assert!(output.lines().all(|line| line.chars().count() <= 23));
    }

    #[test]
    fn a_short_wide_window_does_not_cut_off_the_selected_choice() {
        let choices = [&PASSWORD, &SHUTDOWN, &PASSWORD, &SHUTDOWN, &BAN];
        let output = render(&choices, 4, 80, 4, ConsoleTheme::Mono);
        assert!(output.contains("› account ban"));
        assert!(output.lines().count() <= 4);
    }

    #[test]
    fn zero_area_has_no_menu_and_tiny_area_shows_the_marker() {
        assert_eq!(render(&[&BAN], 0, 0, 1, ConsoleTheme::Mono), "");
        assert_eq!(render(&[&BAN], 0, 1, 1, ConsoleTheme::Mono), "›");
    }
}
