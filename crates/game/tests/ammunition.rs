use std::collections::BTreeSet;

use game::ammunition::{NoAmmunition, Weapon, plan_shot};
use game::items::{ClientItem, ItemDefinition, ItemKey, Requirements};

fn definition(group: u8, number: u8) -> ItemDefinition {
    ItemDefinition {
        key: ItemKey("piece".to_owned()),
        client: ClientItem {
            group,
            number,
            level: None,
        },
        size: [1, 1],
        durability: 255,
        base_level: 0,
        requirements: Requirements::default(),
        classes: Vec::new(),
        equip: None,
        weapon: None,
        defense: None,
        blocking: 0,
        resistance: [0; 4],
        max_level: 0,
        upgrade_profile: None,
        options: BTreeSet::new(),
        skill: None,
    }
}

struct Held(ItemDefinition, u8);

impl Held {
    fn new(group: u8, number: u8, units: u8) -> Self {
        Self(definition(group, number), units)
    }

    fn item(&self) -> Weapon<'_> {
        Weapon {
            definition: &self.0,
            units: self.1,
        }
    }
}

fn shot(right: Option<&Held>, left: Option<&Held>) -> Result<Option<(u8, u8)>, NoAmmunition> {
    plan_shot(right.map(Held::item), left.map(Held::item)).map(|shot| shot.map(|shot| (shot.slot, shot.remaining)))
}

#[test]
fn a_bow_spends_one_arrow_from_the_right_hand() {
    let (arrows, bow) = (Held::new(4, 15, 255), Held::new(4, 0, 20));
    assert_eq!(shot(Some(&arrows), Some(&bow)), Ok(Some((0, 254))));
}

#[test]
fn a_crossbow_spends_one_bolt_from_the_left_hand() {
    let (crossbow, bolts) = (Held::new(4, 8, 20), Held::new(4, 7, 1));
    assert_eq!(shot(Some(&crossbow), Some(&bolts)), Ok(Some((1, 0))));
}

#[test]
fn a_bow_without_arrows_cannot_shoot() {
    let (bow, bolts, spent) = (Held::new(4, 0, 20), Held::new(4, 7, 9), Held::new(4, 15, 0));
    assert_eq!(shot(None, Some(&bow)), Err(NoAmmunition));
    assert_eq!(shot(Some(&bolts), Some(&bow)), Err(NoAmmunition));
    assert_eq!(shot(Some(&spent), Some(&bow)), Err(NoAmmunition));
}

#[test]
fn other_weapons_spend_nothing() {
    let (sword, shield) = (Held::new(0, 0, 20), Held::new(6, 0, 22));
    assert_eq!(shot(Some(&sword), Some(&shield)), Ok(None));
    assert_eq!(shot(None, None), Ok(None));
}

#[test]
fn extended_left_bows_spend_arrows() {
    let arrows = Held::new(4, 15, 2);
    for number in [20, 21] {
        let bow = Held::new(4, number, 20);
        assert_eq!(shot(Some(&arrows), Some(&bow)), Ok(Some((0, 1))), "bow 4,{number}");
    }
}

#[test]
fn extended_right_crossbows_spend_bolts() {
    let bolts = Held::new(4, 7, 2);
    for number in [22, 23, 31] {
        let crossbow = Held::new(4, number, 20);
        assert_eq!(
            shot(Some(&crossbow), Some(&bolts)),
            Ok(Some((1, 1))),
            "crossbow 4,{number}"
        );
    }
}
