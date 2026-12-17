use reedline::{
    EditMode, Emacs, KeyCode, KeyModifiers, PromptEditMode, ReedlineEvent, ReedlineRawEvent, default_emacs_keybindings,
};

use super::NAME;

pub(in crate::console) struct PaletteKeys(Emacs);

impl PaletteKeys {
    pub(in crate::console) fn new() -> Self {
        let mut keys = default_emacs_keybindings();
        let left = move_cursor(ReedlineEvent::Left);
        // A temporary menu reads the live buffer even when the inline hint was painted earlier.
        let right = with_history_fallback(
            vec![
                open_menu(),
                on_menu(
                    ReedlineEvent::MenuRight,
                    ReedlineEvent::UntilFound(vec![ReedlineEvent::MenuAccept, move_cursor(ReedlineEvent::Right)]),
                ),
            ],
            ReedlineEvent::HistoryHintComplete,
        );
        keys.add_binding(KeyModifiers::NONE, KeyCode::Left, left.clone());
        keys.add_binding(KeyModifiers::CONTROL, KeyCode::Char('b'), left);
        keys.add_binding(KeyModifiers::NONE, KeyCode::Right, right.clone());
        keys.add_binding(KeyModifiers::CONTROL, KeyCode::Char('f'), right);
        keys.add_binding(
            KeyModifiers::NONE,
            KeyCode::Tab,
            ReedlineEvent::UntilFound(vec![
                on_menu(ReedlineEvent::MenuPageNext, ReedlineEvent::MenuAccept),
                open_visible_menu(),
            ]),
        );
        Self(Emacs::new(keys))
    }
}

impl EditMode for PaletteKeys {
    fn parse_event(&mut self, event: ReedlineRawEvent) -> ReedlineEvent {
        let event = self.0.parse_event(event);
        match event {
            ReedlineEvent::Edit(_) => with_history_fallback(vec![event.clone(), open_menu_with_text()], event),
            ReedlineEvent::SearchHistory => with_history_fallback(vec![ReedlineEvent::Esc, event.clone()], event),
            ReedlineEvent::Enter => with_history_fallback(
                vec![
                    open_menu(),
                    on_menu(ReedlineEvent::MenuLeft, event.clone()),
                    open_menu_with_text(),
                ],
                event,
            ),
            _ => event,
        }
    }

    fn edit_mode(&self) -> PromptEditMode {
        self.0.edit_mode()
    }
}

fn on_menu(action: ReedlineEvent, event: ReedlineEvent) -> ReedlineEvent {
    // The first event identifies the key to the menu, then MenuNext refreshes it before acceptance.
    ReedlineEvent::Multiple(vec![action, ReedlineEvent::MenuNext, event])
}

fn move_cursor(direction: ReedlineEvent) -> ReedlineEvent {
    ReedlineEvent::Multiple(vec![direction, ReedlineEvent::MenuNext])
}

fn open_menu() -> ReedlineEvent {
    ReedlineEvent::Menu(NAME.to_owned())
}

fn open_visible_menu() -> ReedlineEvent {
    ReedlineEvent::Multiple(vec![open_menu(), ReedlineEvent::MenuNext])
}

fn open_menu_with_text() -> ReedlineEvent {
    // MenuPrevious distinguishes edit-driven refreshes from Tab, which may open an empty catalog.
    ReedlineEvent::Multiple(vec![open_menu(), ReedlineEvent::MenuPrevious, ReedlineEvent::MenuNext])
}

fn with_history_fallback(events: Vec<ReedlineEvent>, fallback: ReedlineEvent) -> ReedlineEvent {
    // Reverse history search ignores grouped events and needs the original key.
    ReedlineEvent::UntilFound(vec![ReedlineEvent::Multiple(events), fallback])
}
