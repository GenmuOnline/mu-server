use std::collections::{BTreeMap, BTreeSet};

use game::ClassKey;
use game::inventory::equipment::{EquipmentItem, Wearer};
use game::items::{ClassRequirement, ClientItem, ItemDefinition, ItemInstance, ItemKey, ItemSkill, Requirements};
use game::skills::{
    ClientSkill, Element, LearningRefusal, Restored, SkillAction, SkillBook, SkillCatalog, SkillDamage, SkillKey,
    SkillKind, SkillPlace, SkillRequirements, SkillTarget, plan_learning,
};

const FIRE_BALL: &str = "fire_ball";
const ENERGY_BALL: &str = "energy_ball";
const CYCLONE: &str = "cyclone";

fn id(name: &str) -> SkillKey {
    SkillKey(name.to_owned())
}

fn class(key: &str) -> ClassRequirement {
    ClassRequirement {
        key: ClassKey(key.to_owned()),
        promoted: false,
    }
}

/// Fire Ball as the season declares it: it asks 40 energy and no level.
fn fire_ball() -> SkillKind {
    SkillKind {
        key: id(FIRE_BALL),
        client: ClientSkill { number: 4 },
        classes: vec![class("dark_wizard"), class("magic_gladiator")],
        requires: SkillRequirements {
            energy: 40,
            ..SkillRequirements::default()
        },
        mana: 3,
        ag: 0,
        range: 6,
        target: SkillTarget::Enemy,
        action: SkillAction::Damage(SkillDamage::Magic {
            base: 8,
            element: Some(Element::Fire),
        }),
    }
}

fn catalog_of(skill: SkillKind) -> SkillCatalog {
    let mut catalog = SkillCatalog::default();
    assert_eq!(catalog.insert(skill), Ok(()));
    catalog
}

fn catalog() -> SkillCatalog {
    catalog_of(fire_ball())
}

/// A wizard's empty list: Fire Ball, Energy Ball and Cyclone are his to use.
fn new_book() -> SkillBook {
    SkillBook::new(20, BTreeSet::from([id(FIRE_BALL), id(ENERGY_BALL), id(CYCLONE)]))
}

fn scroll() -> ItemDefinition {
    ItemDefinition {
        key: ItemKey("scroll_of_fire_ball".to_owned()),
        client: ClientItem {
            group: 15,
            number: 3,
            level: None,
        },
        size: [1, 2],
        durability: 1,
        base_level: 5,
        requirements: Requirements::default(),
        // The wizard classes of the season, plus one the skill itself does not admit.
        classes: vec![class("dark_wizard"), class("magic_gladiator"), class("dark_knight")],
        equip: None,
        weapon: None,
        defense: None,
        blocking: 0,
        max_level: 0,
        upgrade_profile: None,
        options: BTreeSet::new(),
        resistance: [0; 4],
        skill: Some(ItemSkill::Teaches(id(FIRE_BALL))),
    }
}

struct Student {
    class: ClassKey,
    promoted: bool,
    stats: Requirements,
}

fn wizard() -> Student {
    Student {
        class: ClassKey("dark_wizard".to_owned()),
        promoted: false,
        stats: Requirements {
            level: 5,
            energy: 40,
            ..Requirements::default()
        },
    }
}

fn study(item: &ItemDefinition, student: &Student, book: &SkillBook) -> Result<SkillPlace, LearningRefusal> {
    study_from(&catalog(), 0, item, student, book)
}

fn study_from(
    skills: &SkillCatalog,
    upgrade: u8,
    item: &ItemDefinition,
    student: &Student,
    book: &SkillBook,
) -> Result<SkillPlace, LearningRefusal> {
    let instance = ItemInstance {
        definition: item.key.clone(),
        level: upgrade,
        durability: 1,
        options: BTreeMap::new(),
    };
    let wearer = Wearer {
        class: &student.class,
        promoted: student.promoted,
        stats: student.stats,
    };
    let held = EquipmentItem {
        definition: item,
        instance: &instance,
    };
    plan_learning(held, skills, book, &wearer)
}

fn place(position: u8, name: &str) -> SkillPlace {
    SkillPlace {
        position,
        skill: id(name),
        level: 0,
    }
}

#[test]
fn a_dark_wizard_with_the_level_and_energy_takes_the_first_free_place() {
    let mut book = new_book();
    book.restore(place(0, ENERGY_BALL));

    assert_eq!(study(&scroll(), &wizard(), &book), Ok(place(1, FIRE_BALL)));
    assert_eq!(book.listed(), [place(0, ENERGY_BALL)], "planning changes nothing");
}

#[test]
fn a_class_the_skill_does_not_admit_cannot_learn_it() {
    let mut knight = wizard();
    knight.class = ClassKey("dark_knight".to_owned());

    let outcome = study(&scroll(), &knight, &new_book());

    assert_eq!(outcome, Err(LearningRefusal::WrongClass));
}

#[test]
fn a_class_the_item_does_not_admit_cannot_learn_from_it() {
    let mut item = scroll();
    item.classes = vec![class("magic_gladiator")];

    let outcome = study(&item, &wizard(), &new_book());

    assert_eq!(outcome, Err(LearningRefusal::WrongClass));
}

#[test]
fn fire_ball_asks_for_no_level() {
    let mut student = wizard();
    student.stats.level = 1;

    let outcome = study(&scroll(), &student, &new_book());

    assert_eq!(outcome, Ok(place(0, FIRE_BALL)));
}

/// What a student with exactly this much gets from a skill that asks for `requires`.
fn study_asking(requires: SkillRequirements, stats: Requirements) -> Result<SkillPlace, LearningRefusal> {
    let skills = catalog_of(SkillKind {
        requires,
        ..fire_ball()
    });
    let student = Student { stats, ..wizard() };
    study_from(&skills, 0, &scroll(), &student, &new_book())
}

#[test]
fn learning_asks_for_the_level_of_the_skill() {
    let requires = SkillRequirements {
        level: 80,
        ..SkillRequirements::default()
    };
    let at = |level| Requirements {
        level,
        ..Requirements::default()
    };

    assert_eq!(study_asking(requires, at(79)), Err(LearningRefusal::LevelTooLow));
    assert_eq!(study_asking(requires, at(80)), Ok(place(0, FIRE_BALL)));
}

#[test]
fn learning_asks_for_the_energy_of_the_skill() {
    let mut student = wizard();
    student.stats.energy = 39;

    let outcome = study(&scroll(), &student, &new_book());

    assert_eq!(outcome, Err(LearningRefusal::NotEnoughEnergy));
}

#[test]
fn learning_asks_for_the_strength_of_the_skill() {
    let requires = SkillRequirements {
        strength: 596,
        ..SkillRequirements::default()
    };
    let with = |strength| Requirements {
        strength,
        ..Requirements::default()
    };

    assert_eq!(study_asking(requires, with(595)), Err(LearningRefusal::NotStrongEnough));
    assert_eq!(study_asking(requires, with(596)), Ok(place(0, FIRE_BALL)));
}

#[test]
fn learning_asks_for_the_agility_of_the_skill() {
    let requires = SkillRequirements {
        agility: 200,
        ..SkillRequirements::default()
    };
    let with = |agility| Requirements {
        agility,
        ..Requirements::default()
    };

    assert_eq!(study_asking(requires, with(199)), Err(LearningRefusal::NotStrongEnough));
    assert_eq!(study_asking(requires, with(200)), Ok(place(0, FIRE_BALL)));
}

#[test]
fn learning_asks_for_the_command_of_the_skill() {
    let requires = SkillRequirements {
        command: 300,
        ..SkillRequirements::default()
    };
    let with = |command| Requirements {
        command,
        ..Requirements::default()
    };

    assert_eq!(
        study_asking(requires, with(299)),
        Err(LearningRefusal::NotEnoughCommand)
    );
    assert_eq!(study_asking(requires, with(300)), Ok(place(0, FIRE_BALL)));
}

#[test]
fn the_strength_of_the_skill_is_asked_before_the_class() {
    let skills = catalog_of(SkillKind {
        requires: SkillRequirements {
            strength: 100,
            ..SkillRequirements::default()
        },
        ..fire_ball()
    });
    let knight = Student {
        class: ClassKey("dark_knight".to_owned()),
        ..wizard()
    };

    let outcome = study_from(&skills, 0, &scroll(), &knight, &new_book());

    assert_eq!(outcome, Err(LearningRefusal::NotStrongEnough));
}

#[test]
fn an_item_for_the_evolved_class_waits_for_the_promotion() {
    let mut item = scroll();
    item.classes = vec![ClassRequirement {
        promoted: true,
        ..class("dark_wizard")
    }];
    let mut student = wizard();

    let base = study(&item, &student, &new_book());
    student.promoted = true;
    let evolved = study(&item, &student, &new_book());

    assert_eq!(base, Err(LearningRefusal::WrongClass));
    assert_eq!(evolved, Ok(place(0, FIRE_BALL)));
}

#[test]
fn an_item_the_catalog_cannot_describe_is_refused() {
    let mut item = scroll();
    item.max_level = 0;
    let mut book = new_book();

    let outcome = study_from(&catalog(), 1, &item, &wizard(), &book);

    assert!(matches!(outcome, Err(LearningRefusal::InvalidItem(_))), "{outcome:?}");
    assert!(book.learn(&id(FIRE_BALL), 0).is_some());
}

#[test]
fn the_planned_place_is_the_one_the_list_takes() {
    let mut book = new_book();
    book.equip(&[(id(CYCLONE), 0)]);
    let planned = study(&scroll(), &wizard(), &book).expect("the wizard meets everything");

    // The weapon comes off while the learning is being saved.
    book.equip(&[]);
    assert_eq!(book.restore(planned), Restored::Listed);

    assert_eq!(book.listed(), [place(1, FIRE_BALL)]);
}

#[test]
fn a_known_skill_is_not_learned_again() {
    let mut book = new_book();
    book.restore(place(0, FIRE_BALL));

    assert_eq!(study(&scroll(), &wizard(), &book), Err(LearningRefusal::AlreadyKnown));
}

#[test]
fn a_full_list_has_no_room_for_a_new_skill() {
    let mut book = new_book();
    for position in 0..20 {
        book.restore(place(position, &format!("filler_{position}")));
    }

    assert_eq!(study(&scroll(), &wizard(), &book), Err(LearningRefusal::ListFull));
}

#[test]
fn an_item_that_grants_a_skill_teaches_nothing() {
    let mut weapon = scroll();
    weapon.equip = Some(game::items::EquipKind::OneHand);
    weapon.skill = Some(ItemSkill::Grants(id(FIRE_BALL)));

    let outcome = study(&weapon, &wizard(), &new_book());

    assert_eq!(outcome, Err(LearningRefusal::NotTeaching));
}

#[test]
fn an_item_without_a_skill_teaches_nothing() {
    let mut potion = scroll();
    potion.skill = None;

    let outcome = study(&potion, &wizard(), &new_book());

    assert_eq!(outcome, Err(LearningRefusal::NotTeaching));
}

#[test]
fn the_class_is_asked_before_the_energy_of_the_skill() {
    let mut knight = wizard();
    knight.class = ClassKey("dark_knight".to_owned());
    knight.stats.energy = 39;

    let outcome = study(&scroll(), &knight, &new_book());

    assert_eq!(outcome, Err(LearningRefusal::WrongClass));
}

#[test]
fn the_requirements_are_asked_before_whether_the_skill_is_known() {
    let mut student = wizard();
    student.stats.energy = 39;
    let mut book = new_book();
    book.restore(place(0, FIRE_BALL));

    let outcome = study(&scroll(), &student, &book);

    assert_eq!(outcome, Err(LearningRefusal::NotEnoughEnergy));
}
