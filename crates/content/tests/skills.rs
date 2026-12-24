mod support;

use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io};

use content::{ContentError, Generation, load_for_database};
use game::skills::SkillEffect;
use game::{Barrier, ClassKey, CriticalIncrease, Fortitude, Growth, Halving, Raise, Support};
use support::TestDirectory;

fn season_one() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1")
}

fn season() -> Result<Generation, ContentError> {
    load_for_database(&season_one(), "repack-1.02i", None, None)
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

#[test]
fn energy_ball_and_fire_ball_have_their_published_numbers() {
    let season = season().unwrap();
    let skill = |key| {
        let skill = season.skills().find(key).expect(key);
        (
            skill.number,
            skill.required_level,
            skill.damage,
            skill.mana,
            skill.range,
        )
    };
    assert_eq!(skill("energy_ball"), (17, 2, 3, 1, 6));
    assert_eq!(skill("fire_ball"), (4, 5, 8, 3, 6));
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
        let skill = season.skills().find(key).expect(key);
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
fn the_support_skills_have_the_numbers_of_the_evidence() {
    let season = season().unwrap();
    let support = |key| match &season.skills().find(key).expect(key).effect {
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
fn only_the_dark_wizard_is_born_with_a_skill() {
    let season = season().unwrap();
    for class in &season.classes {
        let expected: &[u8] = if class.key == ClassKey("dark_wizard".to_owned()) {
            &[17]
        } else {
            &[]
        };
        assert_eq!(class.starting_skills, expected, "{}", class.key.0);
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
    let error = error_after("classes.toml", |text| text.replace("\"energy_ball\"", "\"nova\"")).unwrap();
    assert!(error.contains("unknown skill \"nova\""), "{error}");
}

#[test]
fn places_the_skill_list_message_cannot_carry_are_rejected() {
    let error = error_after("skills.toml", |text| text.replace("places = 20", "places = 84")).unwrap();
    assert!(error.contains("skills.toml:") && error.contains("places"), "{error}");
}

#[test]
fn the_short_bow_gives_triple_shot() {
    let season = season().unwrap();
    assert_eq!(season.items().get("short_bow").unwrap().skill, Some(24));
    assert_eq!(season.items().get("short_sword").unwrap().skill, None);
}

#[test]
fn an_item_cannot_give_a_missing_skill() {
    let error = error_after("items.toml", |text| text.replace("\"triple_shot\"", "\"nova\"")).unwrap();
    assert!(
        error.contains("items.toml:") && error.contains("unknown skill \"nova\""),
        "{error}"
    );
}

const ELF: &str = "{ key = \"fairy_elf\" }";
const EVOLVED_ELF: &str = "{ key = \"fairy_elf\", promoted = true }";

#[test]
fn a_skill_of_the_evolved_class_is_out_of_reach_of_the_base_class() {
    let directory = changed("skills.toml", |text| text.replace(ELF, EVOLVED_ELF)).unwrap();
    let season = load_for_database(directory.path(), "repack-1.02i", None, None).unwrap();

    let triple_shot = season.skills().find("triple_shot").unwrap();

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
fn a_support_that_would_practically_never_end_is_rejected() {
    let error = error_after("skills.toml", |text| {
        text.replacen("seconds = 60,", "seconds = 65536,", 1)
    })
    .unwrap();
    assert!(error.contains("skills.toml:") && error.contains("65536"), "{error}");
}
