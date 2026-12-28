use std::path::{Path, PathBuf};

use content::{ClassData, FileDigests, Generation, MunaSettings, ServerContent, diagnostic_path};
use game::items::ItemCatalog;
use protocol::profiles::custom_1_02_09::{MAX_CHARACTER_NAME_BYTES, MAX_CHARACTER_SLOTS, NAME};

use super::{Config, RuleModule};
use crate::luau_module::Scripts;
use crate::profile::items::{Item, ItemWireError, creation_equipment, inventory_bytes};

type Loader = fn(&Path, &str, Option<&Path>, Option<&Path>) -> Result<ServerContent, content::ContentError>;

/// What the files say, before any module runs.
pub(crate) struct Content {
    /// The classes are still the ones the TOML declares.
    pub(crate) generation: Generation,
    pub(crate) muna: Option<MunaSettings>,
    pub(crate) files: FileDigests,
}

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
    #[error("world {world:?}: {source}")]
    Muna {
        world: String,
        source: Box<crate::muna::MunaError>,
    },
    #[error("world {world:?}: {reason}")]
    StatPoints { world: String, reason: String },
    #[error(
        "{prefix}{}: the [death] table is required {requirement}",
        diagnostic_path(.profile),
        prefix = .declaration.as_ref().map(|declaration| format!("{declaration}: ")).unwrap_or_default()
    )]
    DeathRules {
        profile: PathBuf,
        declaration: Option<String>,
        requirement: String,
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
    #[error("class {class:?} has invalid starting equipment{context}: {reason}")]
    Starter {
        class: String,
        /// The world, its settings and where the rejected piece was asked for.
        context: String,
        reason: ItemWireError,
    },
}

impl Config {
    pub fn load_generation(&self) -> Result<Generation, GenerationError> {
        self.load_with(content::load_for_world, &self.scripts())
    }

    /// The server's start: monsters and spawns come from the database, not from the files.
    pub fn load_database_generation(&self) -> Result<Generation, GenerationError> {
        self.database_generation_from(&self.scripts())
    }

    /// Like [`Self::load_database_generation`], inside a preparation that goes on to read more rules.
    pub(crate) fn database_generation_from(&self, scripts: &Scripts) -> Result<Generation, GenerationError> {
        self.load_with(content::load_for_database, scripts)
    }

    fn scripts(&self) -> Scripts {
        Scripts::of(&self.world.generation)
    }

    /// The content as configured, before any rule runs or anything is checked.
    pub(crate) fn read_content(&self) -> Result<ServerContent, GenerationError> {
        self.read_with(content::load_for_database)
    }

    fn read_with(
        &self,
        load: impl FnOnce(&Path, &str, Option<&Path>, Option<&Path>) -> Result<ServerContent, content::ContentError>,
    ) -> Result<ServerContent, GenerationError> {
        load(
            &self.world.generation,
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
        })
    }

    fn load_with(&self, load: Loader, scripts: &Scripts) -> Result<Generation, GenerationError> {
        let Content {
            mut generation, muna, ..
        } = self.checked_content(self.read_with(load)?)?;
        self.apply_modules(&mut generation, muna.as_ref(), scripts)?;
        Ok(generation)
    }

    /// Runs the rules that shape the content itself: the starter kits and the points of each level.
    pub(crate) fn apply_modules(
        &self,
        generation: &mut Generation,
        muna: Option<&MunaSettings>,
        scripts: &Scripts,
    ) -> Result<(), GenerationError> {
        if let Some(settings) = muna {
            generation.classes = self.module_kits(scripts, generation, settings)?;
        }
        self.apply_stat_points(generation, scripts)
    }

    /// The configured content with everything that can be checked without running a rule.
    pub(crate) fn database_content(&self) -> Result<Content, GenerationError> {
        self.checked_content(self.read_content()?)
    }

    pub(crate) fn reload_content(&self) -> Result<Content, GenerationError> {
        self.checked_content(self.read_with(content::load_for_reload)?)
    }

    fn checked_content(&self, content: ServerContent) -> Result<Content, GenerationError> {
        let path = &self.world.generation;
        let ServerContent {
            mut generation,
            muna,
            files,
        } = content;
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
        self.check_death_rules(&generation)?;
        Ok(Content {
            generation,
            muna,
            files,
        })
    }

    pub(crate) fn check_death_rules(&self, generation: &Generation) -> Result<(), GenerationError> {
        if generation.game_rules().death.is_some() {
            return Ok(());
        }
        let requirement = if !generation.monsters.is_empty() || self.world.pvp {
            "when the world loads monsters or enables PvP".to_owned()
        } else if let Some(module) = &self.death_zen_module {
            let origin = self.module_origin(RuleModule::DeathZen);
            format!("by the death Zen module ({origin}{})", diagnostic_path(&module.path))
        } else {
            return Ok(());
        };
        Err(GenerationError::DeathRules {
            profile: self.world.game_profile_path(),
            declaration: self.game_profile_declaration(),
            requirement,
        })
    }

    /// The classes `settings` turns the ones of `base` into, checked like the configured ones.
    pub(crate) fn module_kits(
        &self,
        scripts: &Scripts,
        base: &Generation,
        settings: &MunaSettings,
    ) -> Result<Vec<ClassData>, GenerationError> {
        let prepared = crate::muna::prepare_from(scripts, base, settings).map_err(|error| self.muna_closed(error))?;
        self.check_starter_kits(prepared.classes(), base.items(), &self.world.generation)?;
        prepared.in_time().map_err(|error| self.muna_closed(error))
    }

    pub(crate) fn apply_stat_points(
        &self,
        generation: &mut Generation,
        scripts: &Scripts,
    ) -> Result<(), GenerationError> {
        let Some(settings) = &self.stat_points_module else {
            return Ok(());
        };
        crate::stat_points::apply(settings, scripts, generation).map_err(|reason| GenerationError::StatPoints {
            world: self.world.name.clone(),
            reason: format!("{}{reason}", self.module_origin(RuleModule::StatPoints)),
        })
    }

    pub(crate) fn muna_closed(&self, error: crate::muna::MunaError) -> GenerationError {
        GenerationError::Muna {
            world: self.world.name.clone(),
            source: Box::new(error),
        }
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
        self.check_starter_kits(&generation.classes, generation.items(), path)
    }

    /// Every piece must fit the inventory packet, and what is worn also the creation reply.
    fn check_starter_kits(
        &self,
        classes: &[ClassData],
        catalog: &ItemCatalog,
        path: &Path,
    ) -> Result<(), GenerationError> {
        for class in classes {
            check_kit(class, catalog).map_err(|(slot, reason)| GenerationError::Incompatible {
                path: path.join("content/classes.toml"),
                problem: ProfileProblem::Starter {
                    class: class.key.0.clone(),
                    context: self.starter_context(class, slot),
                    reason,
                },
            })?;
        }
        Ok(())
    }

    fn starter_context(&self, class: &ClassData, slot: Option<u8>) -> String {
        let settings = self.world.content_settings.as_deref();
        let mut context = format!(" in world {:?}", self.world.name);
        if let Some(path) = settings {
            context.push_str(&format!(" with world settings {}", diagnostic_path(path)));
        }
        if let Some((file, line)) = slot.and_then(|slot| class.starter_origin(slot)) {
            context.push_str(&format!(" (asked for at {}:{line})", diagnostic_path(file)));
        }
        context
    }
}

type RejectedPiece = (Option<u8>, ItemWireError);

fn check_kit(class: &ClassData, catalog: &ItemCatalog) -> Result<(), RejectedPiece> {
    for (&slot, instance) in &class.starter_items {
        let piece = catalog
            .validate_instance(instance)
            .map_err(ItemWireError::from)
            .and_then(|definition| inventory_bytes(Item { definition, instance }));
        piece.map_err(|reason| (Some(slot), reason))?;
    }
    let items = class.starter_items.iter().map(|(&slot, item)| (slot, item));
    let equipment = crate::character_inventory::equipment(catalog, items).map_err(|error| (None, error.into()))?;
    creation_equipment(&equipment).map_err(|reason| {
        let slot = match reason {
            ItemWireError::Creation { slot, .. } => u8::try_from(slot).ok(),
            _ => None,
        };
        (slot, reason)
    })?;
    Ok(())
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
    let missing = match (rules.attack_speed, rules.attack_reach, rules.versus) {
        (None, _, _) => "attack_speed",
        (_, None, _) => "attack_reach",
        (_, _, None) => "versus",
        _ => return Ok(()),
    };
    Err(GenerationError::Incompatible {
        path: path.join("generation.toml"),
        problem: ProfileProblem::AttackRules(missing),
    })
}
