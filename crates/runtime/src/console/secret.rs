use nu_ansi_term::Style;
use reedline::{Highlighter, StyledText};

/// A line the operator typed that must never reach the log, the history or the screen.
pub struct Secret(String);

impl Secret {
    pub(super) fn new(text: String) -> Self {
        Self(text)
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Secret(..)")
    }
}

/// Shows one `*` for each character typed, so the screen never holds the text.
pub(super) struct Mask;

impl Highlighter for Mask {
    fn highlight(&self, line: &str, _cursor: usize) -> StyledText {
        let mut styled = StyledText::new();
        styled.push((Style::new(), "*".repeat(line.chars().count())));
        styled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_never_printed() {
        let secret = Secret::new("hunter2".to_owned());
        assert!(!format!("{secret:?}").contains("hunter2"));
        assert_eq!(secret.expose(), "hunter2");
    }

    #[test]
    fn the_screen_shows_one_star_for_each_character() {
        let styled = Mask.highlight("hunter2", 0);
        let shown: String = styled.buffer.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(shown, "*******");
    }
}
