use std::collections::{BTreeMap, BTreeSet};

use game::ClassKey;
use game::inventory::equipment::EquipmentItem;
use game::items::{ClassRequirement, ItemDefinition, ItemInstance, ItemKey, ItemSkill, OptionKind};
use game::skills::{
    ClientSkill, Restored, SkillAction, SkillBook, SkillCatalog, SkillCatalogError, SkillChange, SkillDamage, SkillKey,
    SkillKind, SkillPlace, SkillRequirements, SkillTarget, worn_skills,
};

const ENERGY_BALL: &str = "energy_ball";
const CYCLONE: &str = "cyclone";

fn id(name: &str) -> SkillKey {
    SkillKey(name.to_owned())
}

fn ids(names: &[&str]) -> BTreeSet<SkillKey> {
    names.iter().copied().map(id).collect()
}

fn kind(key: &str, number: u8) -> SkillKind {
    SkillKind {
        key: id(key),
        client: ClientSkill { number },
        requires: SkillRequirements::default(),
        mana: 1,
        ag: 0,
        range: 6,
        classes: vec![ClassRequirement {
            key: ClassKey("dark_wizard".to_owned()),
            promoted: false,
        }],
        target: SkillTarget::Enemy,
        action: SkillAction::Damage(SkillDamage::Magic { base: 3, element: None }),
    }
}

fn place(position: u8, name: &str, level: u8) -> SkillPlace {
    SkillPlace {
        position,
        skill: id(name),
        level,
    }
}

fn book() -> SkillBook {
    let mut usable = ids(&[ENERGY_BALL, CYCLONE]);
    usable.extend((0..20).map(|number| id(&filler(number))));
    SkillBook::new(20, usable)
}

/// A skill that only takes up a place.
fn filler(number: u8) -> String {
    format!("filler_{number}")
}

fn bow_definition() -> ItemDefinition {
    ItemDefinition {
        key: ItemKey("bow".to_owned()),
        client: game::items::ClientItem {
            group: 4,
            number: 0,
            level: None,
        },
        size: [2, 3],
        durability: 20,
        base_level: 2,
        requirements: Default::default(),
        classes: Vec::new(),
        equip: None,
        weapon: None,
        defense: None,
        blocking: 0,
        max_level: 13,
        upgrade_profile: None,
        options: BTreeSet::from([OptionKind::Skill]),
        resistance: [0; 4],
        skill: Some(ItemSkill::Grants(id(CYCLONE))),
    }
}

fn bow(level: u8, options: BTreeMap<OptionKind, u8>) -> ItemInstance {
    ItemInstance {
        definition: ItemKey("bow".to_owned()),
        level,
        durability: 20,
        options,
    }
}

#[test]
fn a_worn_item_with_the_skill_option_gives_its_skill_at_the_items_level() {
    let definition = bow_definition();
    let with_option = bow(13, BTreeMap::from([(OptionKind::Skill, 1)]));
    let without = bow(13, BTreeMap::new());
    let worn = |instance| {
        worn_skills(&[Some(EquipmentItem {
            definition: &definition,
            instance,
        })])
    };

    assert_eq!(worn(&with_option), [(id(CYCLONE), 13)]);
    assert_eq!(worn(&without), []);
}

// The catalog never gives a teaching item the skill option; wearing one must still give nothing.
#[test]
fn a_worn_item_that_teaches_never_gives_its_skill() {
    let definition = ItemDefinition {
        skill: Some(ItemSkill::Teaches(id(CYCLONE))),
        ..bow_definition()
    };
    let with_option = bow(13, BTreeMap::from([(OptionKind::Skill, 1)]));

    let skills = worn_skills(&[Some(EquipmentItem {
        definition: &definition,
        instance: &with_option,
    })]);

    assert_eq!(skills, []);
}

// 1.02i removes the skill only when the item leaves its slot.
#[test]
fn a_worn_out_weapon_still_gives_its_skill() {
    let definition = bow_definition();
    let mut worn_out = bow(3, BTreeMap::from([(OptionKind::Skill, 1)]));
    worn_out.durability = 0;
    let skills = worn_skills(&[Some(EquipmentItem {
        definition: &definition,
        instance: &worn_out,
    })]);
    assert_eq!(skills, [(id(CYCLONE), 3)]);
}

#[test]
fn reloading_the_saved_skills_keeps_what_the_equipment_gives() {
    let mut book = book();
    book.equip(&[(id(CYCLONE), 0)]);

    book.reload([place(0, ENERGY_BALL, 0)]);

    assert_eq!(book.listed(), [place(0, ENERGY_BALL, 0), place(1, CYCLONE, 0)]);
    assert_eq!(book.granted(), [place(1, CYCLONE, 0)]);
}

#[test]
fn equipment_cannot_give_a_skill_the_class_cannot_hold() {
    let mut book = SkillBook::new(20, ids(&[ENERGY_BALL]));
    assert_eq!(book.equip(&[(id(CYCLONE), 0)]), []);
}

#[test]
fn a_skill_number_or_key_cannot_repeat_in_the_catalog() {
    let mut catalog = SkillCatalog::default();
    catalog.insert(kind(ENERGY_BALL, 17)).unwrap();
    assert_eq!(
        catalog.insert(kind("other", 17)),
        Err(SkillCatalogError::DuplicateNumber(17))
    );
    assert_eq!(
        catalog.insert(kind(ENERGY_BALL, 4)),
        Err(SkillCatalogError::DuplicateKey(id(ENERGY_BALL)))
    );
}

#[test]
fn a_weapon_skill_takes_the_first_free_place_even_before_a_learned_one() {
    let mut book = book();
    book.restore(place(3, ENERGY_BALL, 0));
    let changes = book.equip(&[(id(CYCLONE), 13)]);
    assert_eq!(changes, [SkillChange::Added(place(0, CYCLONE, 13))]);
    assert_eq!(book.listed(), [place(0, CYCLONE, 13), place(3, ENERGY_BALL, 0)]);
    assert_eq!(book.granted(), [place(0, CYCLONE, 13)]);
}

#[test]
fn taking_off_the_weapon_frees_its_place() {
    let mut book = book();
    book.equip(&[(id(CYCLONE), 0)]);
    assert_eq!(book.equip(&[]), [SkillChange::Removed(place(0, CYCLONE, 0))]);
    assert_eq!(book.listed(), []);
}

#[test]
fn keeping_the_weapon_changes_nothing() {
    let mut book = book();
    book.equip(&[(id(CYCLONE), 0)]);
    assert_eq!(book.equip(&[(id(CYCLONE), 0)]), []);
}

#[test]
fn an_upgraded_weapon_replaces_its_skill_in_the_same_place() {
    let mut book = book();
    book.equip(&[(id(CYCLONE), 0)]);
    assert_eq!(
        book.equip(&[(id(CYCLONE), 1)]),
        [
            SkillChange::Removed(place(0, CYCLONE, 0)),
            SkillChange::Added(place(0, CYCLONE, 1))
        ]
    );
}

#[test]
fn a_learned_skill_stays_when_a_weapon_that_gives_it_comes_off() {
    let mut book = book();
    book.restore(place(0, CYCLONE, 0));
    assert_eq!(book.equip(&[(id(CYCLONE), 3)]), []);
    assert_eq!(book.equip(&[]), []);
    assert_eq!(book.listed(), [place(0, CYCLONE, 0)]);
}

#[test]
fn two_weapons_with_one_skill_give_it_once() {
    let mut book = book();
    assert_eq!(
        book.equip(&[(id(CYCLONE), 0), (id(CYCLONE), 5)]),
        [SkillChange::Added(place(0, CYCLONE, 0))]
    );
}

#[test]
fn the_first_weapon_sets_the_level_whatever_was_worn_before() {
    let mut fresh = book();
    fresh.equip(&[(id(CYCLONE), 0), (id(CYCLONE), 5)]);
    let mut changed = book();
    changed.equip(&[(id(CYCLONE), 5)]);
    assert_eq!(
        changed.equip(&[(id(CYCLONE), 0), (id(CYCLONE), 5)]),
        [
            SkillChange::Removed(place(0, CYCLONE, 5)),
            SkillChange::Added(place(0, CYCLONE, 0))
        ]
    );
    assert_eq!(changed.listed(), fresh.listed());
}

#[test]
fn a_skill_of_another_class_keeps_its_place_but_is_not_listed() {
    let mut book = book();
    book.restore(place(0, "twisting_slash", 0));
    assert_eq!(book.listed(), []);
    assert_eq!(book.learn(&id(ENERGY_BALL), 0), Some(place(1, ENERGY_BALL, 0)));
}

#[test]
fn a_full_book_does_not_recover_energy_ball() {
    let mut book = book();
    for position in 0..20 {
        book.restore(place(position, &filler(position), 0));
    }
    assert_eq!(book.learn(&id(ENERGY_BALL), 0), None);
    assert_eq!(book.equip(&[(id(CYCLONE), 0)]), []);
    assert_eq!(book.listed().len(), 20);
}

#[test]
fn a_known_skill_is_not_learned_twice() {
    let mut book = book();
    book.learn(&id(ENERGY_BALL), 0);
    assert_eq!(book.learn(&id(ENERGY_BALL), 0), None);
}

#[test]
fn a_skill_the_class_cannot_use_is_not_learned() {
    let mut book = SkillBook::new(20, ids(&[ENERGY_BALL]));
    assert_eq!(book.learn(&id(CYCLONE), 0), None);
    assert_eq!(book.learn(&id(ENERGY_BALL), 0), Some(place(0, ENERGY_BALL, 0)));
}

#[test]
fn a_skill_of_an_unknown_key_is_hidden_and_keeps_its_place() {
    let mut book = book();

    assert_eq!(book.restore(place(0, "nova", 0)), Restored::OfAnotherClass);
    assert_eq!(book.listed(), []);
    assert_eq!(book.learn(&id(ENERGY_BALL), 0), Some(place(1, ENERGY_BALL, 0)));
}

#[test]
fn a_saved_skill_says_why_it_is_not_listed() {
    let mut book = book();
    assert_eq!(book.restore(place(20, ENERGY_BALL, 0)), Restored::NoPlace);
    assert_eq!(book.restore(place(0, ENERGY_BALL, 32)), Restored::LevelTooHigh);
    assert_eq!(book.restore(place(1, "twisting_slash", 0)), Restored::OfAnotherClass);
    assert_eq!(book.restore(place(2, CYCLONE, 31)), Restored::Listed);
    assert_eq!(book.listed(), [place(2, CYCLONE, 31)]);
    assert_eq!(book.learn(&id(&filler(0)), 0), Some(place(3, &filler(0), 0)));
}
