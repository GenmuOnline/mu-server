use std::fs;
use std::path::Path;

use serde::Deserialize;
use storage::CharacterRole;

pub(super) const MOVE_PERMISSION: &str = "player.move";

#[derive(Clone)]
pub(super) struct Roles {
    moderator: bool,
    game_master: bool,
    administrator: bool,
    /// The text these permissions were read from.
    source: String,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RoleFile {
    moderator: Role,
    game_master: Role,
    administrator: Role,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Role {
    inherits: Option<RoleName>,
    may: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
enum RoleName {
    Moderator,
    GameMaster,
    Administrator,
}

impl Roles {
    pub(super) fn load(path: &Path) -> Result<Self, String> {
        let source =
            fs::read_to_string(path).map_err(|error| format!("{}: {error}", content::diagnostic_path(path)))?;
        Self::parse(&source).map_err(|error| format!("{}: {error}", content::diagnostic_path(path)))
    }

    /// The bytes of a permissions file that parses.
    pub(super) fn checked_file(path: &Path) -> Result<Vec<u8>, String> {
        Self::load(path).map(|roles| roles.source.into_bytes())
    }

    pub(super) fn source(&self) -> &str {
        &self.source
    }

    pub(super) fn may_move(&self, role: Option<CharacterRole>) -> bool {
        match role {
            Some(CharacterRole::Moderator) => self.moderator,
            Some(CharacterRole::GameMaster) => self.game_master,
            Some(CharacterRole::Administrator) => self.administrator,
            None => false,
        }
    }

    fn parse(source: &str) -> Result<Self, String> {
        let RoleFile {
            moderator,
            game_master,
            administrator,
        } = toml::from_str(source).map_err(|error| content::diagnostic_toml_in(&error, source))?;

        let moderator = moderator.grants_move(RoleName::Moderator, |_| false)?;
        let game_master = game_master.grants_move(RoleName::GameMaster, |_| moderator)?;
        let administrator = administrator.grants_move(RoleName::Administrator, |parent| match parent {
            RoleName::Moderator => moderator,
            RoleName::GameMaster => game_master,
            RoleName::Administrator => false,
        })?;
        Ok(Self {
            moderator,
            game_master,
            administrator,
            source: source.to_owned(),
        })
    }
}

impl Role {
    fn grants_move(&self, name: RoleName, inherits_move: impl FnOnce(RoleName) -> bool) -> Result<bool, String> {
        if let Some(permission) = self
            .may
            .iter()
            .find(|permission| permission.as_str() != MOVE_PERMISSION)
        {
            return Err(format!("role {name:?} declares unknown permission {permission:?}"));
        }
        if let Some(parent) = self.inherits
            && parent >= name
        {
            return Err(format!(
                "role {name:?} can only inherit from a lower role, got {parent:?}"
            ));
        }
        Ok(!self.may.is_empty() || self.inherits.is_some_and(inherits_move))
    }
}

#[cfg(test)]
mod tests {
    use super::Roles;
    use storage::CharacterRole::{Administrator, GameMaster, Moderator};

    #[test]
    fn only_explicit_permissions_and_configured_inheritance_grant_move() {
        let roles = Roles::parse(
            r#"
[game_master]
may = ["player.move"]
[administrator]
inherits = "game_master"
"#,
        )
        .unwrap();

        assert!(!roles.may_move(None));
        assert!(!roles.may_move(Some(Moderator)));
        assert!(roles.may_move(Some(GameMaster)));
        assert!(roles.may_move(Some(Administrator)));
        assert!(!Roles::parse("").unwrap().may_move(Some(Administrator)));
    }

    fn rejected_role_file(case: &str, text: &str) -> (String, String) {
        let directory = std::env::temp_dir().join(format!("mu-world-roles-{}-{case}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("moderator's.toml");
        std::fs::write(&path, text).unwrap();
        let result = Roles::load(&path);
        std::fs::remove_dir_all(&directory).unwrap();
        let error = result.err().expect("invalid role file");
        (content::diagnostic_path(&path), error)
    }

    #[test]
    fn a_role_parse_error_reports_the_location_and_escaped_key() {
        let text = "[moderator]\n\"bad\\u001B[31m\u{202e}\u{200b}\\u3164\\\\n\" = 1 # role-source-only";
        let (file, error) = rejected_role_file("unknown", text);
        let key = r"bad\u{1b}[31m\u{202e}\u{200b}\u{3164}\\n";
        assert!(error.contains(r"moderator\'s.toml: "), "{error:?}");
        assert_eq!(
            error,
            format!(
                "{file}: TOML parse error at line 2, column 1: unknown field `{key}`, \
                 expected `inherits` or `may` in `moderator`"
            )
        );
        assert!(
            !error.contains(char::is_control) && !error.contains(['\u{202e}', '\u{200b}', '\u{3164}']),
            "{error:?}"
        );
    }

    #[test]
    fn a_duplicate_role_key_identifies_only_the_rejected_segment() {
        let (file, error) = rejected_role_file("duplicate", "[moderator]\nmay = []\nmay = [] # role-source-only");
        assert_eq!(
            error,
            format!("{file}: TOML parse error at line 3, column 1: duplicate key `may`")
        );
    }

    #[test]
    fn an_unlocated_role_error_keeps_the_file_and_reason() {
        let key = ["level"; 81].join(".");
        let text = format!("[moderator]\nmay = []\n[administrator]\n{key} = 1");
        let (file, error) = rejected_role_file("deep", &text);
        assert_eq!(error, format!("{file}: recursion limit"));
    }

    #[test]
    fn invalid_role_configuration_is_rejected() {
        for source in [
            "[moderator]\nmay = ['player.mvoe']",
            "[game_master]\ninherits = 'game_master'",
            "[moderator]\ninherits = 'administrator'",
            "[administrator]\ninherits = 'unknown'",
            "[administrator]\npermissions = ['player.move']",
            "[player]\nmay = ['player.move']",
        ] {
            assert!(Roles::parse(source).is_err(), "accepted {source}");
        }
    }
}
