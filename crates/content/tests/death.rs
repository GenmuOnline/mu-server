//! The death rules a world gets from the repack profile and its overrides.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use std::num::NonZeroU32;

use game::{Cell, DeathRules, Dice, ExperienceBand, MapNumber, Reputation, Terrain};

fn season_one() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1")
}

fn load(settings: Option<&Path>) -> Result<content::Generation, content::ContentError> {
    content::load_for_database(&season_one(), "repack-1.02i", settings, None).map(|server| server.generation)
}

fn with_settings(name: &str, text: &str) -> Result<content::Generation, content::ContentError> {
    let path = std::env::temp_dir().join(format!("mu-death-{}-{name}.toml", std::process::id()));
    fs::write(&path, text).unwrap_or_else(|e| panic!("writing {path:?}: {e}"));
    let loaded = load(Some(&path));
    fs::remove_file(&path).unwrap_or_else(|e| panic!("removing {path:?}: {e}"));
    loaded
}

fn repack() -> DeathRules {
    load(None)
        .unwrap_or_else(|e| panic!("invalid season: {e}"))
        .game_rules()
        .death
        .clone()
        .unwrap_or_else(|| panic!("missing repack death rules"))
}

struct Scripted(Vec<(u32, u32)>);

impl Dice for Scripted {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        let (expected, value) = self.0.remove(0);
        assert_eq!(sides.get(), expected);
        value
    }
}

// Experience points lost per hundred of the band, then Zen lost out of 10,000.
fn losses(rules: &DeathRules, rank: Reputation, level: u16) -> (u64, u64) {
    let penalty = rules.penalty(rank);
    let band = ExperienceBand {
        floor: 0,
        ceiling: 10_000,
    };
    let experience = 10_000 - penalty.experience_after_death(level, 10_000, band);
    let zen = 10_000 - penalty.carried_zen_after_death(level, 10_000);
    (experience / 100, zen / 100)
}

#[test]
fn a_loaded_common_character_pays_the_hero_numbers() {
    let rules = repack();
    let loaded = rules.rank_on_load(Reputation::Commoner);
    assert_eq!(loaded, Reputation::Hero);
    assert_eq!(losses(&rules, loaded, 50), (2, 1));
    assert_eq!(rules.penalty(loaded).item_drop.unwrap().one_in.get(), 32);
}

#[test]
fn rank_three_reached_during_the_session_pays_its_own_row() {
    let rules = repack();
    for (level, percent) in [(5, 0), (6, 4), (150, 4), (151, 3), (221, 2), (300, 1)] {
        assert_eq!(losses(&rules, Reputation::Commoner, level).0, percent, "level {level}");
    }
    assert_eq!(rules.penalty(Reputation::Commoner).item_drop.unwrap().one_in.get(), 16);
}

#[test]
fn player_killers_lose_more_experience_and_the_same_zen() {
    let rules = repack();
    for (rank, percents) in [
        (Reputation::GreatHero, [2, 2, 1, 1]),
        (Reputation::Warned, [6, 5, 4, 3]),
        (Reputation::Outlaw, [8, 7, 5, 4]),
        (Reputation::Murderer, [10, 8, 6, 5]),
    ] {
        for (level, percent) in [150, 151, 221, 300].into_iter().zip(percents) {
            assert_eq!(losses(&rules, rank, level).0, percent, "{rank:?} at level {level}");
        }
        assert_eq!(losses(&rules, rank, 150).1, 2);
    }
}

#[test]
fn the_item_divisor_follows_the_rank() {
    let rules = repack();
    for (rank, one_in, equipment_attempts) in [
        (Reputation::GreatHero, 64, 0),
        (Reputation::Hero, 32, 0),
        (Reputation::Commoner, 16, 0),
        (Reputation::Warned, 8, 24),
        (Reputation::Outlaw, 4, 24),
        (Reputation::Murderer, 2, 24),
    ] {
        let drop = rules.penalty(rank).item_drop.unwrap();
        assert_eq!(
            (drop.one_in.get(), drop.equipment_attempts),
            (one_in, equipment_attempts),
            "{rank:?}"
        );
        assert_eq!(drop.backpack_attempts, 64);
    }
}

fn zen_lost(rules: &DeathRules, level: u16) -> u64 {
    let penalty = rules.penalty(rules.rank_on_load(Reputation::Commoner));
    10_000 - penalty.carried_zen_after_death(level, 10_000)
}

#[test]
fn the_repack_takes_backpack_zen_by_level() {
    let rules = repack();
    for (level, lost) in [(50, 100), (100, 200), (200, 0), (201, 300)] {
        assert_eq!(zen_lost(&rules, level), lost, "level {level}");
    }
}

#[test]
fn a_world_can_disable_the_zen_loss_of_a_rank() {
    let generation = with_settings(
        "free",
        "[death.ranks.hero]\nexperience = []\nzen = [{ from_level = 1, percent = 0 }]\n\
         item_one_in = 0\nequipment_attempts = 0\nbackpack_attempts = 0\n",
    )
    .unwrap();
    assert_eq!(zen_lost(generation.game_rules().death.as_ref().unwrap(), 50), 0);
}

#[test]
fn the_vault_cannot_be_charged_with_a_flag() {
    let error = with_settings(
        "vault",
        "[death.ranks.hero]\nexperience = []\nzen = []\nvault_zen = true\n\
         item_one_in = 0\nequipment_attempts = 0\nbackpack_attempts = 0\n",
    )
    .unwrap_err();
    assert!(error.to_string().contains("vault_zen"), "{error}");
}

fn main_vault_lost(rules: &DeathRules, rank: Reputation) -> u64 {
    10_000 - rules.penalty(rank).main_vault_zen_after_death(50, 10_000)
}

#[test]
fn the_repack_takes_no_vault_zen() {
    let rules = repack();
    for rank in [
        Reputation::GreatHero,
        Reputation::Hero,
        Reputation::Commoner,
        Reputation::Warned,
        Reputation::Outlaw,
        Reputation::Murderer,
    ] {
        assert_eq!(main_vault_lost(&rules, rank), 0, "{rank:?}");
    }
}

#[test]
fn a_world_can_charge_the_main_vault_for_one_rank() {
    let generation = with_settings(
        "mainvault",
        "[death.ranks.hero]\nexperience = []\nzen = []\nmain_vault_zen = [{ from_level = 1, percent = 5 }]\n\
         item_one_in = 0\nequipment_attempts = 0\nbackpack_attempts = 0\n",
    )
    .unwrap();
    let rules = generation.game_rules().death.as_ref().unwrap();
    assert_eq!(main_vault_lost(rules, Reputation::Hero), 500);
    assert_eq!(zen_lost(rules, 50), 0);
    assert_eq!(main_vault_lost(rules, Reputation::Warned), 0);
}

#[test]
fn a_main_vault_percentage_over_one_hundred_is_rejected_with_its_field() {
    let error = with_settings(
        "mainvaultover",
        "[death.ranks.hero]\nexperience = []\nzen = []\nmain_vault_zen = [{ from_level = 1, percent = 101 }]\n\
         item_one_in = 0\nequipment_attempts = 0\nbackpack_attempts = 0\n",
    )
    .unwrap_err();
    assert!(error.to_string().contains("death.ranks.hero.main_vault_zen"), "{error}");
}

#[test]
fn a_zen_percentage_over_one_hundred_is_rejected() {
    let error = with_settings(
        "zenover",
        "[death.ranks.warned]\nexperience = []\nzen = [{ from_level = 1, percent = 101 }]\n\
         item_one_in = 0\nequipment_attempts = 0\nbackpack_attempts = 0\n",
    )
    .unwrap_err();
    assert!(error.to_string().contains("death.ranks.warned.zen"), "{error}");
}

#[test]
fn a_world_can_turn_the_hero_system_off() {
    let generation = with_settings("hero", "[death]\nhero_system = false\n").unwrap();
    let rules = generation.game_rules().death.as_ref().unwrap();
    assert_eq!(rules.rank_on_load(Reputation::Commoner), Reputation::Commoner);
}

#[test]
fn the_right_and_bottom_cells_of_the_original_rectangles_can_be_drawn() {
    let rules = repack();
    let open = Terrain::new(Box::new([0; 65_536]));
    let fell = Cell { x: 1, y: 1 };
    let mut dice = Scripted(vec![(21, 20), (21, 20), (13, 12), (24, 23)]);
    let lorencia = rules.respawn_cell(MapNumber(0), &open, fell, &mut dice);
    assert_eq!(lorencia, Cell { x: 150, y: 136 });
    let noria = rules.respawn_cell(MapNumber(3), &open, fell, &mut dice);
    assert_eq!(noria, Cell { x: 186, y: 124 });
}

#[test]
fn respawning_waits_five_seconds_in_the_areas_of_lorencia_and_noria() {
    let rules = repack();
    assert_eq!(rules.respawn_after, Duration::from_secs(5));
    assert_eq!(rules.respawn_pulse_milliseconds.get(), 1_000);
    assert_eq!(rules.respawn_attempts, 50);
    assert_eq!(
        rules.respawn_areas.keys().copied().collect::<Vec<_>>(),
        [MapNumber(0), MapNumber(3)]
    );
}

#[test]
fn a_world_can_bring_every_number_of_a_rank_to_zero() {
    let generation = with_settings(
        "zero",
        "[death.ranks.commoner]\nexperience = []\nzen = []\n\
         item_one_in = 0\nequipment_attempts = 0\nbackpack_attempts = 0\n",
    )
    .unwrap();
    let rules = generation.game_rules().death.as_ref().unwrap();
    assert_eq!(losses(rules, Reputation::Commoner, 250), (0, 0));
    assert!(rules.penalty(Reputation::Commoner).item_drop.is_none());
    assert_eq!(losses(rules, Reputation::Hero, 250), (1, 3));
}

#[test]
fn a_percentage_over_one_hundred_is_rejected_with_its_field() {
    let error = with_settings(
        "over",
        "[death.ranks.commoner]\nexperience = [{ from_level = 6, percent = 101 }]\nzen = []\n\
         item_one_in = 0\nequipment_attempts = 0\nbackpack_attempts = 0\n",
    )
    .unwrap_err();
    assert!(error.to_string().contains("death.ranks.commoner.experience"), "{error}");
}

#[test]
fn an_unknown_rank_is_rejected() {
    let error = with_settings(
        "rank",
        "[death.ranks.villain]\nexperience = []\nzen = []\n\
         item_one_in = 0\nequipment_attempts = 0\nbackpack_attempts = 0\n",
    )
    .unwrap_err();
    assert!(error.to_string().contains("villain"), "{error}");
}

#[test]
fn every_enabled_map_needs_a_respawn_area() {
    let error = with_settings(
        "areas",
        "[death]\nrespawn_areas = [{ map = 0, from = [130, 116], to = [150, 136] }]\n",
    )
    .unwrap_err();
    assert!(error.to_string().contains("respawn area for map 3"), "{error}");
}

#[test]
fn a_pvp_death_rolls_the_victim_divisor_before_vetoing_a_warned_killer() {
    let rules = repack();
    for (victim, divisor) in [
        (Reputation::GreatHero, 64),
        (rules.rank_on_load(Reputation::Commoner), 32),
        (Reputation::Commoner, 16),
        (Reputation::Warned, 8),
        (Reputation::Outlaw, 4),
        (Reputation::Murderer, 2),
    ] {
        let mut dice = Scripted(vec![(divisor, 0)]);
        assert!(
            rules
                .roll_pvp_item(MapNumber(0), victim, Reputation::Warned, &mut dice)
                .is_none()
        );
        assert!(dice.0.is_empty());

        let mut dice = Scripted(vec![(divisor, 0)]);
        let drop = rules
            .roll_pvp_item(MapNumber(3), victim, Reputation::Commoner, &mut dice)
            .expect("a common killer allows the item");
        assert_eq!(drop.one_in.get(), divisor);
        assert!(dice.0.is_empty());
    }
}

#[test]
fn pvp_item_loss_is_only_enabled_on_the_profiles_common_maps() {
    let mut dice = Scripted(vec![]);
    assert!(
        repack()
            .roll_pvp_item(MapNumber(9), Reputation::Hero, Reputation::Commoner, &mut dice)
            .is_none()
    );
}

#[test]
fn a_world_can_allow_item_drops_even_when_the_killer_is_warned() {
    let settings = "[death.pvp_item_drop]\npk_item_drop = true\nmaps = [0, 3]\n";
    let generation = with_settings("allow-pk-item-drop", settings).expect("world death override");
    let rules = generation.game_rules().death.as_ref().expect("death rules");
    let mut dice = Scripted(vec![(32, 0)]);
    assert!(
        rules
            .roll_pvp_item(MapNumber(0), Reputation::Hero, Reputation::Warned, &mut dice)
            .is_some()
    );
}
