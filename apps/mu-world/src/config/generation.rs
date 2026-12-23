use std::path::{Path, PathBuf};

use content::{Generation, ServerContent, diagnostic_path};
use protocol::profiles::custom_1_02_09::{MAX_CHARACTER_NAME_BYTES, MAX_CHARACTER_SLOTS, NAME};

use super::Config;
use crate::profile::items::{ItemWireError, creation_equipment};

type Loader = fn(&Path, &str, Option<&Path>, Option<&Path>) -> Result<ServerContent, content::ContentError>;

#[derive(Debug, thiserror::Error)]
pub enum GenerationError {
    #[error(transparent)]
    Content(#[from] content::ContentError),
    #[error(
        "{prefix}world.game_profile: {source}",
        prefix = .config_file.as_ref().map(|path| format!("{}: ", diagnostic_path(path))).unwrap_or_default()
    )]
    MissingProfile {
        config_file: Option<PathBuf>,
        source: content::ContentError,
    },
    #[error("{}: {problem}", diagnostic_path(.path))]
    Incompatible { path: PathBuf, problem: ProfileProblem },
}

#[derive(Debug, thiserror::Error)]
pub enum ProfileProblem {
    #[error("world.required_vip {0:?} is absent from the effective VIP catalog")]
    RequiredVip(String),
    #[error("protocol {0:?} does not match {NAME}")]
    Protocol(String),
    #[error("per_account is {0}, but {NAME} has only {MAX_CHARACTER_SLOTS} character slots")]
    CharacterSlots(u8),
    #[error(
        "name_pattern {pattern:?} must match a whole name encodable in at most {MAX_CHARACTER_NAME_BYTES} bytes in {encoding}"
    )]
    CharacterNames {
        pattern: String,
        encoding: protocol::TextEncoding,
    },
    #[error("class {0:?} has no class number in {NAME}")]
    Class(String),
    #[error("the game profile has no [{0}] table")]
    AttackRules(&'static str),
    #[error("class {0:?} has no [class.combat] table")]
    Combat(String),
    #[error(
        "class {class:?} has invalid starting equipment{settings}: {reason}",
        settings = .settings.as_ref().map(|path| format!(" with world settings {}", diagnostic_path(path))).unwrap_or_default()
    )]
    Starter {
        class: String,
        settings: Option<PathBuf>,
        reason: ItemWireError,
    },
}

impl Config {
    pub fn load_generation(&self) -> Result<Generation, GenerationError> {
        self.load_with(content::load_for_world)
    }

    /// The server's start: monsters and spawns come from the database, not from the files.
    pub fn load_database_generation(&self) -> Result<Generation, GenerationError> {
        self.load_with(content::load_for_database)
    }

    fn load_with(&self, load: Loader) -> Result<Generation, GenerationError> {
        let path = &self.world.generation;
        let ServerContent {
            mut generation,
            muna: _,
        } = load(
            path,
            &self.world.game_profile,
            self.world.content_settings.as_deref(),
            self.world.vip_profile.as_deref(),
        )
        .map_err(|source| {
            if source.is_missing_game_profile() {
                GenerationError::MissingProfile {
                    config_file: self.config_file.clone(),
                    source,
                }
            } else {
                GenerationError::from(source)
            }
        })?;
        if generation.protocol == "webzen-1.02i" {
            generation.protocol = NAME.to_owned();
        }
        if let Some(required) = &self.world.required_vip
            && generation.vip.package(required).is_none()
        {
            return Err(GenerationError::Incompatible {
                path: path.join("generation.toml"),
                problem: ProfileProblem::RequiredVip(required.clone()),
            });
        }
        self.check_generation(&generation, path)?;
        check_combat_data(&generation, path)?;
        check_attack_rules(&generation, path)?;
        Ok(generation)
    }

    fn check_generation(&self, generation: &Generation, path: &Path) -> Result<(), GenerationError> {
        let invalid = |file: &str, problem| GenerationError::Incompatible {
            path: path.join(file),
            problem,
        };
        if generation.protocol != NAME {
            return Err(invalid(
                "generation.toml",
                ProfileProblem::Protocol(generation.protocol.clone()),
            ));
        }
        let rules = &generation.characters;
        if usize::from(rules.per_account) > MAX_CHARACTER_SLOTS {
            return Err(invalid(
                "content/characters.toml",
                ProfileProblem::CharacterSlots(rules.per_account),
            ));
        }
        let encoding = self.client.text_encoding;
        if !crate::name_pattern::fits(&rules.name_pattern, encoding, MAX_CHARACTER_NAME_BYTES) {
            return Err(invalid(
                "content/characters.toml",
                ProfileProblem::CharacterNames {
                    pattern: rules.name_pattern.clone(),
                    encoding,
                },
            ));
        }
        if let Some(class) = generation
            .classes
            .iter()
            .find(|class| crate::profile::class_byte(&class.key).is_none())
        {
            return Err(invalid(
                "content/classes.toml",
                ProfileProblem::Class(class.key.0.clone()),
            ));
        }
        for class in &generation.classes {
            let items = class.starter_items.iter().map(|(&slot, item)| (slot, item));
            let equipment = crate::character_inventory::equipment(generation.items(), items);
            equipment
                .map_err(ItemWireError::from)
                .and_then(|pieces| creation_equipment(&pieces))
                .map_err(|reason| {
                    invalid(
                        "content/classes.toml",
                        ProfileProblem::Starter {
                            class: class.key.0.clone(),
                            settings: self.world.content_settings.clone(),
                            reason,
                        },
                    )
                })?;
        }
        Ok(())
    }
}

/// A class without combat coefficients could enter but never have attributes.
fn check_combat_data(generation: &Generation, path: &Path) -> Result<(), GenerationError> {
    let missing = generation.classes.iter().find(|class| class.combat.is_none());
    missing.map_or(Ok(()), |class| {
        Err(GenerationError::Incompatible {
            path: path.join("content/classes.toml"),
            problem: ProfileProblem::Combat(class.key.0.clone()),
        })
    })
}

/// Without these tables no swing could be timed or reach anything.
fn check_attack_rules(generation: &Generation, path: &Path) -> Result<(), GenerationError> {
    let rules = generation.game_rules();
    let missing = match (rules.attack_speed, rules.attack_reach) {
        (None, _) => "attack_speed",
        (_, None) => "attack_reach",
        _ => return Ok(()),
    };
    Err(GenerationError::Incompatible {
        path: path.join("generation.toml"),
        problem: ProfileProblem::AttackRules(missing),
    })
}
