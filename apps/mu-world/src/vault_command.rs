const USAGE: &str = "Use /vault N or /wh N.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VaultCommand {
    Select(u16),
    Invalid,
}

pub(crate) fn parse(text: &str) -> Option<VaultCommand> {
    let (verb, arguments) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    if !verb.eq_ignore_ascii_case("/vault") && !verb.eq_ignore_ascii_case("/wh") {
        return None;
    }
    let mut arguments = arguments.split_whitespace();
    match (arguments.next(), arguments.next()) {
        (Some(position), None) => position
            .parse::<u16>()
            .map(VaultCommand::Select)
            .unwrap_or(VaultCommand::Invalid),
        _ => VaultCommand::Invalid,
    }
    .into()
}

pub(crate) const fn usage() -> &'static str {
    USAGE
}

#[cfg(test)]
mod tests {
    use super::{VaultCommand, parse};

    #[test]
    fn recognizes_vault_aliases_and_numbered_positions() {
        assert_eq!(parse("/vault 0"), Some(VaultCommand::Select(0)));
        assert_eq!(parse("/WH 9"), Some(VaultCommand::Select(9)));
        assert_eq!(parse("/move noria"), None);
    }

    #[test]
    fn rejects_missing_extra_and_non_numeric_positions() {
        for text in ["/vault", "/wh 1 2", "/vault 1.5", "/vault -1", "/vault 65536"] {
            assert_eq!(parse(text), Some(VaultCommand::Invalid));
        }
    }
}
