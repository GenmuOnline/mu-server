mod support;

use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::{fs, io};

use content::{ContentError, Generation, load_for_database, load_for_world};
use game::items::{ItemSkill, Requirements};
use game::skills::{Element, Quantity, SkillAction, SkillDamage, SkillKey, SkillRequirements, SkillTarget, Terms};
use game::{Barrier, ClassKey, CriticalIncrease, Fortitude, Halving, Raise, Support};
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

// The skill table of docs/specs/habilidades.md.
#[test]
fn the_loaded_skills_have_their_published_values() {
    let season = season().unwrap();
    let skill = |key| {
        let skill = season.skills().get(key).expect(key);
        let classes: Vec<(&str, bool)> = skill
            .classes
            .iter()
            .map(|class| (class.key.0.as_str(), class.promoted))
            .collect();
        (
            (skill.client.number, skill.mana, skill.ag, skill.range),
            classes,
            skill.requires,
            (skill.target, skill.action.clone()),
        )
    };
    let magic = |base, element| SkillAction::Damage(SkillDamage::Magic { base, element });
    assert_eq!(
        skill("energy_ball"),
        (
            (17, 1, 0, 6),
            vec![("dark_wizard", false), ("magic_gladiator", false)],
            SkillRequirements::default(),
            (SkillTarget::Enemy, magic(3, None))
        )
    );
    // MyDll also lets a Dark Lord keep Fire Ball, although the scroll refuses that class.
    assert_eq!(
        skill("fire_ball"),
        (
            (4, 3, 0, 6),
            vec![("dark_wizard", false), ("magic_gladiator", false), ("dark_lord", false)],
            SkillRequirements {
                energy: 40,
                ..SkillRequirements::default()
            },
            (SkillTarget::Enemy, magic(8, Some(Element::Fire)))
        )
    );
    assert_eq!(
        skill("triple_shot"),
        (
            (24, 5, 0, 6),
            vec![("fairy_elf", false)],
            SkillRequirements::default(),
            (
                SkillTarget::Listed { radius: 8 },
                SkillAction::Damage(SkillDamage::Bow {
                    percent: 100,
                    element: None
                })
            )
        )
    );
}

// The reach is not a column of the table: 1.02i checks it apart (F97).
#[test]
fn teleport_has_its_published_values() {
    let season = season().unwrap();
    let skill = season.skills().get("teleport").expect("teleport");
    let classes: Vec<(&str, bool)> = skill
        .classes
        .iter()
        .map(|class| (class.key.0.as_str(), class.promoted))
        .collect();
    assert_eq!((skill.client.number, skill.mana, skill.ag, skill.range), (6, 30, 0, 6));
    assert_eq!(classes, [("dark_wizard", false)]);
    assert_eq!(
        skill.requires,
        SkillRequirements {
            energy: 88,
            ..SkillRequirements::default()
        }
    );
    assert_eq!(
        (skill.target, &skill.action),
        (SkillTarget::Cell, &SkillAction::Teleport { reach: 8 })
    );
    let (found, reach) = season.skills().teleport().expect("teleport");
    assert_eq!((found.client.number, reach), (6, 8));
}

// Energy and mana are the client's (docs/specs/habilidades.md); none costs AG.
#[test]
fn an_elf_has_a_skill_for_each_monster_she_summons() {
    let season = load_for_world(&season_one(), "repack-1.02i", None, None)
        .map(|server| server.generation)
        .unwrap();
    let rows = [
        (30, "summon_goblin", ("goblin", 26), 40, 30),
        (31, "summon_stone_golem", ("stone_golem", 32), 70, 60),
        (32, "summon_assassin", ("assassin", 21), 110, 90),
        (33, "summon_elite_yeti", ("elite_yeti", 20), 160, 130),
        (34, "summon_dark_knight", ("dark_knight", 10), 200, 170),
        (35, "summon_bali", ("bali", 150), 250, 210),
        (36, "summon_soldier", ("soldier", 151), 350, 300),
    ];
    let elf = ClassKey("fairy_elf".to_owned());
    let knight = ClassKey("dark_knight".to_owned());
    for (number, key, (monster, species), mana, energy) in rows {
        let skill = season.skills().get(key).expect(key);
        let summons = SkillAction::Summon {
            monster: monster.to_owned(),
        };
        assert_eq!(
            (skill.client.number, skill.target, &skill.action),
            (number, SkillTarget::Caster, &summons)
        );
        let requires = SkillRequirements {
            energy,
            ..SkillRequirements::default()
        };
        assert_eq!(
            (skill.mana, skill.ag, skill.range, skill.requires),
            (mana, 0, 0, requires),
            "{key}"
        );
        assert!(skill.allows(&elf) && !skill.allows(&knight), "{key}");
        let answers = season.monsters.iter().find(|kind| kind.key == monster).expect(monster);
        assert_eq!(answers.number, species, "{key}");
    }
}

#[test]
fn a_summon_that_takes_another_target_is_rejected_with_its_line() {
    let error = error_after("skills.toml", |text| {
        format!(
            "{text}\n[skills.stray_summon]\nclient = {{ number = 200 }}\nclasses = [\"fairy_elf\"]\n\
             target = {{ kind = \"enemy\" }}\nsummons = \"goblin\"\n"
        )
    })
    .unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("a summon needs target kind \"self\""),
        "{error}"
    );
}

/// Season 1 with one more summon skill, which names this monster.
fn with_stray_summon(monster: &str) -> impl FnOnce(String) -> String {
    let stray = format!(
        "[skills.stray_summon]\nclient = {{ number = 200 }}\nclasses = [\"fairy_elf\"]\n\
         target = {{ kind = \"self\" }}\nsummons = \"{monster}\"\n"
    );
    move |text| format!("{text}\n{stray}")
}

#[test]
fn a_summon_of_a_malformed_monster_key_is_rejected_with_its_skill_and_field() {
    for monster in ["", "Goblin", "my-assassin", "goblin "] {
        let error = error_after("skills.toml", with_stray_summon(monster)).unwrap();

        assert!(
            error.contains("skills.toml:")
                && error.contains("\"stray_summon\"")
                && error.contains("summons")
                && error.contains(&format!("{monster:?}")),
            "{error}"
        );
    }
}

#[test]
fn a_summon_takes_any_key_a_monster_can_have() {
    for monster in ["my_assassin", "9_lives", "_guard"] {
        let error = error_after("skills.toml", with_stray_summon(monster)).unwrap();

        assert_eq!(error, "the generation loaded", "{monster:?}");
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
    let error = error_after("skills.toml", |text| text.replace("number = 4 ", "number = 17 ")).unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("skill number 17 is repeated"),
        "{error}"
    );
}

#[test]
fn a_malformed_skill_key_is_rejected_with_its_line() {
    let error = error_after("skills.toml", |text| {
        text.replace("[skills.fire_ball]", "[skills.\"Fire-Ball\"]")
    })
    .unwrap();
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
    let error = error_after("skills.toml", |text| text.replace("number = 4 ", "number = 0 ")).unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("skill number 0"),
        "{error}"
    );
}

// Whether a skill is learned follows from who gives it, so a starting class is enough.
#[test]
fn a_class_can_start_with_a_skill_an_item_also_gives() {
    let directory = changed("classes.toml", |text| {
        text.replace(
            "key = \"fairy_elf\"\n",
            "key = \"fairy_elf\"\nstarting_skills = [\"triple_shot\"]\n",
        )
    })
    .unwrap();

    let season = load_for_database(directory.path(), "repack-1.02i", None, None)
        .map(|server| server.generation)
        .unwrap();

    let elf = season.classes.iter().find(|class| class.key.0 == "fairy_elf").unwrap();
    assert_eq!(elf.starting_skills, [SkillKey("triple_shot".to_owned())]);
}

#[test]
fn the_old_equipment_only_field_is_rejected_with_its_line() {
    let error = error_after("skills.toml", |text| {
        text.replace(
            "client = { number = 24 }",
            "client = { number = 24 }\nequipment_only = true",
        )
    })
    .unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("equipment_only"),
        "{error}"
    );
}

#[test]
fn a_skill_that_reaches_several_must_say_its_radius() {
    let error = error_after("skills.toml", |text| text.replace(", radius = 8", "")).unwrap();
    assert!(error.contains("skills.toml:") && error.contains("radius"), "{error}");
}

#[test]
fn a_skill_with_one_target_cannot_have_a_radius() {
    let error = error_after("skills.toml", |text| {
        text.replace("kind = \"enemy\" }", "kind = \"enemy\", radius = 2 }")
    })
    .unwrap();
    assert!(error.contains("skills.toml:") && error.contains("radius"), "{error}");
}

#[test]
fn a_magic_skill_cannot_also_multiply_the_weapon() {
    let error = error_after("skills.toml", |text| {
        text.replace("base = 3 }", "base = 3, percent = 100 }")
    })
    .unwrap();
    assert!(error.contains("skills.toml:") && error.contains("percent"), "{error}");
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
    let error = error_after("items.toml", |text| {
        text.replace("grants_skill = \"triple_shot\"\n", "").replace(
            "options = [\"luck\", \"additional_damage\", \"excellent_weapon\"]\n\n[items.short_sword]",
            "options = [\"skill\", \"luck\", \"additional_damage\", \"excellent_weapon\"]\n\n[items.short_sword]",
        )
    })
    .unwrap();
    assert!(
        error.contains("items.toml:") && error.contains("skill option and a skill"),
        "{error}"
    );
}

#[test]
fn the_granted_skill_enables_the_skill_option() {
    let season = season().unwrap();
    let bow = season.items().get("short_bow").unwrap();
    assert!(bow.options.contains(&game::items::OptionKind::Skill));
}

#[test]
fn the_short_bow_gives_triple_shot() {
    let season = season().unwrap();
    assert_eq!(
        season.items().get("short_bow").unwrap().skill,
        Some(ItemSkill::Grants(SkillKey("triple_shot".to_owned())))
    );
    assert_eq!(season.items().get("short_sword").unwrap().skill, None);
}

#[test]
fn the_fire_ball_scroll_teaches_fire_ball_to_its_classes() {
    let season = season().unwrap();
    let scroll = season.items().get("scroll_of_fire_ball").expect("scroll_of_fire_ball");
    let classes: Vec<&str> = scroll.classes.iter().map(|class| class.key.0.as_str()).collect();
    assert_eq!((scroll.client.group, scroll.client.number), (15, 3));
    assert_eq!(scroll.skill, Some(ItemSkill::Teaches(SkillKey("fire_ball".to_owned()))));
    assert_eq!(scroll.equip, None);
    assert_eq!(classes, ["dark_wizard", "magic_gladiator"]);
    assert_eq!(scroll.requirements, Requirements::default());
}

#[test]
fn a_weapon_cannot_teach_a_skill() {
    let error = error_after("items.toml", |text| {
        text.replacen("grants_skill = \"triple_shot\"", "teaches_skill = \"triple_shot\"", 1)
    })
    .unwrap();
    assert!(
        error.contains("items.toml:") && error.contains("\"short_bow\"") && error.contains("teaches_skill"),
        "{error}"
    );
}

#[test]
fn a_scroll_cannot_grant_a_skill() {
    let error = error_after("items.toml", |text| {
        text.replacen("teaches_skill = \"fire_ball\"", "grants_skill = \"fire_ball\"", 1)
    })
    .unwrap();
    assert!(
        error.contains("items.toml:") && error.contains("\"scroll_of_fire_ball\"") && error.contains("grants_skill"),
        "{error}"
    );
}

// The requirements live in the skill, so ones written on the item would be silently ignored.
#[test]
fn a_scroll_cannot_carry_requirements_of_its_own() {
    let error = error_after("items.toml", |text| {
        text.replacen(
            "teaches_skill = \"fire_ball\"",
            "teaches_skill = \"fire_ball\"\nrequires = { energy_factor = 100 }",
            1,
        )
    })
    .unwrap();
    assert!(
        error.contains("items.toml:") && error.contains("\"scroll_of_fire_ball\"") && error.contains("requires"),
        "{error}"
    );
}

// Nobody is promoted yet, but the data of an evolved skill may arrive before the evolution.
#[test]
fn a_scroll_can_teach_a_skill_that_asks_for_the_evolution() {
    let outcome = error_after("skills.toml", |text| {
        text.replace(
            r#"["dark_wizard", "magic_gladiator", "dark_lord"]"#,
            r#"["soul_master"]"#,
        )
    })
    .unwrap();
    assert_eq!(outcome, "the generation loaded");
}

#[test]
fn a_scroll_needs_a_class_its_skill_admits() {
    let error = error_after("items.toml", |text| {
        text.replace(
            "classes = [\"dark_wizard\", \"magic_gladiator\"]\nteaches_skill = \"fire_ball\"",
            "classes = [\"dark_knight\"]\nteaches_skill = \"fire_ball\"",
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
            "[items.apple]\nclient = { group = 14, number = 0 }",
            "[items.apple]\nteaches_skill = \"fire_ball\"\nclasses = [\"dark_wizard\"]\nclient = { group = 14, number = 0 }",
        )
    })
    .unwrap();
    assert!(error.contains("cannot also restore"), "{error}");
}

#[test]
fn a_reload_cannot_make_a_potion_teach() {
    let directory = changed("items.toml", |text| {
        text.replace(
            "[items.apple]\nclient = { group = 14, number = 0 }",
            "[items.apple]\nteaches_skill = \"fire_ball\"\nclasses = [\"dark_wizard\"]\nclient = { group = 14, number = 0 }",
        )
    })
    .unwrap();
    let mut generation = season().unwrap();

    let error = generation
        .reload_items(&directory.path().join("content/items.toml"))
        .expect_err("a potion that teaches was published")
        .to_string();

    assert!(
        error.contains("items.toml")
            && error.contains("recovery.potions.apple")
            && error.contains("cannot also restore"),
        "{error}"
    );
    let apple = generation.items().get("apple").unwrap();
    assert_eq!((&apple.skill, apple.classes.len()), (&None, 0));
}

// Whoever a scroll or orb admits, promoted or not, must be admitted by its skill too.
#[test]
fn the_classes_of_every_teaching_item_are_among_those_of_its_skill() {
    let season = season().unwrap();
    let mut teaching = 0;
    for item in season.items().definitions() {
        let key = &item.key.0;
        let Some(taught) = item.taught_skill() else {
            continue;
        };
        teaching += 1;
        let skill = season.skills().get(&taught.0).expect(&taught.0);
        for class in &item.classes {
            let admitted = skill
                .classes
                .iter()
                .any(|admitted| admitted.key == class.key && (!admitted.promoted || class.promoted));
            assert!(
                admitted,
                "{key}: {class:?} is not among the classes of {}: {:?}",
                taught.0, skill.classes
            );
        }
    }
    assert!(teaching > 0);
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

fn loaded_after(change: impl FnOnce(String) -> String) -> io::Result<Result<Generation, ContentError>> {
    let directory = changed("skills.toml", change)?;
    Ok(load_for_database(directory.path(), "repack-1.02i", None, None).map(|server| server.generation))
}

#[test]
fn a_skill_of_the_evolved_class_is_out_of_reach_of_the_base_class() {
    let season = loaded_after(|text| text.replace("\"fairy_elf\"", "\"muse_elf\""))
        .unwrap()
        .unwrap();

    let triple_shot = season.skills().get("triple_shot").unwrap();

    assert!(!triple_shot.allows(&ClassKey("fairy_elf".to_owned())));
}

#[test]
fn each_evolution_is_declared_by_its_base_class() {
    let season = loaded_after(|text| text.replace("\"fairy_elf\"", "\"soul_master\", \"blade_knight\", \"muse_elf\""))
        .unwrap()
        .unwrap();

    let classes: Vec<(&str, bool)> = season
        .skills()
        .get("triple_shot")
        .unwrap()
        .classes
        .iter()
        .map(|class| (class.key.0.as_str(), class.promoted))
        .collect();

    assert_eq!(
        classes,
        [("dark_wizard", true), ("dark_knight", true), ("fairy_elf", true)]
    );
}

#[test]
fn a_class_and_its_evolution_are_one_class_named_twice() {
    let error = error_after("skills.toml", |text| {
        text.replace("\"fairy_elf\"", "\"fairy_elf\", \"muse_elf\"")
    })
    .unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("duplicate class \"muse_elf\""),
        "{error}"
    );
}

#[test]
fn an_evolution_cannot_take_the_name_of_a_class() {
    let error = error_after("classes.toml", |text| text.replace("\"muse_elf\"", "\"dark_lord\"")).unwrap();
    assert!(
        error.contains("classes.toml:") && error.contains("evolution \"dark_lord\""),
        "{error}"
    );
}

#[test]
fn a_class_cannot_start_with_a_skill_of_its_evolved_class() {
    let error = error_after("skills.toml", |text| {
        text.replace("[\"dark_wizard\", \"magic_gladiator\"]", "[\"soul_master\"]")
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
        format!(
            "{text}\n[skills.second_teleport]\nclient = {{ number = 200 }}\nclasses = [\"dark_wizard\"]\n\
             target = {{ kind = \"cell\" }}\neffects = [{{ kind = \"teleport\", reach = 8 }}]\n"
        )
    })
    .unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("only one skill can teleport"),
        "{error}"
    );
}

// Only an effect can use the cell a client names; a hit has nobody to land on.
#[test]
fn a_damage_skill_that_takes_a_cell_is_rejected_with_its_line() {
    let fire_ball = "target = { kind = \"enemy\" }\ndamage = { school = \"magic\", base = 8, element = \"fire\" }";
    let error = error_after("skills.toml", |text| {
        assert!(text.contains(fire_ball), "Fire Ball is written another way");
        text.replacen(fire_ball, &fire_ball.replace("\"enemy\"", "\"cell\""), 1)
    })
    .unwrap();
    assert!(
        error.contains("skills.toml:5: skill \"fire_ball\": damage cannot take a cell as its target"),
        "{error}"
    );
}

/// Client number, mana, AG and range, then the percentage with 300 energy of a knight and a gladiator.
fn weapon_skill(season: &Generation, key: &str) -> ((u8, u16, u16, u8), [u32; 2]) {
    let Some(skill) = season.skills().get(key) else {
        panic!("missing skill {key}");
    };
    let SkillAction::Damage(SkillDamage::Weapon { percent, .. }) = &skill.action else {
        panic!("{key} does not hit with the weapon");
    };
    let at = |class: &str| percent.of(&ClassKey(class.to_owned()), 300);
    assert_eq!(skill.target, SkillTarget::Enemy, "{key}");
    (
        (skill.client.number, skill.mana, skill.ag, skill.range),
        [at("dark_knight"), at("magic_gladiator")],
    )
}

#[test]
fn the_skills_a_weapon_gives_ask_for_nothing_and_multiply_the_weapon() {
    let season = season().unwrap();
    for (key, numbers) in [
        ("falling_slash", (19, 9, 0, 3)),
        ("lunge", (20, 9, 0, 2)),
        ("uppercut", (21, 8, 0, 2)),
        ("cyclone", (22, 9, 0, 2)),
        ("slash", (23, 10, 0, 2)),
    ] {
        // 200 + 300 / 10, or 300 / 30 for a Magic Gladiator.
        assert_eq!(weapon_skill(&season, key), (numbers, [230, 210]), "{key}");
        let requires = season.skills().get(key).unwrap().requires;
        assert_eq!(requires, SkillRequirements::default(), "{key}");
    }
}

#[test]
fn death_stab_asks_for_its_level_and_multiplies_the_weapon() {
    let season = season().unwrap();

    assert_eq!(weapon_skill(&season, "death_stab").0, (43, 15, 12, 2));
    assert_eq!(weapon_skill(&season, "death_stab").1[0], 260);
    let death_stab = season.skills().get("death_stab").unwrap();
    assert_eq!(
        death_stab.requires,
        SkillRequirements {
            level: 160,
            ..SkillRequirements::default()
        }
    );
    assert!(matches!(
        death_stab.action,
        SkillAction::Damage(SkillDamage::Weapon {
            element: Some(Element::Wind),
            ..
        })
    ));
}

#[test]
fn a_weapon_skill_cannot_add_a_damage_of_its_own() {
    let error = error_after("skills.toml", |text| {
        text.replace("school = \"weapon\"\n", "school = \"weapon\"\nbase = 70\n")
    })
    .unwrap();
    assert!(error.contains("skills.toml:") && error.contains("base"), "{error}");
}

#[test]
fn a_percentage_cannot_change_for_an_unknown_class() {
    let error = error_after("skills.toml", |text| {
        text.replace("by_class = { magic_gladiator", "by_class = { summoner")
    })
    .unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("unknown class \"summoner\""),
        "{error}"
    );
}

const WEAPON_PERCENT: &str =
    "percent = { base = 200, energy_divisor = 10, by_class = { magic_gladiator = { energy_divisor = 30 } } }";

/// The message of loading season 1 with the percentage of the first weapon skill written this way.
fn error_with_percent(percent: &str) -> io::Result<String> {
    error_after("skills.toml", |text| text.replacen(WEAPON_PERCENT, percent, 1))
}

#[test]
fn a_loose_number_is_the_base_of_a_percentage() {
    let directory = changed("skills.toml", |text| text.replace(WEAPON_PERCENT, "percent = 180")).unwrap();

    let season = load_for_database(directory.path(), "repack-1.02i", None, None)
        .map(|server| server.generation)
        .unwrap();

    assert_eq!(weapon_skill(&season, "lunge").1, [180, 180]);
}

#[test]
fn a_percentage_that_does_not_fit_its_number_is_rejected_with_its_line() {
    for percent in ["percent = -1", "percent = 65536"] {
        let error = error_with_percent(percent).unwrap();
        assert!(
            error.contains("skills.toml:") && error.contains("u16"),
            "{percent}: {error}"
        );
    }
}

#[test]
fn a_percentage_with_an_unknown_term_is_rejected() {
    let error = error_with_percent("percent = { base = 200, luck_divisor = 10 }").unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("luck_divisor"),
        "{error}"
    );
}

#[test]
fn a_generation_without_a_teleport_skill_loads() {
    let directory = changed("skills.toml", |text| {
        assert!(text.contains(TELEPORT), "teleport is written another way");
        text.replace(
            TELEPORT,
            "target = { kind = \"enemy\" }\ndamage = { school = \"magic\", base = 0 }",
        )
    })
    .unwrap();
    let loaded = load_for_database(directory.path(), "repack-1.02i", None, None)
        .map(|server| server.generation)
        .unwrap();
    assert!(loaded.skills().teleport().is_none());
}

const TELEPORT: &str = "target = { kind = \"cell\" }\neffects = [{ kind = \"teleport\", reach = 8 }]";

#[test]
fn a_percentage_that_adds_nothing_is_rejected_with_its_line() {
    for percent in [
        "percent = 0",
        "percent = {}",
        "percent = { base = 0 }",
        "percent = { by_class = { magic_gladiator = { base = 200 } } }",
    ] {
        let error = error_with_percent(percent).unwrap();
        assert!(
            error.contains("skills.toml:") && error.contains("percent adds nothing"),
            "{percent}: {error}"
        );
    }
}

#[test]
fn a_class_change_cannot_leave_that_class_with_nothing() {
    let error = error_with_percent("percent = { base = 200, by_class = { magic_gladiator = { base = 0 } } }").unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("percent adds nothing"),
        "{error}"
    );
}

#[test]
fn a_class_change_can_drop_the_base_and_keep_the_common_divisor() {
    let percent = "percent = { base = 200, energy_divisor = 10, by_class = { magic_gladiator = { base = 0 } } }";

    assert_eq!(error_with_percent(percent).unwrap(), "the generation loaded");
}

// A Dark Knight starts with 10 energy, so a divisor of 30 alone leaves 0 percent.
#[test]
fn a_percentage_has_to_hit_with_the_energy_a_class_starts_with() {
    let percent = "percent = { base = 200, by_class = { dark_knight = { base = 0, energy_divisor = 30 } } }";
    let error = error_with_percent(percent).unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("percent adds nothing for \"dark_knight\""),
        "{error}"
    );

    let percent = "percent = { base = 200, by_class = { dark_knight = { base = 0, energy_divisor = 10 } } }";
    assert_eq!(error_with_percent(percent).unwrap(), "the generation loaded");
}

// Whoever learned before a requirement was raised keeps the skill, so it guarantees no energy.
#[test]
fn a_required_energy_does_not_make_up_for_a_percentage_of_nothing() {
    let error = error_after("skills.toml", |text| {
        text.replacen(WEAPON_PERCENT, "percent = { energy_divisor = 30 }", 1)
            .replace(
                "client = { number = 19 }",
                "client = { number = 19 }\nrequires = { energy = 300 }",
            )
    })
    .unwrap();
    assert!(error.contains("percent adds nothing"), "{error}");
}

#[test]
fn a_change_for_a_class_the_skill_does_not_admit_is_rejected_with_its_line() {
    let error = error_with_percent("percent = { base = 200, by_class = { fairy_elf = { base = 300 } } }").unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("fairy_elf") && error.contains("cannot use the skill"),
        "{error}"
    );
}

#[test]
fn a_class_change_that_changes_nothing_is_rejected_with_its_line() {
    let error = error_with_percent("percent = { base = 200, by_class = { magic_gladiator = {} } }").unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("magic_gladiator") && error.contains("changes no term"),
        "{error}"
    );
}

// Casting spends no arrow yet, so the one target of a bow skill cannot be served.
#[test]
fn a_bow_skill_cannot_take_a_single_target() {
    let error = error_after("skills.toml", |text| {
        text.replace(
            "target = { kind = \"listed\", radius = 8 }\ndamage = { school = \"bow\", percent = 100 }",
            "target = { kind = \"enemy\" }\ndamage = { school = \"bow\", percent = 100 }",
        )
    })
    .unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("triple_shot") && error.contains("bow"),
        "{error}"
    );
}

#[test]
fn a_percentage_cannot_be_divided_by_zero_energy() {
    let error = error_after("skills.toml", |text| {
        text.replace("energy_divisor = 30", "energy_divisor = 0")
    })
    .unwrap();
    assert!(error.contains("skills.toml:") && error.contains("nonzero"), "{error}");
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

/// Key, client number, level, energy and command to learn it, mana, AG and reach, and who holds it.
type Row = (&'static str, u8, [u16; 3], [u16; 3], &'static [&'static str]);

const SUPPORT_SKILLS: [Row; 7] = [
    ("soul_barrier", 16, [0, 408, 0], [70, 22, 6], &["dark_wizard"]),
    (
        "defense",
        18,
        [0, 0, 0],
        [30, 0, 0],
        &["dark_knight", "magic_gladiator"],
    ),
    ("heal", 26, [0, 52, 0], [20, 0, 6], &["fairy_elf"]),
    ("greater_defense", 27, [0, 72, 0], [30, 0, 6], &["fairy_elf"]),
    ("greater_damage", 28, [0, 92, 0], [40, 0, 6], &["fairy_elf"]),
    ("greater_fortitude", 48, [120, 0, 0], [22, 24, 0], &["dark_knight"]),
    (
        "increase_critical_damage",
        64,
        [0, 102, 300],
        [50, 50, 0],
        &["dark_lord"],
    ),
];

#[test]
fn every_support_skill_has_the_numbers_and_classes_of_the_table() {
    let season = season().unwrap();
    for (key, number, _, costs, holders) in SUPPORT_SKILLS {
        let skill = season.skills().get(key).expect(key);
        let allowed: Vec<&str> = season
            .classes
            .iter()
            .filter(|class| skill.allows(&class.key))
            .map(|class| class.key.0.as_str())
            .collect();

        assert_eq!(
            (skill.client.number, [skill.mana, skill.ag, u16::from(skill.range)]),
            (number, costs),
            "{key}"
        );
        assert!(matches!(skill.action, SkillAction::Support(_)), "{key}");
        assert_eq!(allowed, holders, "{key}");
    }
}

#[test]
fn the_support_skills_ask_for_their_nominal_requirements() {
    let season = season().unwrap();
    for (key, _, [level, energy, command], ..) in SUPPORT_SKILLS {
        let expected = SkillRequirements {
            level,
            energy,
            command,
            ..SkillRequirements::default()
        };
        assert_eq!(season.skills().get(key).expect(key).requires, expected, "{key}");
    }
}

fn divisor(value: u16) -> Option<NonZeroU16> {
    NonZeroU16::new(value)
}

fn quantity(terms: Terms) -> Quantity {
    Quantity {
        terms,
        by_class: Vec::new(),
    }
}

fn flat(base: u16) -> Quantity {
    quantity(Terms {
        base: Some(base),
        ..Terms::default()
    })
}

fn by_energy(base: u16, energy_divisor: u16) -> Quantity {
    quantity(Terms {
        base: Some(base),
        energy_divisor: divisor(energy_divisor),
        ..Terms::default()
    })
}

fn by_level(per_level: u16, energy_divisor: u16) -> Quantity {
    quantity(Terms {
        base: Some(per_level),
        per_skill_level: Some(per_level),
        energy_divisor: divisor(energy_divisor),
        ..Terms::default()
    })
}

#[test]
fn the_support_skills_have_the_numbers_of_the_evidence() {
    let season = season().unwrap();
    let support = |key| match &season.skills().get(key).expect(key).action {
        SkillAction::Support(support) => support.clone(),
        other @ (SkillAction::Damage(_) | SkillAction::Teleport { .. } | SkillAction::Summon { .. }) => {
            panic!("{key}: {other:?}")
        }
    };
    let raise = |per_level, energy| Raise {
        amount: by_level(per_level, energy),
        seconds: flat(60),
        class_percents: vec![
            (ClassKey("dark_knight".to_owned()), 110),
            (ClassKey("dark_wizard".to_owned()), 90),
        ],
    };

    assert_eq!(support("heal"), Support::Heal(by_level(5, 5)));
    assert_eq!(support("greater_defense"), Support::RaiseDefense(raise(2, 8)));
    assert_eq!(support("greater_damage"), Support::RaiseDamage(raise(3, 7)));
    assert_eq!(
        support("greater_fortitude"),
        Support::Fortitude(Fortitude {
            percent: quantity(Terms {
                base: Some(12),
                vitality_divisor: divisor(100),
                energy_divisor: divisor(60),
                ..Terms::default()
            }),
            seconds: by_energy(60, 10),
        })
    );
    assert_eq!(
        support("soul_barrier"),
        Support::Barrier(Barrier {
            percent: quantity(Terms {
                base: Some(5),
                agility_divisor: divisor(2000),
                energy_divisor: divisor(900),
                ..Terms::default()
            }),
            mana_cost_percent: 2,
            seconds: by_energy(5, 100),
        })
    );
    assert_eq!(
        support("defense"),
        Support::Halving(Halving {
            percent: flat(50),
            seconds: flat(4),
        })
    );
    assert_eq!(
        support("increase_critical_damage"),
        Support::CriticalIncrease(CriticalIncrease {
            percent: flat(150),
            seconds: flat(60),
        })
    );
}

/// The message of loading season 1 with one piece of the skill file written another way.
fn error_with_skill_text(from: &str, to: &str) -> io::Result<String> {
    error_after("skills.toml", |text| text.replacen(from, to, 1))
}

#[test]
fn a_raise_for_an_unknown_class_is_rejected_with_its_line() {
    let error = error_with_skill_text("dark_knight = 110", "summoner = 110").unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("unknown class \"summoner\""),
        "{error}"
    );
}

#[test]
fn a_guard_that_adds_damage_is_rejected_with_its_line() {
    let error = error_with_skill_text("percent = 50,", "percent = 101,").unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("percent must not exceed 100"),
        "{error}"
    );
}

#[test]
fn a_critical_increase_that_lowers_the_damage_is_rejected_with_its_line() {
    let error = error_with_skill_text("percent = 150,", "percent = 99,").unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("percent must be at least 100"),
        "{error}"
    );
}

#[test]
fn a_support_that_would_practically_never_end_is_rejected() {
    let error = error_with_skill_text("seconds = 60\n", "seconds = 65536\n").unwrap();
    assert!(error.contains("skills.toml:") && error.contains("65536"), "{error}");
}

#[test]
fn a_support_that_would_last_nothing_is_rejected_with_its_line() {
    let error = error_with_skill_text("seconds = 60\n", "seconds = 0\n").unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("seconds must not be zero"),
        "{error}"
    );
}

#[test]
fn an_effect_has_to_fit_whom_the_skill_reaches() {
    let error = error_with_skill_text("kind = \"ally\" }", "kind = \"self\" }").unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("target kind \"ally\""),
        "{error}"
    );
}

#[test]
fn a_teleport_that_takes_the_caster_is_rejected_with_its_line() {
    let error = error_with_skill_text(TELEPORT, &TELEPORT.replace("\"cell\"", "\"self\"")).unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("skill \"teleport\": the effect needs target kind \"cell\""),
        "{error}"
    );
}

#[test]
fn a_heal_that_takes_a_cell_is_rejected_with_its_line() {
    let error = error_with_skill_text("kind = \"ally\" }", "kind = \"cell\" }").unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("skill \"heal\": the effect needs target kind \"ally\""),
        "{error}"
    );
}

#[test]
fn a_skill_cannot_both_hit_and_help() {
    let error = error_with_skill_text(
        "target = { kind = \"ally\" }",
        "target = { kind = \"ally\" }\ndamage = { school = \"magic\", base = 1 }",
    )
    .unwrap();
    assert!(
        error.contains("skills.toml:") && error.contains("either damage, one effect or a monster to summon"),
        "{error}"
    );
}

// The shields that give it arrive with the equipment data.
#[test]
fn no_item_of_the_season_gives_or_teaches_a_support_skill_yet() {
    let season = season().unwrap();
    for (key, ..) in SUPPORT_SKILLS {
        let named = season.items().definitions().any(|item| {
            item.granted_skill()
                .or(item.taught_skill())
                .is_some_and(|skill| skill.0 == key)
        });
        assert!(!named, "{key}");
    }
}

const GUARD: &str = "percent = 50, seconds = 4";

/// The message of loading season 1 with the numbers of the shield defense written another way.
fn error_with_guard(numbers: &str) -> io::Result<String> {
    error_after("skills.toml", |text| {
        assert!(text.contains(GUARD), "the shield defense is written another way");
        text.replacen(GUARD, numbers, 1)
    })
}

#[test]
fn a_duration_that_is_zero_at_every_skill_level_is_rejected() {
    for seconds in [
        "{ per_skill_level = 0 }",
        "{ per_skill_level = 1, by_class = { magic_gladiator = { per_skill_level = 0 } } }",
    ] {
        let error = error_with_guard(&format!("percent = 50, seconds = {seconds}")).unwrap();
        assert!(
            error.contains("skills.toml:") && error.contains("seconds must not be zero"),
            "{seconds}: {error}"
        );
    }
}

#[test]
fn a_guard_that_can_grow_past_the_whole_blow_is_rejected() {
    for percent in [
        "{ base = 91, energy_divisor = 1 }",
        "{ base = 94, per_skill_level = 1 }",
        "{ base = 50, by_class = { magic_gladiator = { base = 91, energy_divisor = 6553 } } }",
    ] {
        let error = error_with_guard(&format!("percent = {percent}, seconds = 4")).unwrap();
        assert!(
            error.contains("skills.toml:") && error.contains("percent must not exceed 100"),
            "{percent}: {error}"
        );
    }
}

// Level 7 and 65,535 energy are the most a support reads.
#[test]
fn a_guard_that_grows_up_to_the_whole_blow_is_accepted() {
    for numbers in [
        "percent = { base = 93, per_skill_level = 1 }, seconds = { per_skill_level = 1 }",
        "percent = { base = 91, energy_divisor = 7281 }, seconds = 4",
    ] {
        assert_eq!(error_with_guard(numbers).unwrap(), "the generation loaded", "{numbers}");
    }
}

const GUARD_CLASSES: &str = "client = { number = 18 }\nclasses = [\"dark_knight\", \"magic_gladiator\"]";
const CRITICAL_CLASSES: &str = "client = { number = 64 }\nclasses = [\"dark_lord\"]";

/// The message of loading season 1 with no class left for a skill and one of its numbers rewritten.
fn error_without_classes(classes: &str, (from, to): (&str, &str)) -> io::Result<String> {
    let (client, _) = classes.split_once('\n').unwrap_or((classes, ""));
    error_after("skills.toml", |text| {
        let classless = text.replacen(classes, &format!("{client}\nclasses = []"), 1);
        assert_ne!(classless, text, "{classes} is not in the file or does not change");
        assert!(from.is_empty() || classless.contains(from), "{from} is not in the file");
        classless.replacen(from, to, 1)
    })
}

#[test]
fn a_support_without_classes_still_has_its_common_numbers_checked() {
    let cases = [
        (
            GUARD_CLASSES,
            (GUARD, "percent = 101, seconds = 4"),
            "percent must not exceed 100",
        ),
        (
            GUARD_CLASSES,
            (GUARD, "percent = 50, seconds = 0"),
            "seconds must not be zero",
        ),
        (
            CRITICAL_CLASSES,
            ("percent = 150,", "percent = 99,"),
            "percent must be at least 100",
        ),
    ];
    for (classes, change, problem) in cases {
        let error = error_without_classes(classes, change).unwrap();
        assert!(
            error.contains("skills.toml:") && error.contains(problem),
            "{change:?}: {error}"
        );
    }
}

#[test]
fn a_support_can_be_left_without_classes() {
    for classes in [GUARD_CLASSES, CRITICAL_CLASSES] {
        let outcome = error_without_classes(classes, ("", "")).unwrap();
        assert_eq!(outcome, "the generation loaded", "{classes}");
    }
}

#[test]
fn a_common_number_that_every_class_replaces_is_not_checked() {
    let percent = "{ base = 101, by_class = { dark_knight = { base = 50 }, magic_gladiator = { base = 50 } } }";

    let outcome = error_with_guard(&format!("percent = {percent}, seconds = 4")).unwrap();

    assert_eq!(outcome, "the generation loaded");
}

/// Key, client number, mana, AG, range and whom it reaches.
type AreaRow = (&'static str, u8, [u16; 3], SkillTarget);

const fn listed(radius: u8) -> SkillTarget {
    SkillTarget::Listed { radius }
}

const fn around(radius: u8) -> SkillTarget {
    SkillTarget::Around { radius }
}

const fn enemy_then_listed(radius: u8) -> SkillTarget {
    SkillTarget::EnemyThenListed { radius }
}

const AREA_SKILLS: [AreaRow; 17] = [
    ("flame", 5, [50, 0, 6], listed(2)),
    ("twister", 8, [60, 0, 6], listed(2)),
    ("evil_spirit", 9, [90, 0, 6], listed(8)),
    ("hellfire", 10, [160, 0, 0], listed(3)),
    ("aqua_beam", 12, [140, 0, 6], listed(8)),
    ("cometfall", 13, [150, 0, 3], enemy_then_listed(2)),
    ("inferno", 14, [200, 0, 0], listed(3)),
    ("decay", 38, [110, 7, 6], around(4)),
    ("ice_storm", 39, [100, 5, 6], around(4)),
    ("nova", 40, [180, 45, 6], around(10)),
    ("twisting_slash", 41, [10, 10, 2], around(4)),
    ("rageful_blow", 42, [25, 20, 3], around(4)),
    ("ice_arrow", 51, [10, 12, 8], enemy_then_listed(10)),
    ("penetration", 52, [7, 9, 6], listed(8)),
    ("fire_slash", 55, [15, 20, 2], listed(4)),
    ("power_slash", 56, [15, 0, 5], around(5)),
    ("electric_spike", 65, [0, 100, 10], around(4)),
];

#[test]
fn every_area_skill_has_the_numbers_and_reach_of_the_table() {
    let season = season().unwrap();
    for (key, number, costs, target) in AREA_SKILLS {
        let skill = season.skills().get(key).expect(key);
        assert_eq!(
            (skill.client.number, [skill.mana, skill.ag, u16::from(skill.range)]),
            (number, costs),
            "{key}"
        );
        assert_eq!(skill.target, target, "{key}");
    }
}

#[test]
fn every_area_skill_admits_the_classes_of_the_table() {
    let season = season().unwrap();
    let wizards: &[(&str, bool)] = &[("dark_wizard", false), ("magic_gladiator", false)];
    let soul_master: &[(&str, bool)] = &[("dark_wizard", true)];
    let gladiator: &[(&str, bool)] = &[("magic_gladiator", false)];
    for (key, expected) in [
        ("flame", wizards),
        ("twister", wizards),
        ("evil_spirit", wizards),
        ("hellfire", wizards),
        ("aqua_beam", wizards),
        ("cometfall", wizards),
        ("inferno", wizards),
        ("decay", soul_master),
        ("ice_storm", soul_master),
        ("nova", soul_master),
        ("twisting_slash", &[("dark_knight", false), ("magic_gladiator", false)]),
        ("rageful_blow", &[("dark_knight", true)]),
        ("ice_arrow", &[("fairy_elf", true)]),
        ("penetration", &[("fairy_elf", false)]),
        ("fire_slash", gladiator),
        ("power_slash", gladiator),
        ("electric_spike", &[("dark_lord", false)]),
    ] {
        let classes: Vec<(&str, bool)> = season
            .skills()
            .get(key)
            .expect(key)
            .classes
            .iter()
            .map(|class| (class.key.0.as_str(), class.promoted))
            .collect();
        assert_eq!(classes, expected, "{key}");
    }
}

#[test]
fn the_area_skills_ask_for_their_nominal_requirements() {
    let season = season().unwrap();
    // Level, strength, agility, energy and command.
    for (key, [level, strength, agility, energy, command]) in [
        ("flame", [0, 0, 0, 160, 0]),
        ("twister", [0, 0, 0, 180, 0]),
        ("evil_spirit", [0, 0, 0, 220, 0]),
        ("hellfire", [0, 0, 0, 260, 0]),
        ("aqua_beam", [0, 0, 0, 345, 0]),
        ("cometfall", [0, 0, 0, 500, 0]),
        ("inferno", [0, 0, 0, 724, 0]),
        ("decay", [0, 0, 0, 953, 0]),
        ("ice_storm", [0, 0, 0, 849, 0]),
        ("nova", [0, 0, 0, 1052, 0]),
        ("twisting_slash", [80, 0, 0, 0, 0]),
        ("rageful_blow", [170, 0, 0, 0, 0]),
        ("ice_arrow", [0, 0, 646, 0, 0]),
        ("penetration", [130, 0, 0, 0, 0]),
        ("fire_slash", [0, 596, 0, 0, 0]),
        ("power_slash", [0, 0, 0, 0, 0]),
        ("electric_spike", [0, 0, 0, 126, 340]),
    ] {
        let expected = SkillRequirements {
            level,
            strength,
            agility,
            energy,
            command,
        };
        assert_eq!(season.skills().get(key).expect(key).requires, expected, "{key}");
    }
}

#[test]
fn the_area_magic_skills_have_their_damage_and_element() {
    let season = season().unwrap();
    for (key, base, element) in [
        ("flame", 25, Some(Element::Fire)),
        ("twister", 35, Some(Element::Wind)),
        ("evil_spirit", 45, None),
        ("hellfire", 120, Some(Element::Fire)),
        ("aqua_beam", 80, Some(Element::Water)),
        ("cometfall", 70, Some(Element::Lightning)),
        ("inferno", 100, Some(Element::Fire)),
        ("decay", 95, Some(Element::Poison)),
        ("ice_storm", 80, Some(Element::Ice)),
        ("nova", 250, Some(Element::Fire)),
    ] {
        assert_eq!(
            season.skills().get(key).expect(key).action,
            SkillAction::Damage(SkillDamage::Magic { base, element }),
            "{key}"
        );
    }
}

#[test]
fn the_area_weapon_skills_have_their_published_percentages_and_element() {
    let season = season().unwrap();
    // Percentage with 300 energy of a knight or lord, then of a gladiator.
    for (key, percentages, element) in [
        ("twisting_slash", [230, 210], Some(Element::Wind)),
        ("rageful_blow", [270, 270], Some(Element::Earth)),
        ("fire_slash", [240, 240], Some(Element::Poison)),
        ("power_slash", [240, 240], None),
        ("electric_spike", [240, 240], None),
    ] {
        let skill = season.skills().get(key).expect(key);
        let SkillAction::Damage(SkillDamage::Weapon {
            percent,
            element: found,
        }) = &skill.action
        else {
            panic!("{key} does not hit with the weapon");
        };
        let at = |class: &str| percent.of(&ClassKey(class.to_owned()), 300);
        assert_eq!([at("dark_knight"), at("magic_gladiator")], percentages, "{key}");
        assert_eq!(*found, element, "{key}");
    }
}

#[test]
fn only_the_bow_skills_hit_with_a_bow() {
    let season = season().unwrap();
    let shooting: Vec<(&str, u16, Option<Element>)> = season
        .skills()
        .kinds()
        .filter_map(|skill| match skill.action {
            SkillAction::Damage(SkillDamage::Bow { percent, element }) => {
                Some((skill.key.0.as_str(), percent, element))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        shooting,
        [
            ("ice_arrow", 200, Some(Element::Ice)),
            ("penetration", 250, Some(Element::Wind)),
            ("triple_shot", 100, None),
        ]
    );
}

#[test]
fn nobody_of_a_base_class_holds_an_area_skill_of_the_evolved_one() {
    let season = season().unwrap();
    for (key, class) in [
        ("decay", "dark_wizard"),
        ("ice_storm", "dark_wizard"),
        ("nova", "dark_wizard"),
        ("rageful_blow", "dark_knight"),
        ("ice_arrow", "fairy_elf"),
    ] {
        let skill = season.skills().get(key).expect(key);
        assert!(!skill.allows(&ClassKey(class.to_owned())), "{key}");
    }
}

#[test]
fn an_area_skill_whose_radius_reaches_nothing_or_too_far_is_rejected_with_its_line() {
    for radius in ["radius = 0 }", "radius = 26 }"] {
        let error = error_after("skills.toml", move |text| text.replacen("radius = 4 }", radius, 1)).unwrap();
        assert!(error.contains("skills.toml:") && error.contains("radius"), "{error}");
    }
}
