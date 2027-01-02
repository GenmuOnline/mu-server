use std::collections::BTreeMap;
use std::num::NonZeroU8;
use std::path::Path;
use std::time::Duration;

use game::items::ItemCatalog;
use game::skills::SkillCatalog;
use game::{ClassKey, LevelPoints, MapNumber, MapRules, VisibilityUpdate};
use regex::Regex;
use serde::Deserialize;
use toml::Spanned;

use crate::classes::grants::StarterGrant;
use crate::classes::{self, ClassContent, ClassData, ClassOverride};
use crate::items;
use crate::maps::{self, MapContent, VisibilitySetting};
use crate::muna::{MunaSection, MunaSettings};
use crate::profile::{
    self, AttackReachLayer, AttackSpeedLayer, CombatLayer, DeathLayer, GameRuleLayers, GameRules, LootLayer,
    MonsterLayer, PartyLayer, ProgressionLayer, RecoveryLayer, RewardLayer, SkillsLayer, Table, VersusLayer,
};
use crate::vip::{VipLayer, VipProfile};
use crate::{ContentError, Source, StarterAddition, VipCatalog};
use crate::{FileDigests, Reader};
use crate::{WearSettings, npcs, shops, skills, spawns, wear};

/// The catalog and its resolved loot rules must change together.
#[doc = "\n```compile_fail,E0616\nfn replace(a: &mut content::Generation, b: content::Generation) { a.items = b.items; }\n```"]
#[doc = "\n```compile_fail,E0616\nfn replace(a: &mut content::Generation, b: content::Generation) { a.game_rules = b.game_rules; }\n```"]
#[derive(Debug, Clone)]
pub struct Generation {
    /// Generation name.
    pub name: String,
    /// Protocol identifier.
    pub protocol: String,
    /// Terrain and movement rules keyed by map number.
    pub maps: BTreeMap<MapNumber, MapRules>,
    /// Canonical names of maps exposed to commands and scripts.
    pub map_keys: BTreeMap<String, MapNumber>,
    /// How moves due at the same time update visibility.
    pub visibility_update: VisibilityUpdate,
    /// Minimum interval between accepted walk requests from a player.
    pub walk_receive_interval: Duration,
    /// Enabled classes and their starting data.
    pub classes: Vec<ClassData>,
    items: ItemCatalog,
    item_upgrades: Option<Source>,
    skills: SkillCatalog,
    skill_places: u8,
    /// Validated stationary actors.
    pub npcs: Vec<game::Npc>,
    /// Monster species in catalog order.
    pub monsters: Vec<game::MonsterKind>,
    /// Where monsters are born, in catalog order.
    pub spawns: Vec<game::Spawn>,
    /// Shop stocks indexed by their configured key.
    pub shops: BTreeMap<String, crate::ShopStock>,
    /// VIP packages and effects for this world.
    pub vip: VipCatalog,
    game_rules: GameRules,
    /// Character creation rules.
    pub characters: CharacterRules,
    /// Wear and repair numbers, absent in a generation without them.
    pub wear: Option<WearSettings>,
}

/// One world's reading of its generation and settings.
#[derive(Debug)]
pub struct ServerContent {
    /// The generation with the world's settings applied.
    pub generation: Generation,
    /// What the settings ask of MUna, absent without a `[muna]` section.
    pub muna: Option<MunaSettings>,
    /// What this load read, to compare it with another one.
    pub files: FileDigests,
}

/// Rules for creating characters on an account.
#[derive(Debug, Clone)]
pub struct CharacterRules {
    /// Maximum number of characters on an account.
    pub per_account: u8,
    /// Regular expression for a character name.
    pub name_pattern: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    name: Spanned<String>,
    protocol: Spanned<String>,
    vip: Option<VipLayer>,
    rewards: Option<Table<RewardLayer>>,
    loot: Option<Table<LootLayer>>,
    combat: Option<Spanned<Table<CombatLayer>>>,
    monsters: Option<Spanned<Table<MonsterLayer>>>,
    attack_speed: Option<Table<AttackSpeedLayer>>,
    attack_reach: Option<Table<AttackReachLayer>>,
    skills: Option<Table<SkillsLayer>>,
    party: Option<Table<PartyLayer>>,
    versus: Option<Table<VersusLayer>>,
    recovery: Option<Table<RecoveryLayer>>,
    death: Option<Table<DeathLayer>>,
    progression: Option<Table<ProgressionLayer>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CharacterFile {
    per_account: NonZeroU8,
    name_pattern: Spanned<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ServerSettings {
    vip: Option<VipLayer>,
    rewards: Option<Table<RewardLayer>>,
    loot: Option<Table<LootLayer>>,
    combat: Option<Spanned<Table<CombatLayer>>>,
    monsters: Option<Spanned<Table<MonsterLayer>>>,
    attack_speed: Option<Table<AttackSpeedLayer>>,
    attack_reach: Option<Table<AttackReachLayer>>,
    skills: Option<Table<SkillsLayer>>,
    party: Option<Table<PartyLayer>>,
    versus: Option<Table<VersusLayer>>,
    recovery: Option<Table<RecoveryLayer>>,
    death: Option<Table<DeathLayer>>,
    muna: Option<MunaSection>,
    progression: Option<Table<ProgressionLayer>>,
    step_milliseconds: Option<Spanned<u64>>,
    walk_receive_milliseconds: Option<u64>,
    visibility_update: Option<VisibilitySetting>,
    #[serde(default, rename = "class")]
    classes: Vec<ClassOverride>,
    #[serde(default, rename = "starter_grant")]
    starter_grants: Vec<StarterGrant>,
}

/// Loads generation data with the world's selected game profile and optional overrides.
pub fn load_for_world(
    folder: &Path,
    game_profile: &str,
    settings: Option<&Path>,
    vip_profile: Option<&Path>,
) -> Result<ServerContent, ContentError> {
    let mut server = load_for_database(folder, game_profile, settings, vip_profile)?;
    let generation = &mut server.generation;
    let content = folder.join("content");
    let (monsters, spawns) = spawns::load(&content, &generation.maps)?;
    generation.check_summonable(content.join("monsters.toml"), &monsters)?;
    (generation.monsters, generation.spawns) = (monsters, spawns);
    Ok(server)
}

/// Like [`load_for_world`], without reading the monster files: the population arrives later.
pub fn load_for_database(
    folder: &Path,
    game_profile: &str,
    settings: Option<&Path>,
    vip_profile: Option<&Path>,
) -> Result<ServerContent, ContentError> {
    let content = load_for_reload(folder, game_profile, settings, vip_profile)?;
    if let Some(muna) = &content.muna {
        muna.check_module_count(None)?;
    }
    Ok(content)
}

/// Reads content for reload, which must call [`MunaSettings::check_module_count`] with the applicable limit.
pub fn load_for_reload(
    folder: &Path,
    game_profile: &str,
    settings: Option<&Path>,
    vip_profile: Option<&Path>,
) -> Result<ServerContent, ContentError> {
    let mut files = Reader::default();
    let (source, mut manifest, game_profile_source) = open_manifests(&mut files, folder, game_profile)?;
    let vip = vip_catalog(&mut files, &source, manifest.vip.take(), vip_profile)?;
    let name = required_text(&source, manifest.name.clone(), "name")?;
    let protocol = required_text(&source, manifest.protocol.clone(), "protocol")?;
    let content = folder.join("content");
    let MapContent {
        maps,
        map_keys,
        visibility_update,
        walk_receive_interval,
        max_step_milliseconds,
    } = maps::load(&mut files, &content)?;
    let npcs = npcs::load(&mut files, &content, &maps)?;
    let class_content = ClassContent::load(&mut files, &content)?;
    let mut classes = class_content.data(&maps)?;
    let skills = skills::load(&mut files, &content, &classes)?;
    class_content.assign_starting_skills(&mut classes, (&skills.catalog, skills.places))?;
    let items_file = content.join("items.toml");
    let (items, item_upgrades) = items::load(&mut files, &items_file, (&classes, &skills.catalog), None)?;
    let shops = shops::load(&mut files, &content, &items, &npcs)?;
    let rules = generation_rules(&source, manifest, (&items, &classes))?;
    let catalogs = (&items, classes.as_slice());
    let (game_rules, settings) = resolve_rules(&mut files, rules, (&source, &game_profile_source), settings, catalogs)?;
    check_respawn_areas(&game_profile_source, &game_rules, &maps)?;
    let mut generation = Generation {
        name,
        protocol,
        maps,
        map_keys,
        visibility_update,
        walk_receive_interval,
        classes,
        items,
        item_upgrades,
        skills: skills.catalog,
        skill_places: skills.places,
        npcs,
        monsters: Vec::new(),
        spawns: Vec::new(),
        shops,
        characters: load_characters(&mut files, &content)?,
        vip,
        game_rules,
        wear: wear::load(&mut files, &content)?,
    };
    let muna = settings
        .map(|(source, settings)| generation.apply_settings(&source, max_step_milliseconds, settings))
        .transpose()?
        .flatten();
    rebuild_kits(&mut generation.classes, &generation.items)?;
    let files = files.digests();
    Ok(ServerContent {
        generation,
        muna,
        files,
    })
}

// Both declare reward rates next to settings that need a restart.
fn open_manifests(
    files: &mut Reader,
    folder: &Path,
    game_profile: &str,
) -> Result<(Source, Manifest, Source), ContentError> {
    let source = Source::open(folder.join("generation.toml"))?;
    files.record_without_reloadable(&source);
    let manifest = source.parse()?;
    Ok((source, manifest, profile::open(files, folder, game_profile)?))
}

/// The bottom layer of rules, under the profile and the world's settings.
fn generation_rules(
    source: &Source,
    manifest: Manifest,
    (items, classes): (&ItemCatalog, &[ClassData]),
) -> Result<GameRuleLayers, ContentError> {
    let mut rules = GameRuleLayers::default();
    rules.apply(source, manifest.rewards, manifest.loot, items)?;
    rules.apply_combat(source, manifest.combat)?;
    rules.apply_monsters(source, manifest.monsters)?;
    rules.apply_attack_speed(source, manifest.attack_speed)?;
    rules.apply_attack_reach(manifest.attack_reach);
    rules.apply_skills(manifest.skills);
    rules.apply_party(source, manifest.party)?;
    rules.apply_versus(source, manifest.versus)?;
    rules.apply_recovery(source, manifest.recovery, items)?;
    rules.apply_death(source, manifest.death)?;
    rules.apply_progression(source, manifest.progression, classes)?;
    Ok(rules)
}

fn vip_catalog(
    files: &mut Reader,
    source: &Source,
    layer: Option<VipLayer>,
    vip_profile: Option<&Path>,
) -> Result<VipCatalog, ContentError> {
    let mut vip = VipCatalog::default();
    vip.apply(source, layer)?;
    if let Some(vip_path) = vip_profile {
        let source = files.open(vip_path.to_owned())?;
        let packages: VipProfile = source.parse()?;
        vip.apply(&source, packages.vip)?;
    }
    Ok(vip)
}

impl ServerSettings {
    fn load(
        files: &mut Reader,
        path: &Path,
        rules: &mut GameRuleLayers,
        items: &ItemCatalog,
        classes: &[ClassData],
    ) -> Result<(Source, Self), ContentError> {
        let source = Source::open(path.to_owned())?;
        files.record_without_reloadable(&source);
        let mut settings: Self = source.parse()?;
        rules.apply(&source, settings.rewards.take(), settings.loot.take(), items)?;
        rules.apply_combat(&source, settings.combat.take())?;
        rules.apply_attack_speed(&source, settings.attack_speed.take())?;
        rules.apply_attack_reach(settings.attack_reach.take());
        rules.apply_skills(settings.skills.take());
        rules.apply_party(&source, settings.party.take())?;
        rules.apply_versus(&source, settings.versus.take())?;
        rules.apply_monsters(&source, settings.monsters.take())?;
        rules.apply_recovery(&source, settings.recovery.take(), items)?;
        rules.apply_death(&source, settings.death.take())?;
        rules.apply_progression(&source, settings.progression.take(), classes)?;
        Ok((source, settings))
    }
}

type Settings = Option<(Source, ServerSettings)>;

/// Adds the profile and the world's settings over the generation's layers.
fn resolve_rules(
    files: &mut Reader,
    mut rules: GameRuleLayers,
    (generation, profile): (&Source, &Source),
    settings: Option<&Path>,
    (items, classes): (&ItemCatalog, &[ClassData]),
) -> Result<(GameRules, Settings), ContentError> {
    rules.apply_profile(profile, items, classes)?;
    let settings = settings
        .map(|path| ServerSettings::load(files, path, &mut rules, items, classes))
        .transpose()?;
    let game_rules = rules.resolve((generation, profile), items, classes)?;
    Ok((game_rules, settings))
}

// A map without an area would leave its dead there for good.
fn check_respawn_areas(
    profile: &Source,
    rules: &GameRules,
    maps: &BTreeMap<MapNumber, MapRules>,
) -> Result<(), ContentError> {
    let Some(death) = &rules.death else {
        return Ok(());
    };
    match maps.keys().find(|map| !death.respawn_areas.contains_key(map)) {
        Some(map) => Err(ContentError::new(
            &profile.path,
            1,
            format!("death.respawn_areas: no respawn area for map {}", map.0),
        )),
        None => Ok(()),
    }
}

fn rebuild_kits(classes: &mut [ClassData], catalog: &ItemCatalog) -> Result<(), ContentError> {
    for class in classes {
        class.rebuild_starter_items(catalog)?;
    }
    Ok(())
}

impl Generation {
    /// Use reload_items to replace definitions together with their kits and loot variants.
    pub fn items(&self) -> &ItemCatalog {
        &self.items
    }

    /// Every skill of the generation.
    pub fn skills(&self) -> &SkillCatalog {
        &self.skills
    }

    /// How many skills a character can hold.
    pub fn skill_places(&self) -> u8 {
        self.skill_places
    }

    /// A world's rules are resolved against its own catalog even when worlds share a generation.
    pub fn game_rules(&self) -> &GameRules {
        &self.game_rules
    }

    /// Swaps only the level-up points; refused unless they cover exactly the classes already ruled.
    #[must_use]
    pub fn replace_stat_points(&mut self, points: BTreeMap<ClassKey, LevelPoints>) -> bool {
        let Some(progression) = &mut self.game_rules.progression else {
            return false;
        };
        let same_classes = progression.stat_points.keys().eq(points.keys());
        if same_classes {
            progression.stat_points = points;
        }
        same_classes
    }

    /// Prepares every class using the configured kits and only the supplied additions.
    pub fn starter_classes(&self, additions: &[StarterAddition]) -> Result<Vec<ClassData>, ContentError> {
        let mut classes = self.classes.clone();
        for class in &mut classes {
            class.starter_additions.clear();
        }
        for entry in additions {
            let class = classes
                .iter_mut()
                .find(|class| class.key == entry.class)
                .ok_or_else(|| {
                    ContentError::new(&entry.file, entry.line, format!("unknown class {:?}", entry.class.0))
                })?;
            class.starter_additions.push(entry.clone());
        }
        rebuild_kits(&mut classes, &self.items)?;
        Ok(classes)
    }

    /// Publish a valid catalog replacement. When the upgrade file is absent, retain the active profiles.
    pub fn reload_items(&mut self, file: &Path) -> Result<(), ContentError> {
        let mut files = Reader::default();
        let (items, item_upgrades) = items::load(
            &mut files,
            file,
            (&self.classes, &self.skills),
            Some((&self.items, self.item_upgrades.as_ref())),
        )?;
        self.game_rules
            .check_potions(&items)
            .map_err(|reason| ContentError::unlocated(file, reason))?;
        let mut classes = self.classes.clone();
        rebuild_kits(&mut classes, &items)?;
        self.game_rules.loot.reload_items(&items)?;
        self.classes = classes;
        self.items = items;
        self.item_upgrades = item_upgrades;
        Ok(())
    }

    fn apply_settings(
        &mut self,
        source: &Source,
        max_step_milliseconds: u64,
        settings: ServerSettings,
    ) -> Result<Option<MunaSettings>, ContentError> {
        let muna = settings.muna.map(|section| section.read(source)).transpose()?;
        self.vip.apply(source, settings.vip)?;
        classes::apply_overrides(source, &mut self.classes, &self.maps, settings.classes)?;
        for grant in settings.starter_grants {
            grant.apply(source, &mut self.classes)?;
        }
        if let Some(step) = settings.step_milliseconds {
            let step = maps::step_time(source, &step, max_step_milliseconds)?;
            for rules in self.maps.values_mut() {
                rules.step = step;
            }
        }
        if let Some(interval) = settings.walk_receive_milliseconds {
            self.walk_receive_interval = Duration::from_millis(interval);
        }
        if let Some(mode) = settings.visibility_update {
            self.visibility_update = mode.into();
        }
        Ok(muna)
    }
}

fn load_characters(files: &mut Reader, content: &Path) -> Result<CharacterRules, ContentError> {
    let source = files.open(content.join("characters.toml"))?;
    let file: CharacterFile = source.parse()?;
    Regex::new(file.name_pattern.get_ref())
        .map_err(|error| source.wrong(&file.name_pattern, format!("invalid name_pattern: {error}")))?;
    Ok(CharacterRules {
        per_account: file.per_account.get(),
        name_pattern: required_text(&source, file.name_pattern, "name_pattern")?,
    })
}

fn required_text(source: &Source, text: Spanned<String>, field: &str) -> Result<String, ContentError> {
    if text.get_ref().trim().is_empty() {
        return Err(source.wrong(&text, format!("{field} must not be empty")));
    }
    Ok(text.into_inner())
}

#[test]
fn season_one_has_neutral_rates_and_group_loot_before_any_overrides() -> Result<(), ContentError> {
    use game::items::{ItemInstance, ItemKey};

    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let source = Source::open(folder.join("generation.toml"))?;
    let manifest: Manifest = source.parse()?;
    let content = folder.join("content");
    let mut files = Reader::default();
    let maps = maps::load(&mut files, &content)?;
    let classes = ClassContent::load(&mut files, &content)?.data(&maps.maps)?;
    let skills = skills::load(&mut files, &content, &classes)?;
    let items_file = content.join("items.toml");
    let (catalog, _) = items::load(&mut files, &items_file, (&classes, &skills.catalog), None)?;
    let mut layers = GameRuleLayers::default();
    layers.apply(&source, manifest.rewards, manifest.loot, &catalog)?;
    layers.apply_combat(&source, manifest.combat)?;
    layers.apply_monsters(&source, manifest.monsters)?;
    layers.apply_recovery(&source, manifest.recovery, &catalog)?;
    let rules = layers.resolve((&source, &source), &catalog, &classes)?;

    let rates = rules.rewards;
    let actual = [
        rates.monster_experience_multiplier.get(),
        rates.common_chance_multiplier.get(),
        rates.zen_amount_multiplier.get(),
    ];
    assert_eq!(
        actual.map(f64::to_bits),
        [1.0_f64.to_bits(); 3],
        "base rates: {actual:?}"
    );
    let kris = ItemInstance {
        definition: ItemKey("kris".to_owned()),
        level: 0,
        durability: 18,
        options: BTreeMap::new(),
    };
    catalog.validate_instance(&kris).expect("ordinary Kris");
    let loot = rules.loot.for_item(&kris);
    assert_eq!(loot.access(), crate::LootAccess::Group);
    assert_eq!(loot.priority(), Duration::from_secs(30));
    assert_eq!(loot.lifetime(), Duration::from_secs(60));
    let zen = rules.loot.for_zen();
    assert_eq!(zen.priority(), Duration::ZERO);
    assert_eq!(zen.lifetime(), Duration::from_secs(30));
    Ok(())
}
