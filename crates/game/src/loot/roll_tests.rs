use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::num::{NonZeroU8, NonZeroU32};
use std::time::Duration;

use super::{
    CellOffset, ExtraZenRules, LevelDrops, LootCandidate, LootDeath, LootRoll, LootRules, LootTables, ZenRoll, roll,
};
use crate::items::{
    ClientItem, DurabilityRules, ItemCatalog, ItemDefinition, ItemInstance, ItemKey, OptionKind, Requirements,
};
use crate::{Attribute, Cell, Dice, ExactDecimal, KillRates, MonsterKind};

/// Rolls in order, each with the number of sides the game is expected to ask for.
struct Scripted(VecDeque<(u32, u32)>);

impl Dice for Scripted {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        let Some((expected, value)) = self.0.pop_front() else {
            panic!("unexpected roll with {sides} sides");
        };
        assert_eq!(sides.get(), expected, "sides of the roll");
        value
    }
}

const BILLION: u32 = 1_000_000_000;
const SWORD_OPTIONS: [OptionKind; 4] = [
    OptionKind::Skill,
    OptionKind::Luck,
    OptionKind::Additional,
    OptionKind::Excellent,
];

fn definition(key: &str, number: u8, options: &[OptionKind]) -> ItemDefinition {
    ItemDefinition {
        key: ItemKey(key.to_owned()),
        client: ClientItem {
            group: 0,
            number,
            level: None,
        },
        size: [1, 3],
        durability: 68,
        base_level: 20,
        requirements: Requirements::default(),
        classes: Vec::new(),
        equip: None,
        weapon: None,
        defense: None,
        blocking: 0,
        max_level: 11,
        options: options.iter().copied().collect::<BTreeSet<_>>(),
        resistance: [0; 4],
    }
}

fn catalog() -> ItemCatalog {
    let mut catalog = ItemCatalog::new(DurabilityRules {
        normal_bonus: [0, 1, 2, 3, 4, 6, 8, 10, 12, 14, 17, 21, 26, 32, 39, 47],
        excellent_bonus: 15,
    });
    catalog.insert(definition("sword", 0, &SWORD_OPTIONS)).unwrap();
    catalog.insert(definition("orb", 1, &[])).unwrap();
    catalog
}

fn candidate(key: &str, level: u8) -> LootCandidate {
    LootCandidate {
        definition: ItemKey(key.to_owned()),
        level,
        weight: NonZeroU32::MIN,
        units: None,
        evolves: false,
    }
}

fn monster(item_rate: u32, money_rate: u32) -> MonsterKind {
    MonsterKind {
        key: "bull_fighter".to_owned(),
        number: 0,
        attribute: Attribute(2),
        level: 6,
        life: NonZeroU32::MIN,
        min_damage: 0,
        max_damage: 0,
        defense: 0,
        magic_defense: 0,
        accuracy: 0,
        evasion: 0,
        move_range: 0,
        attack_type: 0,
        attack_range: 1,
        view_range: 1,
        move_interval: Duration::from_millis(400),
        attack_interval: Duration::from_millis(1600),
        respawn: Duration::from_secs(10),
        item_rate: NonZeroU32::new(item_rate).unwrap(),
        money_rate: NonZeroU32::new(money_rate).unwrap(),
        max_item_level: 5,
        skill: 0,
        resistances: [0; 4],
    }
}

struct Death {
    monster: MonsterKind,
    drops: LevelDrops,
    threshold: u32,
    chance: f64,
    zen: f64,
    vip: u32,
}

impl Default for Death {
    fn default() -> Self {
        Self {
            monster: monster(100, 20),
            drops: LevelDrops {
                common: vec![candidate("sword", 2)],
                excellent: vec![candidate("sword", 2)],
            },
            threshold: 70,
            chance: 1.0,
            zen: 1.0,
            vip: 0,
        }
    }
}

impl Death {
    /// Rolls with the script, which the death must consume whole.
    fn rolls(&self, script: &[(u32, u32)]) -> LootRoll {
        let mut dice = Scripted(script.iter().copied().collect());
        let loot = self.rolls_from(&mut dice);
        assert!(dice.0.is_empty(), "rolls left: {:?}", dice.0);
        loot
    }

    fn rolls_from(&self, dice: &mut Scripted) -> LootRoll {
        let tables = LootTables {
            levels: BTreeMap::from([(6, self.drops.clone())]),
        };
        let catalog = catalog();
        let death = LootDeath {
            monster: &self.monster,
            rates: KillRates::new(1.0, self.chance, self.zen).unwrap(),
            vip_drop_bonus_percent: self.vip,
            tables: &tables,
            catalog: &catalog,
        };
        let rules = LootRules {
            common_threshold: self.threshold,
            excellent_one_in: NonZeroU32::new(60),
            zen_threshold: 10,
            zen_extra: ExactDecimal::canonical(7.0).unwrap(),
            extra_zen: Some(ExtraZenRules {
                one_in: NonZeroU32::new(400).unwrap(),
                remainder: 1,
                offset_from: -2,
                offset_count: NonZeroU8::new(3).unwrap(),
            }),
        };
        roll(&death, &rules, dice)
    }

    /// Asserts that a common chance die of `value` lets an item through.
    fn gives_an_item(&self, value: u32) {
        self.gives_an_item_with(&[(self.monster.item_rate.get(), value)]);
    }

    fn gives_an_item_with(&self, chance: &[(u32, u32)]) {
        let mut script = vec![(60, 0)];
        script.extend_from_slice(chance);
        script.extend([(1, 0), (100, 99), (3, 0), (100, 99), (100, 99), (400, 0)]);
        assert!(self.rolls(&script).item.is_some());
    }
}

fn instance(key: &str, level: u8, durability: u8, options: &[(OptionKind, u8)]) -> ItemInstance {
    ItemInstance {
        definition: ItemKey(key.to_owned()),
        level,
        durability,
        options: options.iter().copied().collect(),
    }
}

/// The item of a common drop whose four option dice show these values.
fn common_item(additional: u32, tier: u32, skill: u32, luck: u32) -> ItemInstance {
    let script = [
        (60, 0),
        (100, 0),
        (1, 0),
        (100, additional),
        (3, tier),
        (100, skill),
        (100, luck),
        (400, 0),
    ];
    Death::default().rolls(&script).item.unwrap()
}

/// The item of an Excellent drop whose mask dice are `mask`, then its option dice.
fn excellent_item(mask: &[(u32, u32)], skill: u32, luck: u32) -> ItemInstance {
    let mut script = vec![(60, 1), (1, 0), (100, 0), (100, 99), (3, 0)];
    script.extend_from_slice(mask);
    script.extend([(100, skill), (100, luck), (400, 0)]);
    Death::default().rolls(&script).item.unwrap()
}

/// A death whose chance die fails, followed by the given Zen rolls.
fn without_item(death: &Death, zen: &[(u32, u32)]) -> ZenRoll {
    let mut script = vec![(60, 0), (death.monster.item_rate.get(), 99)];
    script.extend_from_slice(zen);
    let loot = death.rolls(&script);
    assert_eq!(loot.item, None);
    loot.zen
}

#[test]
fn a_common_chance_is_compared_below_the_threshold() {
    Death::default().gives_an_item(69);
    let above = [(60, 0), (100, 70), (20, 19), (400, 0)];
    assert_eq!(Death::default().rolls(&above).item, None);
}

#[test]
fn a_fractional_threshold_is_exact() {
    // 70 × 1.5 over 490 is 105 / 490 = 3 / 14.
    let death = Death {
        monster: monster(490, 20),
        chance: 1.5,
        ..Death::default()
    };
    death.gives_an_item(104);
    let zen_only = [(60, 0), (490, 105), (20, 19), (400, 0)];
    assert_eq!(death.rolls(&zen_only).item, None);
}

#[test]
fn a_fraction_of_a_face_is_settled_by_further_rolls() {
    // 70 × 0.42857142857142855 = 29.9999999999999985.
    let death = Death {
        monster: monster(130, 20),
        chance: 0.428_571_428_571_428_55,
        ..Death::default()
    };
    death.gives_an_item(28);
    death.gives_an_item_with(&[(130, 29), (BILLION, 0)]);
    let tied_to_the_end = [
        (60, 0),
        (130, 29),
        (BILLION, 999_999_999),
        (BILLION, 999_998_500),
        (20, 19),
        (400, 0),
    ];
    assert_eq!(death.rolls(&tied_to_the_end).item, None);
    let above = [(60, 0), (130, 30), (20, 19), (400, 0)];
    assert_eq!(death.rolls(&above).item, None);
}

#[test]
fn the_chance_never_passes_certainty() {
    let death = Death {
        chance: 5.0,
        ..Death::default()
    };
    death.gives_an_item(99);
}

#[test]
fn a_vip_bonus_adds_to_the_world_rate() {
    // 40 × (1.5 + 0.1) = 64; multiplying the bonus would give 66.
    let death = Death {
        threshold: 40,
        chance: 1.5,
        vip: 10,
        ..Death::default()
    };
    death.gives_an_item(63);
    assert_eq!(death.rolls(&[(60, 0), (100, 64), (20, 19), (400, 0)]).item, None);
}

#[test]
fn a_drop_appears_with_its_level_and_full_durability() {
    assert_eq!(common_item(99, 0, 99, 99), instance("sword", 2, 70, &[]));
}

#[test]
fn skill_is_rolled_before_luck() {
    assert_eq!(
        common_item(99, 0, 5, 5).options,
        BTreeMap::from([(OptionKind::Skill, 1)])
    );
}

#[test]
fn skill_needs_less_than_six_and_luck_less_than_four() {
    let both = BTreeMap::from([(OptionKind::Skill, 1), (OptionKind::Luck, 1)]);
    assert_eq!(common_item(99, 0, 5, 3).options, both);
    assert_eq!(common_item(99, 0, 6, 4).options, BTreeMap::new());
}

#[test]
fn additional_follows_both_dice() {
    let grades = |below: [u32; 3]| {
        [(below[0], 0), (below[1], 1), (below[2], 2)].map(|(additional, tier)| {
            common_item(additional, tier, 99, 99)
                .options
                .get(&OptionKind::Additional)
                .copied()
        })
    };
    assert_eq!(grades([3, 7, 11]), [Some(3), Some(2), Some(1)]);
    assert_eq!(grades([4, 8, 12]), [None, None, None]);
}

#[test]
fn only_one_in_sixty_takes_the_excellent_route() {
    for face in [0, 59] {
        let script = [(60, face), (100, 99), (20, 19), (400, 0)];
        assert_eq!(Death::default().rolls(&script).item, None);
    }
    let item = excellent_item(&[(100, 0), (6, 0), (100, 32)], 99, 99);
    assert!(item.options.contains_key(&OptionKind::Excellent));
}

#[test]
fn an_excellent_item_has_no_upgrade_and_always_its_skill() {
    let expected = instance("sword", 0, 83, &[(OptionKind::Skill, 1), (OptionKind::Excellent, 32)]);
    assert_eq!(excellent_item(&[(100, 0), (6, 5), (100, 32)], 99, 1), expected);
}

#[test]
fn an_excellent_item_is_rarely_lucky() {
    let item = excellent_item(&[(100, 0), (6, 0), (100, 32)], 99, 0);
    assert!(item.options.contains_key(&OptionKind::Luck));
}

#[test]
fn the_excellent_mask_can_repeat_a_bit() {
    let mask = [(100, 0), (6, 2), (100, 31), (6, 2), (100, 31), (6, 4), (100, 0)];
    let item = excellent_item(&mask, 99, 99);
    assert_eq!(item.options.get(&OptionKind::Excellent), Some(&20));
}

#[test]
fn a_definition_without_options_still_spends_the_same_rolls() {
    let death = Death {
        drops: LevelDrops {
            common: vec![candidate("orb", 0)],
            excellent: Vec::new(),
        },
        ..Death::default()
    };
    let script = [
        (60, 0),
        (100, 0),
        (1, 0),
        (100, 0),
        (3, 0),
        (100, 0),
        (100, 0),
        (400, 0),
    ];
    assert_eq!(death.rolls(&script).item, Some(instance("orb", 0, 68, &[])));
}

#[test]
fn weights_set_how_often_a_candidate_comes_out() {
    let heavy = LootCandidate {
        weight: NonZeroU32::new(3).unwrap(),
        ..candidate("sword", 0)
    };
    let death = Death {
        drops: LevelDrops {
            common: vec![heavy, candidate("orb", 0)],
            excellent: Vec::new(),
        },
        ..Death::default()
    };
    let key = |face| {
        let script = [
            (60, 0),
            (100, 0),
            (4, face),
            (100, 99),
            (3, 0),
            (100, 99),
            (100, 99),
            (400, 0),
        ];
        death.rolls(&script).item.unwrap().definition
    };
    assert_eq!(
        [key(2), key(3)],
        [ItemKey("sword".to_owned()), ItemKey("orb".to_owned())]
    );
}

#[test]
fn an_evolved_item_rarely_stays_excellent() {
    let death = Death {
        drops: LevelDrops {
            common: Vec::new(),
            excellent: vec![LootCandidate {
                evolves: true,
                ..candidate("sword", 2)
            }],
        },
        ..Death::default()
    };
    let kept = [
        (60, 1),
        (1, 0),
        (100, 1),
        (100, 0),
        (100, 99),
        (3, 0),
        (100, 0),
        (6, 0),
        (100, 32),
        (100, 99),
        (100, 99),
        (400, 0),
    ];
    assert!(
        death
            .rolls(&kept)
            .item
            .unwrap()
            .options
            .contains_key(&OptionKind::Excellent)
    );
    for face in [2, 0] {
        let lowered = [
            (60, 1),
            (1, 0),
            (100, face),
            (100, 0),
            (100, 99),
            (3, 0),
            (100, 99),
            (100, 99),
            (400, 0),
        ];
        assert_eq!(death.rolls(&lowered).item, Some(instance("sword", 0, 68, &[])));
    }
}

#[test]
fn an_excellent_item_still_needs_the_common_chance() {
    let script = [(60, 1), (1, 0), (100, 70), (20, 19), (400, 0)];
    assert_eq!(Death::default().rolls(&script).item, None);
}

#[test]
fn an_empty_excellent_reserve_still_tries_zen() {
    let death = Death {
        drops: LevelDrops {
            common: vec![candidate("sword", 2)],
            excellent: Vec::new(),
        },
        ..Death::default()
    };
    let script = [
        (60, 1),
        (20, 9),
        (400, 1),
        (3, 0),
        (3, 0),
        (3, 0),
        (3, 0),
        (3, 0),
        (3, 0),
        (3, 0),
        (3, 0),
    ];
    let loot = death.rolls(&script);
    assert_eq!(loot.item, None);
    assert!(loot.zen.ordinary);
    assert_eq!(loot.zen.extra_offsets, Some([CellOffset { x: -2, y: -2 }; 4]));
}

#[test]
fn a_level_without_candidates_leaves_no_item() {
    let death = Death {
        drops: LevelDrops::default(),
        ..Death::default()
    };
    assert_eq!(death.rolls(&[(60, 0), (100, 0), (20, 19), (400, 0)]).item, None);
}

#[test]
fn without_an_item_zen_has_its_own_gate() {
    assert!(without_item(&Death::default(), &[(20, 9), (400, 0)]).ordinary);
    assert!(!without_item(&Death::default(), &[(20, 10), (400, 0)]).ordinary);
}

#[test]
fn a_money_rate_of_one_always_passes() {
    let death = Death {
        monster: monster(100, 1),
        ..Death::default()
    };
    assert!(without_item(&death, &[(1, 0), (400, 0)]).ordinary);
}

#[test]
fn a_zero_zen_rate_spends_no_zen_rolls() {
    let death = Death {
        zen: 0.0,
        ..Death::default()
    };
    let mut dice = Scripted([(60, 0), (100, 99), (20, 0)].into());
    let loot = death.rolls_from(&mut dice);
    assert_eq!((loot.zen.ordinary, loot.zen.extra_offsets), (false, None));
    assert_eq!(dice.0, [(20, 0)], "the next roll is still there");
}

#[test]
fn extra_zen_needs_remainder_one() {
    for face in [0, 2, 399] {
        assert_eq!(
            without_item(&Death::default(), &[(20, 19), (400, face)]).extra_offsets,
            None
        );
    }
}

#[test]
fn extra_zen_falls_beside_an_item() {
    let mut script = vec![
        (60, 0),
        (100, 0),
        (1, 0),
        (100, 99),
        (3, 0),
        (100, 99),
        (100, 99),
        (400, 1),
    ];
    script.extend([0, 0, 0, 1, 1, 2, 2, 2].map(|face| (3, face)));
    let loot = Death::default().rolls(&script);
    assert!(loot.item.is_some());
    assert!(!loot.zen.ordinary);
    let cells = loot
        .zen
        .extra_offsets
        .unwrap()
        .map(|offset| offset.from_cell(Cell { x: 100, y: 100 }));
    let expected = [(98, 98), (98, 99), (99, 100), (100, 100)].map(|(x, y)| Some(Cell { x, y }));
    assert_eq!(cells, expected);
}

#[test]
fn a_stack_drops_with_the_units_of_its_candidate() {
    let potion = LootCandidate {
        units: NonZeroU8::new(1),
        ..candidate("orb", 0)
    };
    let death = Death {
        drops: LevelDrops {
            common: vec![potion],
            excellent: Vec::new(),
        },
        ..Death::default()
    };
    let script = [
        (60, 0),
        (100, 0),
        (1, 0),
        (100, 99),
        (3, 0),
        (100, 99),
        (100, 99),
        (400, 0),
    ];
    assert_eq!(death.rolls(&script).item, Some(instance("orb", 0, 1, &[])));
}

#[test]
fn a_candidate_the_catalog_cannot_describe_counts_as_no_item() {
    let death = Death {
        drops: LevelDrops {
            common: vec![candidate("sword", 12)],
            excellent: Vec::new(),
        },
        ..Death::default()
    };
    let script = [
        (60, 0),
        (100, 0),
        (1, 0),
        (100, 99),
        (3, 0),
        (100, 99),
        (100, 99),
        (20, 9),
        (400, 0),
    ];
    let loot = death.rolls(&script);
    assert_eq!(loot.item, None);
    assert!(loot.zen.ordinary);
}

#[test]
fn an_extra_pile_outside_the_map_has_no_cell() {
    let offset = CellOffset { x: -2, y: 0 };
    assert_eq!(offset.from_cell(Cell { x: 1, y: 100 }), None);
}
