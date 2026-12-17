mod display;
mod keys;
pub(super) mod search;

use reedline::{Completer, Editor, Menu, MenuEvent, MenuSettings, Painter, Suggestion, UndoBehavior};

use super::{CommandSpec, ConsoleTheme};
use search::{Search, search};

pub(super) use keys::PaletteKeys;

const NAME: &str = "command_palette";

#[derive(Clone, Copy, Default)]
enum Acceptance {
    #[default]
    Enter,
    Tab,
    Right {
        keep_open: bool,
    },
}

pub(super) struct Palette {
    commands: &'static [CommandSpec],
    theme: ConsoleTheme,
    settings: MenuSettings,
    search: Search,
    width: u16,
    rows: u16,
    active: bool,
    opening: bool,
    selected: usize,
    acceptance: Acceptance,
    accept_value: [Suggestion; 1],
    can_accept: bool,
    missing: Option<&'static str>,
    right_prefix: Option<&'static str>,
}

impl Palette {
    pub(super) fn new(commands: &'static [CommandSpec], theme: ConsoleTheme, indicator: &str) -> Self {
        Self {
            commands,
            theme,
            settings: MenuSettings::default().with_name(NAME).with_marker(indicator),
            search: search(commands, "", 0),
            width: 0,
            rows: 0,
            active: false,
            opening: false,
            selected: 0,
            acceptance: Acceptance::default(),
            accept_value: [Suggestion::default()],
            can_accept: false,
            missing: None,
            right_prefix: None,
        }
    }

    fn refresh(&mut self, editor: &Editor) {
        let line = editor.get_buffer();
        let cursor = editor.line_buffer().insertion_point();
        let search = search(self.commands, line, cursor);
        if self.search.replace != search.replace || self.search.choices != search.choices {
            self.selected = 0;
        }
        self.missing = search
            .exact
            .filter(|_| search.missing)
            .and_then(|command| missing_argument(command, line));
        self.right_prefix = if cursor == line.len() {
            let typed = line.trim_start().to_ascii_lowercase();
            search.choices.iter().find_map(|command| {
                strip_prefix(command.name, &typed)?;
                command.name.get(..typed.len()).filter(|prefix| !prefix.is_empty())
            })
        } else {
            None
        };
        self.search = search;
        self.can_accept = match self.acceptance {
            Acceptance::Enter => {
                self.search.missing
                    || (self.search.exact.is_none() && !line.trim().is_empty() && !self.search.choices.is_empty())
            }
            Acceptance::Tab => !self.search.choices.is_empty(),
            Acceptance::Right { .. } => self.right_completion().is_some(),
        };
        self.active &= match self.acceptance {
            Acceptance::Right { keep_open: false } => self.can_accept,
            _ => !self.search.choices.is_empty(),
        };
    }

    fn right_completion(&self) -> Option<&'static str> {
        let name = self.search.choices.get(self.selected)?.name;
        strip_prefix(name, self.right_prefix?)?;
        Some(name)
    }

    fn move_selection(&mut self, forward: bool) {
        let count = self.search.choices.len().max(1);
        let offset = if forward { 1 } else { count - 1 };
        self.selected = (self.selected + offset) % count;
    }

    fn render(&self, width: u16, rows: u16, theme: ConsoleTheme) -> String {
        let options = display::Options {
            theme,
            right_completion: self.right_completion(),
        };
        if rows == 1
            && let Some(argument) = self.missing
            && let Some(command) = self.search.choices.get(self.selected)
        {
            return display::selection_notice(command, width, theme, argument);
        }
        if rows < 2 {
            return display::render(&self.search.choices, self.selected, width, rows, options);
        }
        if let Some(argument) = self.missing {
            let status: String = format!("  Missing {argument}")
                .chars()
                .take(usize::from(width))
                .collect();
            let menu = display::render(&self.search.choices, self.selected, width, rows - 1, options);
            return format!("{menu}\r\n{status}");
        }
        display::render(&self.search.choices, self.selected, width, rows, options)
    }
}

pub(super) fn prefix(commands: &[CommandSpec], line: &str) -> Option<&'static str> {
    let query = line.trim_start();
    if query.is_empty() {
        return None;
    }
    let lower = query.to_ascii_lowercase();
    commands.iter().find_map(|command| strip_prefix(command.name, &lower))
}

fn suffix(command: Option<&&CommandSpec>, line: &str) -> Option<&'static str> {
    let typed = line.trim_start().to_ascii_lowercase();
    if typed.is_empty() {
        return None;
    }
    strip_prefix(command?.name, &typed)
}

fn strip_prefix(name: &'static str, typed: &str) -> Option<&'static str> {
    name.strip_prefix(typed).filter(|suffix| !suffix.is_empty())
}

fn missing_argument(command: &CommandSpec, line: &str) -> Option<&'static str> {
    let argument_count = line
        .split_whitespace()
        .count()
        .saturating_sub(command.name.split_whitespace().count());
    command
        .arguments
        .split_whitespace()
        .skip(argument_count)
        .find(|argument| argument.starts_with('<'))
}

impl Menu for Palette {
    fn settings(&self) -> &MenuSettings {
        &self.settings
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    fn is_visible(&self) -> bool {
        self.active && !self.search.choices.is_empty()
    }

    fn on_activate(&mut self) {
        self.acceptance = Acceptance::Enter;
        self.opening = true;
    }

    fn clear_input(&mut self) {
        self.selected = 0;
        self.acceptance = Acceptance::default();
    }

    fn menu_event(&mut self, event: MenuEvent) {
        self.handle_menu_event(&event);
        match event {
            MenuEvent::MoveUp | MenuEvent::PreviousElement => self.move_selection(false),
            MenuEvent::MoveDown => self.move_selection(true),
            MenuEvent::MoveLeft => self.acceptance = Acceptance::Enter,
            MenuEvent::MoveRight => {
                self.acceptance = Acceptance::Right {
                    keep_open: !self.opening,
                };
            }
            MenuEvent::NextElement => self.opening = false,
            MenuEvent::NextPage => self.acceptance = Acceptance::Tab,
            _ => {}
        }
    }

    fn can_quick_complete(&self) -> bool {
        false
    }

    fn can_partially_complete(
        &mut self,
        _values_updated: bool,
        editor: &mut Editor,
        _completer: &mut dyn Completer,
    ) -> bool {
        // MenuNext refreshes from Reedline's live buffer even between repaints.
        self.refresh(editor);
        false
    }

    fn update_values(&mut self, editor: &mut Editor, _completer: &mut dyn Completer) {
        self.refresh(editor);
    }

    fn reset_position(&mut self) {
        self.selected = 0;
    }

    fn update_working_details(&mut self, editor: &mut Editor, completer: &mut dyn Completer, painter: &Painter) {
        self.width = painter.screen_width();
        self.rows = painter.screen_height().saturating_sub(1);
        self.update_values(editor, completer);
    }

    fn replace_in_buffer(&self, editor: &mut Editor) {
        let replace = self.search.replace.clone();
        let (span, text, append_space) = match self.acceptance {
            Acceptance::Right { .. } => {
                let line = editor.get_buffer();
                let Some(suffix) = suffix(self.search.choices.get(self.selected), line) else {
                    return;
                };
                (line.len()..line.len(), suffix, false)
            }
            Acceptance::Enter if self.search.exact.is_some() => return,
            Acceptance::Tab
                if self
                    .search
                    .exact
                    .is_some_and(|exact| Some(&exact) == self.search.choices.get(self.selected)) =>
            {
                return;
            }
            _ => {
                let Some(command) = self.search.choices.get(self.selected) else {
                    return;
                };
                let append_space =
                    replace.end == editor.get_buffer().len() && missing_argument(command, command.name).is_some();
                (replace, command.name, append_space)
            }
        };
        let cursor = span.start + text.len();
        editor.edit_buffer(
            |buffer| {
                buffer.clear_selection();
                buffer.replace_range(span, text);
                buffer.set_insertion_point(cursor);
                if append_space {
                    buffer.insert_char(' ');
                }
            },
            UndoBehavior::CreateUndoPoint,
        );
    }

    fn menu_required_lines(&self, width: u16) -> u16 {
        let rows = self.render(width, self.rows, ConsoleTheme::Mono).lines().count();
        u16::try_from(rows).unwrap_or(self.rows)
    }

    fn menu_string(&self, available_lines: u16, use_ansi_coloring: bool) -> String {
        let theme = if use_ansi_coloring {
            self.theme
        } else {
            ConsoleTheme::Mono
        };
        self.render(self.width, available_lines.min(self.rows), theme)
    }

    fn min_rows(&self) -> u16 {
        self.rows.min(1)
    }

    fn get_values(&self) -> &[Suggestion] {
        // Reedline uses this slice to decide whether Enter is consumed by the menu.
        if self.can_accept { &self.accept_value } else { &[] }
    }
}

#[cfg(test)]
mod tests {
    use reedline::{Editor, UndoBehavior};

    use super::*;

    const COMMANDS: &[CommandSpec] = &[
        CommandSpec {
            name: "account ban",
            arguments: "<account> [days]",
            summary: "Omit days to ban until lifted.",
            example: "account ban Nora 7",
        },
        CommandSpec {
            name: "status",
            arguments: "",
            summary: "Show status.",
            example: "status",
        },
        CommandSpec {
            name: "shutdown",
            arguments: "[seconds]",
            summary: "Stop immediately if seconds are omitted.",
            example: "shutdown 30",
        },
    ];

    fn entered(line: &str, cursor: usize) -> Editor {
        let mut editor = Editor::default();
        editor.edit_buffer(
            |buffer| {
                buffer.set_buffer(line.to_owned());
                buffer.set_insertion_point(cursor);
            },
            UndoBehavior::CreateUndoPoint,
        );
        editor
    }

    #[test]
    fn accepting_an_action_only_inserts_its_path() {
        let mut palette = Palette::new(COMMANDS, ConsoleTheme::Mono, "");
        let mut editor = entered("ban", 3);
        palette.refresh(&editor);
        palette.replace_in_buffer(&mut editor);
        assert_eq!(editor.get_buffer(), "account ban ");
    }

    #[test]
    fn tab_inside_a_command_keeps_the_argument() {
        let mut palette = Palette::new(COMMANDS, ConsoleTheme::Mono, "");
        let mut editor = entered("account bx MiXeD", 9);
        palette.menu_event(MenuEvent::NextPage);
        palette.refresh(&editor);
        palette.replace_in_buffer(&mut editor);
        assert_eq!(editor.get_buffer(), "account ban MiXeD");
    }

    #[test]
    fn down_then_enter_completes_the_second_match() {
        let mut palette = Palette::new(COMMANDS, ConsoleTheme::Mono, "");
        let mut editor = entered("s", 1);
        palette.refresh(&editor);
        palette.menu_event(MenuEvent::MoveDown);
        palette.replace_in_buffer(&mut editor);
        assert_eq!(editor.get_buffer(), "shutdown");
    }

    #[test]
    fn right_appends_the_prefix_suffix_without_rewriting_typed_case() {
        let mut palette = Palette::new(COMMANDS, ConsoleTheme::Mono, "");
        let mut editor = entered("ACCounT B", 9);
        palette.menu_event(MenuEvent::MoveRight);
        palette.refresh(&editor);
        palette.replace_in_buffer(&mut editor);
        assert_eq!(editor.get_buffer(), "ACCounT Ban");
    }

    #[test]
    fn right_completes_the_selected_prefix() {
        let mut palette = Palette::new(COMMANDS, ConsoleTheme::Mono, "");
        let mut editor = entered("s", 1);
        palette.refresh(&editor);
        palette.menu_event(MenuEvent::MoveDown);
        palette.menu_event(MenuEvent::MoveRight);
        palette.refresh(&editor);
        palette.replace_in_buffer(&mut editor);
        assert_eq!(editor.get_buffer(), "shutdown");
    }

    #[test]
    fn the_keys_bar_shows_the_selected_right_arrow_completion() {
        let mut palette = Palette::new(COMMANDS, ConsoleTheme::Mono, "");
        palette.refresh(&entered("s", 1));
        palette.menu_event(MenuEvent::MoveDown);
        let menu = palette.render(80, 8, ConsoleTheme::Mono);
        assert!(menu.lines().last().unwrap().ends_with("→  shutdown"));
        assert!(menu.contains("Example shutdown 30"));
        assert!(!palette.render(36, 8, ConsoleTheme::Mono).contains("→  "));
    }

    #[test]
    fn the_keys_bar_omits_right_arrow_when_it_cannot_complete() {
        let mut palette = Palette::new(COMMANDS, ConsoleTheme::Mono, "");
        for (line, cursor) in [("ban", 3), ("status", 3), ("status", 6), ("", 0)] {
            palette.refresh(&entered(line, cursor));
            assert!(!palette.render(80, 8, ConsoleTheme::Mono).contains("→  "), "{line}");
        }
    }

    #[test]
    fn tab_leaves_space_to_type_a_required_argument() {
        let mut palette = Palette::new(COMMANDS, ConsoleTheme::Mono, "");
        let mut editor = entered("account b", 9);
        palette.menu_event(MenuEvent::NextPage);
        palette.refresh(&editor);
        palette.replace_in_buffer(&mut editor);
        assert_eq!(editor.get_buffer(), "account ban ");
    }

    #[test]
    fn a_missing_argument_is_named_below_the_selection() {
        let mut palette = Palette::new(COMMANDS, ConsoleTheme::Mono, "");
        let editor = entered("account ban", 11);
        palette.refresh(&editor);
        assert!(palette.render(60, 6, ConsoleTheme::Mono).contains("Missing <account>"));
    }

    #[test]
    fn one_menu_row_shows_the_missing_argument_beside_the_selection() {
        let mut palette = Palette::new(COMMANDS, ConsoleTheme::Mono, "");
        palette.refresh(&entered("account ban", 11));
        let menu = palette.render(80, 1, ConsoleTheme::Mono);
        assert_eq!(menu.lines().count(), 1);
        assert!(menu.contains("› account ban"));
        assert!(menu.contains("Missing <account>"));
        assert!(menu.chars().count() <= 80);
    }

    #[test]
    fn enter_keeps_an_incomplete_exact_command_in_the_editor() {
        let mut palette = Palette::new(COMMANDS, ConsoleTheme::Mono, "");
        let mut editor = entered("ACCOUNT ban", 11);
        palette.refresh(&editor);
        assert!(!palette.get_values().is_empty());
        palette.replace_in_buffer(&mut editor);
        assert_eq!(editor.get_buffer(), "ACCOUNT ban");
    }

    #[test]
    fn enter_yields_the_original_line_once_required_arguments_are_present() {
        let mut palette = Palette::new(COMMANDS, ConsoleTheme::Mono, "");
        let editor = entered("ACCOUNT ban MiXeD ", 18);
        palette.refresh(&editor);
        assert!(palette.get_values().is_empty());
    }
}
