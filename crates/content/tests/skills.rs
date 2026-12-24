mod support;

use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io};

use content::{ContentError, Generation, load_for_database, load_for_world};
use game::items::Requirements;
use game::skills::SkillEffect::{self, Around, Listed, TargetedThenListed};
use game::skills::SkillKey;
use game::{Barrier, ClassKey, CriticalIncrease, Fortitude, Growth, Halving, Raise, Support};
use support::TestDirectory;

fn season_one() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1")
}

fn season() -> Result<Generation, ContentError> {
    load_for_database(&season_one(), "repack-1.02i", None, None).map(|server| server.generation)
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// A copy of season 1 with one content file changed.
fn changed(file: &str, change: impl FnOnce(String) -> String) -> io::Result<TestDirectory> {
    let directory = TestDirectory::new()?;
    copy(&season_one(), directory.path())?;
    let path = directory.path().join("content").join(file);
    fs::write(&path, change(fs::read_to_string(&path)?))?;
    Ok(directory)
}

/// The message of loading that copy.
fn error_after(file: &str, change: impl FnOnce(String) -> String) -> io::Result<String> {
    let directory = changed(file, change)?;
    Ok(match load_for_database(directory.path(), "repack-1.02i", None, None) {
        Ok(_) => String::from("the generation loaded"),
        Err(error) => error.to_string(),
    })
}

// The D table's level, damage, mana, AG, reach, classes and effect.
#[test]
fn the_loaded_skills_have_their_published_values() {
    let season = season().unwrap();
    let skill = |key| {
        let skill = season.skills().get(key).expect(key);
        let classes: Vec<&str> = skill.classes.iter().map(|class| class.key.0.as_str()).collect();
        (
            (skill.number, skill.required_level, skill.damage),
            (skill.mana, skill.ag, skill.range),
            classes,
            (skill.effect.clone(), skill.equipment_only),
        )
    };
    assert_eq!(
        skill("energy_ball"),
        (
            (17, 2, 3),
            (1, 0, 6),
            vec!["dark_wizard"],
            (SkillEffect::Targeted, false)
        )
    );
    // MyDll also lets a Dark Lord keep Fire Ball, although the scroll refuses that class.
    assert_eq!(
        skill("fire_ball"),
        (
            (4, 5, 8),
            (3, 0, 6),
            vec!["dark_wizard", "magic_gladiator", "dark_lord"],
            (SkillEffect::Targeted, false)
        )
    );
    assert_eq!(
        skill("triple_shot"),
        ((24, 0, 0), (5, 0, 6), vec!["fairy_elf"], (Listed { radius: 8 }, true))
    );
    // The reach is not a column of the table: 1.02i checks it apart (F97).
    let teleport = SkillEffect::Teleport { reach: 8 };
    assert_eq!(
        skill("teleport"),
        ((6, 17, 0), (30, 0, 6), vec!["dark_wizard"], (teleport, false))
    );
    let (found, reach) = season.skills().teleport().expect("teleport");
    assert_eq!((found.number, reach), (6, 8));
}

#[test]
fn a_raise_for_an_unknown_class_is_rejected_with_its_line() {
    let error = error_after("skills.toml", |text| {
        text.replace("dark_knight = 110", "summoner = 110")
    })
    .unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("unknown class \"summoner\""),
        "{error}"
    );
}

#[test]
fn fire_ball_asks_for_its_nominal_energy() {
    let season = season().unwrap();
    assert_eq!(season.skills().get("fire_ball").expect("fire_ball").required_energy, 40);
}

#[test]
fn teleport_asks_for_its_nominal_energy() {
    let season = season().unwrap();
    // 10 x 17 x 4 / 10 + 20, with the factor and level of the skill table.
    assert_eq!(season.skills().get("teleport").expect("teleport").required_energy, 88);
}

#[test]
fn a_skill_without_its_required_energy_is_rejected_with_its_line() {
    let error = error_after("skills.toml", |text| text.replacen("required_energy = 40\n", "", 1)).unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("required_energy"),
        "{error}"
    );
}

/// Key, its number, required level, mana, AG and reach, and the classes that can hold it.
type Row = (&'static str, (u8, u16, u16, u16, u8), &'static [&'static str]);

#[test]
fn every_support_skill_has_the_numbers_and_classes_of_the_table() {
    let season = season().unwrap();
    let table: [Row; 7] = [
        ("soul_barrier", (16, 0, 70, 22, 6), &["dark_wizard"]),
        ("defense", (18, 0, 30, 0, 0), &["dark_knight", "magic_gladiator"]),
        ("heal", (26, 8, 20, 0, 6), &["fairy_elf"]),
        ("greater_defense", (27, 13, 30, 0, 6), &["fairy_elf"]),
        ("greater_damage", (28, 18, 40, 0, 6), &["fairy_elf"]),
        ("greater_fortitude", (48, 120, 22, 24, 0), &["dark_knight"]),
        ("critical_damage_increase", (64, 82, 50, 50, 0), &["dark_lord"]),
    ];
    for (key, numbers, holders) in table {
        let skill = season.skills().get(key).expect(key);
        let allowed: Vec<&str> = season
            .classes
            .iter()
            .filter(|class| skill.allows(&class.key))
            .map(|class| class.key.0.as_str())
            .collect();

        assert_eq!(
            (skill.number, skill.required_level, skill.mana, skill.ag, skill.range),
            numbers,
            "{key}"
        );
        assert_eq!((skill.damage, allowed.as_slice()), (0, holders), "{key}");
    }
}

#[test]
fn the_support_skills_ask_for_their_nominal_energy() {
    let season = season().unwrap();
    for (key, energy) in [
        ("soul_barrier", 20),
        ("defense", 20),
        ("heal", 52),
        ("greater_defense", 72),
        ("greater_damage", 92),
        ("greater_fortitude", 0),
        ("critical_damage_increase", 20),
    ] {
        assert_eq!(season.skills().get(key).expect(key).required_energy, energy, "{key}");
    }
}

#[test]
fn the_support_skills_have_the_numbers_of_the_evidence() {
    let season = season().unwrap();
    let support = |key| match &season.skills().get(key).expect(key).effect {
        SkillEffect::Support(support) => support.clone(),
        other => panic!("{key}: {other:?}"),
    };
    let divisor = |value| NonZeroU16::new(value).unwrap();
    let growth = |per_level, energy| Growth {
        per_level,
        energy_divisor: divisor(energy),
    };
    let raise = |per_level, energy| Raise {
        growth: growth(per_level, energy),
        lasting: Duration::from_secs(60),
        class_percents: vec![
            (ClassKey("dark_knight".to_owned()), 110),
            (ClassKey("dark_wizard".to_owned()), 90),
        ],
    };

    assert_eq!(support("heal"), Support::Heal(growth(5, 5)));
    assert_eq!(support("greater_defense"), Support::RaiseDefense(raise(2, 8)));
    assert_eq!(support("greater_damage"), Support::RaiseDamage(raise(3, 7)));
    assert_eq!(
        support("greater_fortitude"),
        Support::Fortitude(Fortitude {
            base_percent: 12,
            vitality_divisor: divisor(100),
            energy_divisor: divisor(60),
            base_seconds: 60,
            seconds_energy_divisor: divisor(10),
        })
    );
    assert_eq!(
        support("soul_barrier"),
        Support::Barrier(Barrier {
            base_percent: 5,
            agility_divisor: divisor(2000),
            energy_divisor: divisor(900),
            base_seconds: 5,
            seconds_energy_divisor: divisor(100),
            mana_cost_percent: 2,
        })
    );
    assert_eq!(
        support("defense"),
        Support::Halving(Halving {
            damage_percent: 50,
            lasting: Duration::from_secs(4),
            shield_group: 6,
            lowest_shield_number: 4,
        })
    );
    assert_eq!(
        support("critical_damage_increase"),
        Support::CriticalIncrease(CriticalIncrease {
            left_max_percent: 150,
            lasting: Duration::from_secs(60),
        })
    );
}

#[test]
fn an_elf_has_a_skill_for_each_species_she_summons() {
    let season = load_for_world(&season_one(), "repack-1.02i", None, None)
        .unwrap()
        .generation;
    // Number, species, mana and required energy (F88) of the 1.02i table; none costs AG.
    let rows = [
        (30, "summon_goblin", 26, 50, 300),
        (31, "summon_stone_golem", 32, 100, 600),
        (32, "summon_assassin", 21, 150, 900),
        (33, "summon_elite_yeti", 20, 200, 1300),
        (34, "summon_dark_knight", 10, 250, 1700),
        (35, "summon_bali", 150, 300, 2100),
        (36, "summon_soldier", 151, 400, 3000),
    ];
    let elf = ClassKey("fairy_elf".to_owned());
    let knight = ClassKey("dark_knight".to_owned());
    for (number, key, species, mana, energy) in rows {
        let skill = season.skills().get(key).expect(key);
        assert_eq!(
            (skill.number, skill.effect.clone()),
            (number, SkillEffect::Summon { species })
        );
        assert_eq!(skill.required_energy, energy, "{key}");
        assert_eq!(
            (skill.mana, skill.ag, skill.damage, skill.required_level),
            (mana, 0, 0, 0),
            "{key}"
        );
        assert!(skill.allows(&elf) && !skill.allows(&knight), "{key}");
        assert!(season.monsters.iter().any(|kind| kind.number == species), "{key}");
    }
}

#[test]
fn only_the_dark_wizard_is_born_with_a_skill() {
    let season = season().unwrap();
    for class in &season.classes {
        let expected: &[&str] = if class.key == ClassKey("dark_wizard".to_owned()) {
            &["energy_ball"]
        } else {
            &[]
        };
        let born_with: Vec<&str> = class.starting_skills.iter().map(|key| key.0.as_str()).collect();
        assert_eq!(born_with, expected, "{}", class.key.0);
    }
}

#[test]
fn a_character_has_twenty_skill_places() {
    assert_eq!(season().unwrap().skill_places(), 20);
}

#[test]
fn a_repeated_skill_is_rejected_with_its_line() {
    let error = error_after("skills.toml", |text| text.replace("number = 4\n", "number = 17\n")).unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("skill number 17 is repeated"),
        "{error}"
    );
}

#[test]
fn a_malformed_skill_key_is_rejected_with_its_line() {
    let error = error_after("skills.toml", |text| text.replace("\"fire_ball\"", "\"Fire-Ball\"")).unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("skill key \"Fire-Ball\""),
        "{error}"
    );
}

#[test]
fn a_skill_for_an_unknown_class_is_rejected_with_its_line() {
    let error = error_after("skills.toml", |text| text.replace("fairy_elf", "summoner")).unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("unknown class \"summoner\""),
        "{error}"
    );
}

#[test]
fn a_class_cannot_start_with_a_skill_it_cannot_hold() {
    let error = error_after("classes.toml", |text| {
        text.replace(
            "key = \"dark_knight\"\n",
            "key = \"dark_knight\"\nstarting_skills = [\"energy_ball\"]\n",
        )
    })
    .unwrap();
    assert!(
        error.contains("classes.toml:") && error.contains("energy_ball"),
        "{error}"
    );
}

#[test]
fn a_class_cannot_start_with_a_missing_skill() {
    let error = error_after("classes.toml", |text| {
        text.replace("\"energy_ball\"", "\"no_such_skill\"")
    })
    .unwrap();
    assert!(error.contains("unknown skill \"no_such_skill\""), "{error}");
}

#[test]
fn more_places_than_1_02i_keeps_are_rejected() {
    let error = error_after("skills.toml", |text| text.replace("places = 20", "places = 21")).unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("places must not exceed 20"),
        "{error}"
    );
}

#[test]
fn skill_number_zero_is_rejected_because_it_is_an_empty_place() {
    let error = error_after("skills.toml", |text| text.replace("number = 4\n", "number = 0\n")).unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("skill number 0"),
        "{error}"
    );
}

#[test]
fn a_class_cannot_start_with_a_skill_only_equipment_gives() {
    let error = error_after("classes.toml", |text| {
        text.replace(
            "key = \"fairy_elf\"\n",
            "key = \"fairy_elf\"\nstarting_skills = [\"triple_shot\"]\n",
        )
    })
    .unwrap();
    assert!(
        error.contains("classes.toml:") && error.contains("only equipment gives \"triple_shot\""),
        "{error}"
    );
}

#[test]
fn a_repeated_starting_skill_is_named_as_repeated() {
    let error = error_after("classes.toml", |text| {
        text.replace("[\"energy_ball\"]", "[\"energy_ball\", \"energy_ball\"]")
    })
    .unwrap();
    assert!(error.contains("starting skill \"energy_ball\" is repeated"), "{error}");
}

#[test]
fn an_item_with_the_skill_option_must_name_its_skill() {
    let error = error_after("items.toml", |text| text.replace("skill = \"triple_shot\"\n", "")).unwrap();
    assert!(
        error.contains("items.toml:") && error.contains("skill option and a skill"),
        "{error}"
    );
}

#[test]
fn an_item_that_names_a_skill_must_offer_the_option() {
    let error = error_after("items.toml", |text| text.replace("\"skill\", \"luck\"", "\"luck\"")).unwrap();
    assert!(
        error.contains("items.toml:") && error.contains("skill option and a skill"),
        "{error}"
    );
}

#[test]
fn the_short_bow_gives_triple_shot() {
    let season = season().unwrap();
    assert_eq!(
        season.items().get("short_bow").unwrap().skill,
        Some(SkillKey("triple_shot".to_owned()))
    );
    assert_eq!(season.items().get("short_sword").unwrap().skill, None);
}

#[test]
fn the_fire_ball_scroll_teaches_fire_ball_to_its_classes() {
    let season = season().unwrap();
    let scroll = season.items().get("scroll_of_fire_ball").expect("scroll_of_fire_ball");
    let classes: Vec<&str> = scroll.classes.iter().map(|class| class.key.0.as_str()).collect();
    assert_eq!((scroll.client.group, scroll.client.number), (15, 3));
    assert_eq!(scroll.skill, Some(SkillKey("fire_ball".to_owned())));
    assert_eq!(scroll.equip, None);
    assert_eq!(classes, ["dark_wizard", "magic_gladiator"]);
    assert_eq!(scroll.requirements, Requirements::default());
}

#[test]
fn a_scroll_cannot_teach_a_skill_only_equipment_gives() {
    let error = error_after("items.toml", |text| {
        text.replace("skill = \"fire_ball\"", "skill = \"triple_shot\"")
    })
    .unwrap();
    assert!(
        error.contains("items.toml:") && error.contains("only equipment gives"),
        "{error}"
    );
}

#[test]
fn a_scroll_needs_a_class_its_skill_admits() {
    let error = error_after("items.toml", |text| {
        text.replace(
            "classes = [{ key = \"dark_wizard\" }, { key = \"magic_gladiator\" }]\nskill = \"fire_ball\"",
            "classes = [{ key = \"dark_knight\" }]\nskill = \"fire_ball\"",
        )
    })
    .unwrap();
    assert!(
        error.contains("items.toml:") && error.contains("class that its skill admits"),
        "{error}"
    );
}

#[test]
fn a_potion_cannot_also_teach() {
    let error = error_after("items.toml", |text| {
        text.replace(
            "key = \"apple\"\nclient = { group = 14, number = 0 }",
            "key = \"apple\"\nskill = \"fire_ball\"\nclasses = [{ key = \"dark_wizard\" }]\nclient = { group = 14, number = 0 }",
        )
    })
    .unwrap();
    assert!(error.contains("cannot also restore"), "{error}");
}

#[test]
fn an_item_cannot_give_a_missing_skill() {
    let error = error_after("items.toml", |text| {
        text.replace("\"triple_shot\"", "\"no_such_skill\"")
    })
    .unwrap();
    assert!(
        error.contains("items.toml:") && error.contains("unknown skill \"no_such_skill\""),
        "{error}"
    );
}

const ELF: &str = "{ key = \"fairy_elf\" }";
const EVOLVED_ELF: &str = "{ key = \"fairy_elf\", promoted = true }";

#[test]
fn a_skill_of_the_evolved_class_is_out_of_reach_of_the_base_class() {
    let directory = changed("skills.toml", |text| text.replace(ELF, EVOLVED_ELF)).unwrap();
    let season = load_for_database(directory.path(), "repack-1.02i", None, None)
        .unwrap()
        .generation;

    let triple_shot = season.skills().get("triple_shot").unwrap();

    assert!(!triple_shot.allows(&ClassKey("fairy_elf".to_owned())));
}

#[test]
fn a_class_cannot_start_with_a_skill_of_its_evolved_class() {
    let error = error_after("skills.toml", |text| {
        text.replace(
            "{ key = \"dark_wizard\" }]\neffect",
            "{ key = \"dark_wizard\", promoted = true }]\neffect",
        )
    })
    .unwrap();
    assert!(
        error.contains("classes.toml:") && error.contains("energy_ball"),
        "{error}"
    );
}

// The request names no skill number, so two of them could not be told apart.
#[test]
fn a_second_teleport_skill_is_rejected_with_its_line() {
    let error = error_after("skills.toml", |text| {
        text.replace(
            "effect = { around = { radius = 10 } }",
            "effect = { teleport = { reach = 8 } }",
        )
    })
    .unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("only one skill can teleport"),
        "{error}"
    );
}

#[test]
fn a_guard_that_adds_damage_is_rejected_with_its_line() {
    let error = error_after("skills.toml", |text| {
        text.replace("damage_percent = 50", "damage_percent = 101")
    })
    .unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("damage_percent must not exceed 100"),
        "{error}"
    );
}

/// Number, level, damage, mana, AG and range, then the percentage with 300 energy.
fn published(season: &Generation, key: &str) -> ([u16; 6], Option<(u32, u32)>) {
    let Some(skill) = season.skills().get(key) else {
        panic!("missing skill {key}");
    };
    let numbers = [
        skill.number.into(),
        skill.required_level,
        skill.damage,
        skill.mana,
        skill.ag,
        skill.range.into(),
    ];
    let scaling = skill
        .weapon_scaling
        .map(|scaling| (scaling.percent_for(300, false), scaling.percent_for(300, true)));
    (numbers, scaling)
}

#[test]
fn the_weapon_skills_have_their_published_numbers_and_percentages() {
    let season = season().unwrap();
    for (key, numbers) in [
        ("falling_slash", [19, 0, 0, 9, 0, 3]),
        ("lunge", [20, 0, 0, 9, 0, 2]),
        ("uppercut", [21, 0, 0, 8, 0, 2]),
        ("cyclone", [22, 0, 0, 9, 0, 2]),
        ("slash", [23, 0, 0, 10, 0, 2]),
    ] {
        // 200 + 300 / 10, or 300 / 30 for a Magic Gladiator.
        assert_eq!(published(&season, key), (numbers, Some((230, 210))), "{key}");
    }
    assert_eq!(
        published(&season, "death_stab"),
        ([43, 160, 70, 15, 12, 2], Some((260, 260)))
    );
}

#[test]
fn a_critical_increase_that_lowers_the_damage_is_rejected_with_its_line() {
    let error = error_after("skills.toml", |text| {
        text.replace("left_max_percent = 150", "left_max_percent = 99")
    })
    .unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("left_max_percent must be at least 100"),
        "{error}"
    );
}

#[test]
fn a_generation_without_a_teleport_skill_loads() {
    let directory = changed("skills.toml", |text| {
        text.replace("effect = { teleport = { reach = 8 } }", "effect = \"targeted\"")
    })
    .unwrap();
    let loaded = load_for_database(directory.path(), "repack-1.02i", None, None)
        .unwrap()
        .generation;
    assert!(loaded.skills().teleport().is_none());
}

#[test]
fn a_support_that_would_practically_never_end_is_rejected() {
    let error = error_after("skills.toml", |text| {
        text.replacen("seconds = 60,", "seconds = 65536,", 1)
    })
    .unwrap();
    assert!(error.contains("skills.toml:") && error.contains("65536"), "{error}");
}

#[test]
fn death_stab_is_out_of_reach_of_a_knight_who_has_not_evolved() {
    let season = season().unwrap();
    let death_stab = season.skills().get("death_stab").unwrap();

    assert!(!death_stab.allows(&ClassKey("dark_knight".to_owned())));
}

#[test]
fn a_skill_can_reach_twenty_five_cells_and_no_farther() {
    let at = |range| error_after("skills.toml", move |text| text.replace("range = 3\n", range)).unwrap();

    assert_eq!(at("range = 25\n"), "the generation loaded");
    let error = at("range = 26\n");
    assert!(error.contains("skills.toml:") && error.contains("range"), "{error}");
}

#[test]
fn the_area_skills_have_their_published_numbers_and_reach() {
    let season = season().unwrap();
    // Number, level, damage, mana, AG and range, then how the targets are chosen.
    let table: [(&str, [u16; 6], SkillEffect); 17] = [
        ("flame", [5, 35, 25, 50, 0, 6], Listed { radius: 2 }),
        ("twister", [8, 40, 35, 60, 0, 6], Listed { radius: 2 }),
        ("evil_spirit", [9, 50, 45, 90, 0, 6], Listed { radius: 8 }),
        ("hellfire", [10, 60, 120, 160, 0, 0], Listed { radius: 3 }),
        ("aqua_beam", [12, 74, 80, 140, 0, 6], Listed { radius: 8 }),
        ("cometfall", [13, 80, 70, 150, 0, 3], TargetedThenListed { radius: 2 }),
        ("inferno", [14, 88, 100, 200, 0, 0], Listed { radius: 3 }),
        ("decay", [38, 96, 95, 110, 7, 6], Around { radius: 4 }),
        ("ice_storm", [39, 93, 80, 100, 5, 6], Around { radius: 4 }),
        ("nova", [40, 100, 250, 180, 45, 10], Around { radius: 10 }),
        ("twisting_slash", [41, 80, 50, 10, 10, 4], Around { radius: 4 }),
        ("rageful_blow", [42, 170, 60, 25, 20, 3], Around { radius: 4 }),
        ("ice_arrow", [51, 0, 105, 10, 12, 8], TargetedThenListed { radius: 10 }),
        ("penetration", [52, 130, 70, 7, 9, 6], Listed { radius: 8 }),
        ("fire_slash", [55, 0, 75, 15, 20, 2], Listed { radius: 4 }),
        ("power_slash", [56, 0, 90, 25, 8, 10], Around { radius: 5 }),
        ("electric_spike", [65, 92, 250, 100, 50, 10], Around { radius: 4 }),
    ];
    for (key, numbers, effect) in table {
        assert_eq!(published(&season, key).0, numbers, "{key}");
        assert_eq!(
            season.skills().get(key).map(|skill| skill.effect.clone()),
            Some(effect),
            "{key}"
        );
    }
    let triple_shot = season.skills().get("triple_shot").map(|skill| skill.effect.clone());
    assert_eq!(triple_shot, Some(Listed { radius: 8 }));
}

#[test]
fn the_area_skills_ask_for_their_nominal_energy() {
    let season = season().unwrap();
    // Factor x level x 4 / 10 + 20 of the skill table; 41, 42, 51, 52 and 55 are forced to zero.
    for (key, energy) in [
        ("flame", 160),
        ("twister", 180),
        ("evil_spirit", 220),
        ("hellfire", 260),
        ("aqua_beam", 345),
        ("cometfall", 436),
        ("inferno", 548),
        ("decay", 404),
        ("ice_storm", 392),
        ("nova", 620),
        ("twisting_slash", 0),
        ("rageful_blow", 0),
        ("ice_arrow", 0),
        ("penetration", 0),
        ("fire_slash", 0),
        ("power_slash", 20),
        ("electric_spike", 719),
    ] {
        assert_eq!(season.skills().get(key).expect(key).required_energy, energy, "{key}");
    }
}

#[test]
fn only_the_bow_skills_take_ammunition() {
    let season = season().unwrap();
    let mut shooting: Vec<u8> = season
        .skills()
        .kinds()
        .filter(|skill| skill.shoots)
        .map(|skill| skill.number)
        .collect();
    shooting.sort_unstable();
    assert_eq!(shooting, [24, 51, 52]);
}

#[test]
fn the_area_weapon_skills_have_their_published_percentages() {
    let season = season().unwrap();
    // Percentage with 300 energy, then the same for a Magic Gladiator.
    for (key, percentages) in [
        ("twisting_slash", (230, 210)),
        ("rageful_blow", (270, 270)),
        ("ice_arrow", (200, 200)),
        ("penetration", (250, 250)),
        ("fire_slash", (240, 240)),
        ("power_slash", (240, 240)),
        ("electric_spike", (240, 240)),
    ] {
        assert_eq!(published(&season, key).1, Some(percentages), "{key}");
    }
    assert_eq!(published(&season, "triple_shot").1, None);
}

#[test]
fn nobody_of_a_base_class_holds_a_skill_of_the_evolved_one() {
    let season = season().unwrap();
    for (key, class) in [
        ("decay", "dark_wizard"),
        ("ice_storm", "dark_wizard"),
        ("nova", "dark_wizard"),
        ("rageful_blow", "dark_knight"),
        ("ice_arrow", "fairy_elf"),
    ] {
        let allows = season
            .skills()
            .get(key)
            .map(|skill| skill.allows(&ClassKey(class.to_owned())));
        assert_eq!(allows, Some(false), "{key}");
    }
}

#[test]
fn an_area_skill_whose_radius_reaches_nothing_or_too_far_is_rejected_with_its_line() {
    for radius in ["radius = 0 }", "radius = 26 }"] {
        let error = error_after("skills.toml", move |text| text.replacen("radius = 4 }", radius, 1)).unwrap();
        assert!(error.contains("skills.toml:") && error.contains("radius"), "{error}");
    }
}
