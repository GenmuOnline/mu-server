use std::fs;
use std::path::Path;

use serde::Deserialize;
use storage::AccountRole;

pub(super) const MOVE_PERMISSION: &str = "player.move";

pub(super) struct Roles {
    moderator: bool,
    game_master: bool,
    administrator: bool,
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

    pub(super) fn may_move(&self, grants: &[AccountRole]) -> bool {
        grants.iter().any(|grant| match grant {
            AccountRole::Moderator => self.moderator,
            AccountRole::GameMaster => self.game_master,
            AccountRole::Administrator => self.administrator,
        })
    }

    fn parse(source: &str) -> Result<Self, String> {
        let RoleFile {
            moderator,
            game_master,
            administrator,
        } = toml::from_str(source).map_err(|error| content::diagnostic_toml(&error))?;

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
    use storage::AccountRole::{Administrator, GameMaster, Moderator};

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

        assert!(!roles.may_move(&[]));
        assert!(!roles.may_move(&[Moderator]));
        assert!(roles.may_move(&[Moderator, GameMaster]));
        assert!(roles.may_move(&[Administrator]));
        assert!(!Roles::parse("").unwrap().may_move(&[Administrator]));
    }

    #[test]
    fn a_role_parse_error_reports_the_location_and_escaped_key() {
        let text = "[moderator]\n\"bad\\u001B[31m\u{202e}\u{200b}\\u3164\\\\n\" = 1";
        let error = Roles::parse(text).err().expect("unknown role key");
        let key = r"bad\u{1b}[31m\u{202e}\u{200b}\u{3164}\\n";
        assert!(
            error.starts_with(&format!("TOML parse error at line 2, column 1: unknown field `{key}`")),
            "{error:?}"
        );
        assert!(
            !error.contains(char::is_control) && !error.contains(['\u{202e}', '\u{200b}', '\u{3164}']),
            "{error:?}"
        );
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
