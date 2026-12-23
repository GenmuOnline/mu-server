mod support;

use std::path::{Path, PathBuf};
use std::{fs, io};

use content::{ContentError, Generation, load_for_database};
use game::skills::SkillEffect;
use game::{ClassKey, Support};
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
fn the_elfs_heal_has_its_published_numbers() {
    let season = season().unwrap();

    let heal = season.skills().find("heal").expect("heal");

    assert_eq!(
        (heal.number, heal.required_level, heal.mana, heal.ag, heal.range),
        (26, 8, 20, 0, 6)
    );
    let SkillEffect::Support(Support::Heal(growth)) = &heal.effect else {
        panic!("{:?}", heal.effect);
    };
    assert_eq!((growth.per_level, growth.energy_divisor.get()), (5, 5));
}

#[test]
fn the_elfs_raises_last_a_minute_and_favor_the_knight() {
    let season = season().unwrap();
    for (key, number, per_level, divisor) in [("greater_defense", 27, 2, 8), ("greater_damage", 28, 3, 7)] {
        let skill = season.skills().find(key).expect(key);
        let SkillEffect::Support(Support::RaiseDefense(raise) | Support::RaiseDamage(raise)) = &skill.effect else {
            panic!("{:?}", skill.effect);
        };

        assert_eq!(skill.number, number, "{key}");
        assert_eq!(
            (raise.growth.per_level, raise.growth.energy_divisor.get()),
            (per_level, divisor)
        );
        assert_eq!(raise.lasting.as_secs(), 60, "{key}");
        assert_eq!(
            raise.class_percents,
            [
                (ClassKey("dark_knight".to_owned()), 110),
                (ClassKey("dark_wizard".to_owned()), 90)
            ]
        );
    }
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
fn the_knights_fortitude_has_its_published_numbers() {
    let season = season().unwrap();

    let skill = season.skills().find("greater_fortitude").expect("greater_fortitude");

    assert_eq!(
        (skill.number, skill.required_level, skill.mana, skill.ag),
        (48, 120, 22, 24)
    );
    let SkillEffect::Support(Support::Fortitude(fortitude)) = &skill.effect else {
        panic!("{:?}", skill.effect);
    };
    assert_eq!((fortitude.base_percent, fortitude.base_seconds), (12, 60));
}

#[test]
fn the_barrier_and_the_shield_defense_have_their_published_numbers() {
    let season = season().unwrap();
    let skill = |key| season.skills().find(key).expect(key);

    let barrier = skill("soul_barrier");
    let SkillEffect::Support(Support::Barrier(numbers)) = &barrier.effect else {
        panic!("{:?}", barrier.effect);
    };
    let guard = skill("defense");
    let SkillEffect::Support(Support::Halving(halving)) = &guard.effect else {
        panic!("{:?}", guard.effect);
    };

    assert_eq!((barrier.number, barrier.mana, barrier.ag), (16, 70, 22));
    assert_eq!((numbers.base_percent, numbers.mana_cost_percent), (5, 2));
    assert_eq!((guard.number, guard.mana, halving.damage_percent), (18, 30, 50));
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
