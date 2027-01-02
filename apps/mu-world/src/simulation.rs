//! A monotonic clock drives the world independently of the network and registry.

use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::Duration;

use content::{Generation, LootRule, VipCatalog};
use game::loot::MonsterDropRules;
use game::skills::AreaLimits;
use game::{ExperienceWaiting, World};
use tokio::time::{MissedTickBehavior, interval};

use crate::config::Config;
use crate::dice::SystemDice;
use crate::monster_experience::MonsterExperienceRule;
use crate::profile::items::{Item, inventory_bytes};
use crate::world_thread::shop::ShopSnapshot;
use crate::world_thread::{
    AttackRules, Experience, Features, MonsterLoot, ToWorld, WorldHandle, WorldLimits, spawn_world_with,
};
use protocol::profiles::custom_1_02_09::game::{ContainerItems, ContainerItemsItem};

pub(super) struct Simulation {
    pub handle: WorldHandle,
    thread: Option<std::thread::JoinHandle<()>>,
    clock: tokio::task::JoinHandle<()>,
}

impl Simulation {
    pub fn start(
        config: &Config,
        generation: &mut Generation,
        rule: Arc<MonsterExperienceRule>,
    ) -> std::io::Result<Self> {
        Self::start_with_dice(config, generation, rule, SystemDice::from_system()?)
    }

    pub(super) fn start_with_dice(
        config: &Config,
        generation: &mut Generation,
        rule: Arc<MonsterExperienceRule>,
        mut dice: SystemDice,
    ) -> std::io::Result<Self> {
        let mut world = populated_world(config, generation, &mut dice)?;
        let turn_milliseconds = config.limits.turn_milliseconds.get();
        let every = Duration::from_millis(turn_milliseconds);
        world.set_walk_arrival_margin(every);
        let limits = WorldLimits {
            pending_messages_per_player: config.limits.pending_messages_per_player,
            messages_per_player_per_turn: config.limits.messages_per_player_per_turn,
            text_encoding: config.client.text_encoding,
            trade_invite_duration: Duration::from_secs(config.limits.trade_invite_seconds.get()),
        };
        let shops = shop_packets(generation)?;
        let attacks = attack_rules(generation);
        let experience_dice = Box::new(SystemDice::from_system()?);
        // A world without progression rules grants nothing, so nothing is evaluated for it.
        let experience = match generation.game_rules().progression {
            Some(_) => Some(
                Experience::start(rule, &config.limits.monster_experience, experience_dice)?
                    .with_vip(generation.vip.clone()),
            ),
            None => None,
        };
        let features = Features {
            shops,
            attacks,
            experience,
            monster_loot: monster_loot(
                generation.game_rules().loot.for_monsters(),
                generation.game_rules().loot.for_zen(),
                &generation.vip,
                generation.game_rules().progression.is_some(),
                config.limits.monster_experience.pending_capacity,
            ),
            party: generation.game_rules().party,
            self_defense: generation.game_rules().self_defense.filter(|_| config.world.pvp),
            reputation_recovery: generation.game_rules().reputation_recovery,
        };
        let (handle, thread) = spawn_world_with(world, limits, dice, features)?;
        let watchdog_seconds = config.supervision.watchdog_seconds.get();
        if every >= Duration::from_secs(watchdog_seconds) {
            tracing::warn!(
                turn_milliseconds,
                watchdog_seconds,
                "the watchdog may stop the world before its next turn"
            );
        }
        let clock = tokio::spawn(tick(handle.clone(), every));
        Ok(Self {
            handle,
            thread: Some(thread),
            clock,
        })
    }

    pub async fn stop(mut self) -> bool {
        let thread = self.thread.take();
        drop(self);
        if let Some(thread) = thread {
            return matches!(tokio::task::spawn_blocking(move || thread.join()).await, Ok(Ok(())));
        }
        true
    }
}

impl Drop for Simulation {
    fn drop(&mut self) {
        self.clock.abort();
        let _ = self.handle.send(ToWorld::Stop);
    }
}

fn set_progression(world: &mut World, config: &Config, generation: &Generation) {
    let Some(rules) = generation.game_rules().progression.clone() else {
        tracing::warn!("the generation declares no [progression]: no free point can be spent");
        return;
    };
    let limits = &config.limits.monster_experience;
    let waiting = ExperienceWaiting {
        capacity: limits.pending_capacity,
        wait: Duration::from_millis(limits.proposal_milliseconds.get()),
    };
    world.set_progression_rules(rules, waiting);
}

fn populated_world(config: &Config, generation: &mut Generation, dice: &mut SystemDice) -> std::io::Result<World> {
    let hits = generation.game_rules().combat;
    let engagement = generation.game_rules().monster_engagement;
    let mut world = World::with_visibility(
        std::mem::take(&mut generation.maps),
        generation.visibility_update,
        hits,
        engagement,
    );
    if !world.set_npcs(std::mem::take(&mut generation.npcs)) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "invalid NPC definitions",
        ));
    }
    if !world.set_ground_capacity(config.limits.ground_items_per_map) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "invalid ground item capacity",
        ));
    }
    let rates = crate::preparation::kill_rates(generation)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))?;
    world.set_kill_rates(rates);
    world.set_versus_rules(generation.game_rules().versus.filter(|_| config.world.pvp));
    world.set_reputation_enforcement(generation.game_rules().reputation_enforcement.clone(), config.world.pvp);
    set_progression(&mut world, config, generation);
    let omitted = world
        .set_monsters(
            &generation.monsters,
            &generation.spawns,
            dice,
            generation.game_rules().monster_limits,
        )
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))?;
    world.set_monster_rules(generation.game_rules().monsters);
    world.set_lifecycle_rules(generation.game_rules().monster_lifecycle);
    for birth in omitted {
        let area = &generation.spawns[birth.row - 1];
        tracing::warn!(
            row = birth.row, ordinal = birth.ordinal,
            zone = area.id.as_deref(), monster = %area.monster, map = area.map.0,
            "monster birth omitted: no walkable cell"
        );
    }
    Ok(world)
}

fn monster_loot(
    drops: Option<MonsterDropRules>,
    zen: LootRule,
    vip: &VipCatalog,
    pays_experience: bool,
    pending_capacity: NonZeroUsize,
) -> Option<MonsterLoot> {
    if let Some(warning) = loot_warning(drops.is_some(), pays_experience) {
        tracing::warn!("{warning}");
    }
    Some(MonsterLoot::new(drops?, zen, vip.clone(), pending_capacity))
}

// Told once at start, because the deaths only count the Zen they cannot pay.
fn loot_warning(declares_drops: bool, pays_experience: bool) -> Option<&'static str> {
    match (declares_drops, pays_experience) {
        (false, _) => Some("the game profile declares no [loot.monsters]: monsters leave nothing"),
        (true, false) => {
            Some("the generation declares no [progression]: monster Zen cannot be paid and is only counted")
        }
        (true, true) => None,
    }
}

/// Loading the generation already requires both tables of the game profile.
fn attack_rules(generation: &Generation) -> Option<AttackRules> {
    let rules = generation.game_rules();
    Some(AttackRules {
        speed: rules.attack_speed?,
        reach: rules.attack_reach?,
        skills: Arc::new(generation.skills().clone()),
        // Without configured limits no target list counts.
        area_skills: rules.area_skills.unwrap_or(AreaLimits {
            window: Duration::ZERO,
            lists_per_cast: 0,
            targets_per_list: 0,
        }),
    })
}

async fn tick(world: WorldHandle, every: Duration) {
    let mut ticks = interval(every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        if world.send(ToWorld::Time(world.movement_time())).is_err() {
            break;
        }
    }
}

#[cfg(all(test, feature = "obfuscation"))]
mod tests {
    use super::*;
    use crate::config;
    use crate::luau_module::captured_warnings::capture;

    /// Every monster looks for a destination three cells south east.
    struct FarthestRoll;

    impl game::Dice for FarthestRoll {
        fn roll(&mut self, sides: std::num::NonZeroU32) -> u32 {
            sides.get() - 1
        }
    }

    #[test]
    fn the_monsters_of_the_bundled_profile_wander_near_a_player() -> std::io::Result<()> {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/mu-world.example.toml");
        let config = config::load(&file).expect("the example configuration should load");
        let mut generation = config.load_generation().expect("the example generation should load");
        let mut world = populated_world(&config, &mut generation, &mut SystemDice::from_system()?)?;
        let arrival = game::Arrival {
            name: "observer".into(),
            class: game::ClassKey("dark_knight".into()),
            map: game::MapNumber(0),
            cell: game::Cell { x: 180, y: 127 },
            facing: game::Direction::South,
        };
        let mut facts = Vec::new();
        world.enter(arrival, &mut facts).expect("a walkable cell of Lorencia");

        world.advance(Duration::from_millis(500), &mut FarthestRoll, &mut facts);

        assert!(
            facts
                .iter()
                .any(|fact| matches!(fact, game::Fact::MonsterWalking { .. }))
        );
        Ok(())
    }

    #[test]
    fn a_world_that_cannot_pay_the_zen_of_its_monsters_says_so_once_at_start() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
        let generation = content::load_for_world(&folder, "repack-1.02i", None, None)
            .expect("season 1")
            .generation;
        let loot = &generation.game_rules().loot;
        let (drops, zen, vip) = (loot.for_monsters(), loot.for_zen(), &generation.vip);
        let told = |drops, pays_experience| {
            let (warnings, _guard) = capture("mu_world::simulation");
            let built = monster_loot(drops, zen, vip, pays_experience, NonZeroUsize::MIN).is_some();
            let warnings = warnings.lock().expect("warnings").clone();
            (built, warnings)
        };

        assert_eq!(told(drops, true), (true, Vec::new()));
        let (built, warnings) = told(drops, false);
        assert!(built, "the drops are still drawn and counted");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].contains("[progression]") && warnings[0].contains("Zen"),
            "{warnings:?}"
        );
        let (built, warnings) = told(None, false);
        assert!(!built);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("[loot.monsters]"), "{warnings:?}");
    }

    #[tokio::test]
    async fn dropping_the_program_stops_the_world_even_if_the_clock_was_live() {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/mu-world.example.toml");
        let config = config::load(&file).expect("the example configuration should load");
        let mut generation = config.load_generation().expect("the example generation should load");
        let rules = crate::session::GameServices::prepare_rules(&config, &generation).expect("the rules load");
        let simulation = Simulation::start(&config, &mut generation, rules.experience_rule()).expect("starts");
        let mut count = simulation.handle.subscribe_player_count();
        drop(simulation);
        let closed = tokio::time::timeout(Duration::from_secs(2), count.changed()).await;
        assert!(matches!(closed, Ok(Err(_))));
    }
}

fn shop_packets(generation: &Generation) -> std::io::Result<BTreeMap<String, Arc<ShopSnapshot>>> {
    generation
        .shops
        .iter()
        .map(|(key, stock)| {
            let items = stock
                .entries
                .iter()
                .map(|(&slot, entry)| {
                    let definition = generation
                        .items()
                        .validate_instance(&entry.item)
                        .map_err(invalid_shop)?;
                    let item = inventory_bytes(Item {
                        definition,
                        instance: &entry.item,
                    })
                    .map_err(invalid_shop)?;
                    Ok(ContainerItemsItem {
                        slot,
                        item: item.to_vec(),
                    })
                })
                .collect::<std::io::Result<Vec<_>>>()?;
            let packet = ContainerItems { grid: 0, items }.write().map_err(invalid_shop)?;
            Ok((
                key.clone(),
                Arc::new(ShopSnapshot {
                    stock: stock.clone(),
                    packet,
                }),
            ))
        })
        .collect()
}

fn invalid_shop(error: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string())
}
