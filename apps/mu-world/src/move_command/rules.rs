use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

use content::ClassData;
use game::{Cell, MapNumber, MapRules};
use muna::{CommandConfig, CommandRegistry, Limits, Module};

use super::roles::Roles;
use crate::config::{MoveConfig, TravelConfig};
use crate::luau_module::{Scripts, exhausted_budget};

pub(super) struct MoveRules {
    pub(super) registry: CommandRegistry,
    pub(super) routes: Destinations,
    pub(super) staff: Option<Roles>,
    pub(super) travel_enabled: bool,
    pub(super) budget: Budget,
}

pub(super) struct Budget {
    memory_bytes: NonZeroUsize,
    duration: Duration,
}

pub(super) struct Destinations {
    keys: BTreeMap<String, MapNumber>,
    arrivals: BTreeMap<MapNumber, Cell>,
}

impl MoveRules {
    pub(super) fn prepare(
        config: &MoveConfig,
        scripts: &Scripts,
        maps: &BTreeMap<MapNumber, MapRules>,
        map_keys: &BTreeMap<String, MapNumber>,
        classes: &[ClassData],
    ) -> Result<Self, String> {
        let routes = Destinations::prepare(&config.travel, maps, map_keys)?;
        let staff = if config.staff.enabled {
            let path = config
                .staff
                .roles
                .as_deref()
                .ok_or_else(|| "commands.move.staff.roles is required when staff moves are enabled".to_owned())?;
            Some(Roles::load(path)?)
        } else {
            None
        };
        let budget = Budget::of(config);
        let registry = prepare_registry(config, scripts, classes, &budget)?;
        Ok(Self {
            registry,
            routes,
            staff,
            travel_enabled: config.travel.enabled,
            budget,
        })
    }

    /// Registers the module under the names `config` gives, without reading permissions or trying the filter.
    pub(super) fn check_names(config: &MoveConfig, scripts: &Scripts, classes: &[ClassData]) -> Result<(), String> {
        prepare_registry(config, scripts, classes, &Budget::of(config)).map(drop)
    }
}

fn prepare_registry(
    config: &MoveConfig,
    scripts: &Scripts,
    classes: &[ClassData],
    budget: &Budget,
) -> Result<CommandRegistry, String> {
    register(config, scripts, classes, budget).map_err(|error| format!("{error}{}", budget.exhausted(&error)))
}

fn register(
    config: &MoveConfig,
    scripts: &Scripts,
    classes: &[ClassData],
    budget: &Budget,
) -> Result<CommandRegistry, String> {
    let name = content::diagnostic_path(&config.module);
    let source = scripts
        .read(&config.module, config.memory_bytes.get())
        .map_err(|error| format!("{name}: {error}"))?;
    let limits = budget.start()?;
    let module = Module::compile(&name, &source, limits.deadline).map_err(|error| error.to_string())?;
    let classes: Vec<_> = classes.iter().map(|class| class.key.0.as_str()).collect();
    let aliases = config
        .aliases
        .as_ref()
        .map(|aliases| aliases.iter().map(String::as_str).collect::<Vec<_>>());
    let overrides = aliases.as_deref().map(|aliases| [("move", aliases)]);
    let options = CommandConfig {
        aliases: overrides.as_slice().as_flattened(),
        // The session takes the vault commands before movement sees them.
        reserved: &["gm", "vault", "wh", "hide", "unhide"],
        disabled: &["post", "reset"],
    };
    let registry = CommandRegistry::prepare_with_move(&[&module], &classes, options, limits)
        .map_err(|error| format!("{name}: {error}"))?;
    if !registry.resolve("/move").is_some_and(|request| request.has_filter()) {
        return Err(format!("{name}: expected a Luau filter for /move"));
    }
    Ok(registry)
}

impl Budget {
    fn of(config: &MoveConfig) -> Self {
        Self {
            memory_bytes: config.memory_bytes,
            duration: Duration::from_millis(config.execution_milliseconds.get()),
        }
    }

    /// Empty unless `problem` is one of these budgets running out.
    pub(super) fn exhausted(&self, problem: &str) -> String {
        exhausted_budget(problem, "commands.move", self.memory_bytes, self.duration)
    }

    pub(super) fn start(&self) -> Result<Limits, String> {
        let deadline = Instant::now()
            .checked_add(self.duration)
            .ok_or_else(|| "commands.move.execution_milliseconds exceeds the supported deadline range".to_owned())?;
        Ok(Limits {
            memory_bytes: self.memory_bytes,
            deadline,
        })
    }
}

impl Destinations {
    pub(super) fn prepare(
        config: &TravelConfig,
        maps: &BTreeMap<MapNumber, MapRules>,
        map_keys: &BTreeMap<String, MapNumber>,
    ) -> Result<Self, String> {
        let mut destinations = Self {
            keys: map_keys.clone(),
            arrivals: BTreeMap::new(),
        };
        for (key, at) in &config.arrivals {
            let (map, name) = destinations
                .resolve(key)
                .ok_or_else(|| format!("commands.move.travel.arrivals: unknown map {key:?}"))?;
            let cell = Cell { x: at.x, y: at.y };
            let rules = maps
                .get(&map)
                .ok_or_else(|| format!("commands.move.travel.arrivals: map {key:?} has no terrain"))?;
            if !rules.terrain.can_walk(cell) {
                return Err(format!(
                    "commands.move.travel.arrivals: blocked cell {cell:?} on {name}"
                ));
            }
            if destinations.arrivals.contains_key(&map) {
                return Err(format!("commands.move.travel.arrivals: duplicate arrival for {name}"));
            }
            destinations.arrivals.insert(map, cell);
        }
        Ok(destinations)
    }

    pub(super) fn resolve(&self, text: &str) -> Option<(MapNumber, &str)> {
        let key = text.trim().to_ascii_lowercase();
        if key.bytes().all(|byte| byte.is_ascii_digit()) {
            let number = MapNumber(key.parse().ok()?);
            return self
                .keys
                .iter()
                .find_map(|(name, &map)| (map == number).then_some((map, name.as_str())));
        }
        self.keys.get_key_value(&key).map(|(name, &map)| (map, name.as_str()))
    }

    /// The configured arrival of the first map in key order.
    pub(super) fn first_arrival(&self) -> Option<(&str, Cell)> {
        self.keys
            .iter()
            .find_map(|(name, &map)| self.arrival(map).map(|cell| (name.as_str(), cell)))
    }

    pub(super) fn arrival(&self, map: MapNumber) -> Option<Cell> {
        self.arrivals.get(&map).copied()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::PathBuf;
    use std::time::Duration;

    use game::{Cell, MapNumber, MapRules, Terrain};
    use storage::CharacterRole;

    use super::{Destinations, MoveRules};
    use crate::config::{MoveConfig, TravelConfig};
    use crate::luau_module::Scripts;

    const MOVE_FILTER: &str = "MUna.on_command('move', {aliases = {'travel'}}, function() end)";

    fn maps() -> BTreeMap<MapNumber, MapRules> {
        let mut cells = [0; 65_536];
        cells[6] = 4;
        let map = MapNumber(0);
        BTreeMap::from([(
            map,
            MapRules {
                terrain: Terrain::new(Box::new(cells)),
                view_cells: 15,
                step: Duration::ZERO,
                start_tolerance_cells: 3,
                longest_path_steps: 12,
            },
        )])
    }

    fn map_keys() -> BTreeMap<String, MapNumber> {
        BTreeMap::from([("lorencia".into(), MapNumber(0))])
    }

    #[test]
    fn map_names_and_numbers_resolve_to_the_same_canonical_destination() {
        let config = toml::from_str::<TravelConfig>("[arrivals.lorencia]\nx = 125\ny = 130").unwrap();
        let routes = Destinations::prepare(&config, &maps(), &map_keys()).expect("valid destinations");
        let expected = Some((MapNumber(0), "lorencia"));
        assert_eq!(routes.resolve("LORENCIA"), expected);
        assert_eq!(routes.resolve("0"), expected);
        assert_eq!(routes.resolve("256"), None);
        assert_eq!(routes.resolve("unknown"), None);
        assert_eq!(routes.arrival(MapNumber(0)), Some(Cell { x: 125, y: 130 }));
    }

    #[test]
    fn invalid_travel_destinations_fail_preparation() {
        for source in [
            "[arrivals.unknown]\nx = 3\ny = 0",
            "[arrivals.lorencia]\nx = 6\ny = 0",
            "[arrivals.lorencia]\nx = 3\ny = 0\n[arrivals.0]\nx = 4\ny = 0",
        ] {
            let config = toml::from_str::<TravelConfig>(source).unwrap();
            assert!(
                Destinations::prepare(&config, &maps(), &map_keys()).is_err(),
                "accepted {source}"
            );
        }
    }

    #[test]
    fn move_requires_a_luau_filter_at_startup() {
        let (directory, config) = fixture("filter");

        fs::write(&config.module, "MUna.on_command('example', function() end)").unwrap();
        assert!(MoveRules::prepare(&config, &Scripts::of(&directory), &maps(), &map_keys(), &[]).is_err());

        fs::write(&config.module, MOVE_FILTER).unwrap();
        let rules =
            MoveRules::prepare(&config, &Scripts::of(&directory), &maps(), &map_keys(), &[]).expect("valid move rules");
        assert!(rules.registry.resolve("/travel 0").unwrap().has_filter());
        assert!(rules.travel_enabled);
        assert!(rules.staff.unwrap().may_move(Some(CharacterRole::GameMaster)));
        assert_eq!(rules.budget.start().unwrap().memory_bytes, config.memory_bytes);
        assert!(rules.routes.resolve("0").is_some());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn permissions_keep_the_bytes_they_were_built_from() {
        let (directory, config) = fixture("roles-bytes");
        let rules =
            MoveRules::prepare(&config, &Scripts::of(&directory), &maps(), &map_keys(), &[]).expect("valid move rules");
        fs::write(directory.join("roles.toml"), "[moderator]\nmay = ['player.move']").unwrap();

        let roles = rules.staff.expect("staff permissions");
        assert_eq!(roles.source(), "[game_master]\nmay = ['player.move']");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn explicit_alias_settings_replace_the_luau_aliases() {
        let (directory, mut config) = fixture("aliases");
        config.aliases = Some(vec!["viajar".into()]);
        let rules =
            MoveRules::prepare(&config, &Scripts::of(&directory), &maps(), &map_keys(), &[]).expect("valid move rules");
        assert!(rules.registry.resolve("/travel 0").is_none());
        assert_eq!(rules.registry.resolve("/viajar 0").unwrap().name(), "move");

        config.aliases = Some(vec![]);
        let rules =
            MoveRules::prepare(&config, &Scripts::of(&directory), &maps(), &map_keys(), &[]).expect("valid move rules");
        assert!(rules.registry.resolve("/travel 0").is_none());
        assert!(rules.registry.resolve("/move 0").is_some());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn move_aliases_cannot_claim_other_native_commands() {
        let (directory, mut config) = fixture("native");
        let rules =
            MoveRules::prepare(&config, &Scripts::of(&directory), &maps(), &map_keys(), &[]).expect("valid move rules");
        assert!(rules.registry.resolve("/post").is_none());
        assert!(rules.registry.resolve("/reset").is_none());
        for alias in ["gm", "post", "reset"] {
            config.aliases = Some(vec![alias.into()]);
            assert!(MoveRules::prepare(&config, &Scripts::of(&directory), &maps(), &map_keys(), &[]).is_err());
        }
        fs::remove_dir_all(directory).unwrap();
    }

    fn fixture(name: &str) -> (PathBuf, MoveConfig) {
        let directory = std::env::temp_dir().join(format!("mu-world-move-{name}-{}", std::process::id()));
        fs::create_dir_all(directory.join("scripts")).unwrap();
        let mut config = toml::from_str::<MoveConfig>(
            "module = 'scripts/move.luau'\nmemory_bytes = 4194304\nexecution_milliseconds = 2000\n\
             [travel]\nenabled = true\n[staff]\nenabled = true\nroles = 'roles.toml'\n",
        )
        .unwrap();
        config.module = directory.join(&config.module);
        fs::write(&config.module, MOVE_FILTER).unwrap();
        let roles = directory.join("roles.toml");
        fs::write(&roles, "[game_master]\nmay = ['player.move']").unwrap();
        config.staff.roles = Some(roles);
        (directory, config)
    }
}
