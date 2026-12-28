use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::num::{NonZeroU8, NonZeroU32};
use std::time::Duration;

use super::zen_tests::numbers;
use super::{
    AdditionalTier, CellOffset, DropDurability, ExtraZenRules, LevelDrops, LootCandidate, LootDeath, LootRoll,
    MonsterDropNumbers, MonsterDropRules, MonsterDropRulesError, MonsterDropTableError, MonsterDropTables, OptionOdds,
    ZenAmounts, ZenRoll, roll, zen_amount,
};
use crate::items::{
    CatalogError, ClientItem, DurabilityRules, EquipKind, ItemCatalog, ItemDefinition, ItemInstance, ItemKey,
    ItemProblem, OptionKind, Requirements,
};
use crate::{
    Attribute, Cell, Dice, ExactDecimal, ExperienceProposal, ExperienceShare, KillId, KillRates, MonsterKind, PlayerId,
};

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
        upgrade_profile: None,
        options: options.iter().copied().collect::<BTreeSet<_>>(),
        resistance: [0; 4],
        skill: None,
    }
}

fn catalog() -> ItemCatalog {
    let mut catalog = ItemCatalog::new(DurabilityRules {
        normal_bonus: [0, 1, 2, 3, 4, 6, 8, 10, 12, 14, 17, 21, 26, 32, 38, 44],
        excellent_bonus: 15,
    });
    let sword = ItemDefinition {
        equip: Some(EquipKind::OneHand),
        ..definition("sword", 0, &SWORD_OPTIONS)
    };
    catalog.insert(sword).unwrap();
    catalog.insert(definition("orb", 1, &[])).unwrap();
    let potion = ItemDefinition {
        durability: 255,
        max_level: 0,
        ..definition("potion", 2, &[])
    };
    catalog.insert(potion).unwrap();
    catalog
}

fn candidate(key: &str, level: u8) -> LootCandidate {
    LootCandidate {
        definition: ItemKey(key.to_owned()),
        level,
        weight: NonZeroU32::MIN,
        durability: DropDurability::Full,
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
    other_levels: Vec<(u16, LevelDrops)>,
    numbers: MonsterDropNumbers,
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
            other_levels: Vec::new(),
            numbers: numbers(),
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

    fn rates(&self) -> KillRates {
        KillRates::new(1.0, self.chance, self.zen).unwrap()
    }

    fn rolls_from(&self, dice: &mut Scripted) -> LootRoll {
        let mut levels = BTreeMap::from([(6, self.drops.clone())]);
        levels.extend(self.other_levels.iter().cloned());
        let tables = MonsterDropTables::new(&levels, &catalog()).unwrap();
        let death = LootDeath {
            monster: &self.monster,
            rates: self.rates(),
            vip_drop_bonus_percent: self.vip,
            tables: &tables,
        };
        roll(&death, &MonsterDropRules::new(self.numbers).unwrap(), dice)
    }

    /// Prices what was rolled, with the same rates, over one share of `base`.
    fn prices(&self, zen: &ZenRoll, base: u64) -> ZenAmounts {
        let proposal = ExperienceProposal {
            kill: KillId::EXAMPLE,
            shares: vec![ExperienceShare {
                recipient: PlayerId::default(),
                base_experience: base,
            }],
            party_total: None,
        };
        let rules = MonsterDropRules::new(self.numbers).unwrap();
        zen_amount(zen, &proposal, self.rates(), &rules, ExactDecimal::ZERO)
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
fn a_face_on_the_whole_part_of_a_fractional_threshold_passes_on_its_own_roll() {
    // 70 × 0.42857142857142855 = 29.9999999999999985.
    let death = Death {
        monster: monster(130, 20),
        chance: 0.428_571_428_571_428_55,
        ..Death::default()
    };
    death.gives_an_item(29);
    let above = [(60, 0), (130, 30), (20, 19), (400, 0)];
    assert_eq!(death.rolls(&above).item, None);
}

#[test]
fn a_face_on_a_whole_threshold_fails() {
    // 70 × 1.5 = 105 exactly, although its product carries a zero decimal.
    let death = Death {
        monster: monster(490, 20),
        chance: 1.5,
        ..Death::default()
    };
    assert_eq!(death.rolls(&[(60, 0), (490, 105), (20, 19), (400, 0)]).item, None);
}

#[test]
fn a_threshold_below_one_lets_face_zero_through() {
    // 70 × 0.001 = 0.07, and zero is the only face of an item rate of one.
    let death = Death {
        monster: monster(1, 20),
        chance: 0.001,
        ..Death::default()
    };
    death.gives_an_item(0);
}

#[test]
fn a_half_threshold_splits_neighbouring_faces() {
    // 70 × 0.75 = 52.5.
    let death = Death {
        chance: 0.75,
        ..Death::default()
    };
    death.gives_an_item(52);
    assert_eq!(death.rolls(&[(60, 0), (100, 53), (20, 19), (400, 0)]).item, None);
}

#[test]
fn a_world_without_common_drops_gives_no_item_even_with_a_vip_bonus() {
    let death = Death {
        chance: 0.0,
        vip: 100,
        ..Death::default()
    };
    assert_eq!(death.rolls(&[(60, 0), (100, 0), (20, 19), (400, 0)]).item, None);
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
        numbers: forty(),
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
fn excellent_mask_attempts_use_the_replacement_thresholds_in_order() {
    let death = Death {
        numbers: MonsterDropNumbers {
            excellent_mask_below: [100, 50, 25, 0, 0, 0],
            ..numbers()
        },
        ..Death::default()
    };
    let script = [
        (60, 1),
        (1, 0),
        (100, 0),
        (100, 99),
        (3, 0),
        (100, 99),
        (6, 0),
        (100, 49),
        (6, 3),
        (100, 25),
        (100, 99),
        (100, 99),
        (400, 0),
    ];

    let item = death.rolls(&script).item.expect("an Excellent sword");
    assert_eq!(item.options.get(&OptionKind::Excellent), Some(&9));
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

/// A death whose Excellent reserve holds one item that needs an evolution.
fn evolved_reserve() -> Death {
    Death {
        drops: LevelDrops {
            common: Vec::new(),
            excellent: vec![LootCandidate {
                evolves: true,
                ..candidate("sword", 2)
            }],
        },
        ..Death::default()
    }
}

#[test]
fn an_evolved_item_stays_excellent_on_face_one() {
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
    let item = evolved_reserve().rolls(&kept).item.unwrap();
    assert!(item.options.contains_key(&OptionKind::Excellent));
}

#[test]
fn an_evolved_item_comes_out_common_on_other_faces() {
    let lowered = [
        (60, 1),
        (1, 0),
        (100, 2),
        (100, 0),
        (100, 99),
        (3, 0),
        (100, 99),
        (100, 99),
        (400, 0),
    ];
    let expected = instance("sword", 0, 68, &[]);
    assert_eq!(evolved_reserve().rolls(&lowered).item, Some(expected));
}

#[test]
fn an_evolved_item_is_lost_on_face_zero() {
    let loot = evolved_reserve().rolls(&[(60, 1), (1, 0), (100, 0), (20, 9), (400, 0)]);
    assert_eq!(loot.item, None);
    assert!(loot.zen.ordinary);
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
fn a_dropped_potion_has_the_units_of_its_candidate() {
    let potion = LootCandidate {
        durability: DropDurability::Units(NonZeroU8::MIN),
        ..candidate("potion", 0)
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
    assert_eq!(death.rolls(&script).item, Some(instance("potion", 0, 1, &[])));
}

fn tables_of(common: Vec<LootCandidate>) -> Result<MonsterDropTables, MonsterDropTableError> {
    let drops = LevelDrops {
        common,
        excellent: Vec::new(),
    };
    MonsterDropTables::new(&BTreeMap::from([(6, drops)]), &catalog())
}

fn rejected(candidate: LootCandidate) -> ItemProblem {
    match tables_of(vec![candidate]) {
        Err(MonsterDropTableError::InvalidItem {
            level: 6,
            source: CatalogError { problem, .. },
        }) => problem,
        other => panic!("expected an invalid item, got {other:?}"),
    }
}

#[test]
fn a_list_cannot_name_an_unknown_item() {
    let expected = MonsterDropTableError::UnknownItem {
        level: 6,
        definition: ItemKey("axe".to_owned()),
    };
    assert_eq!(tables_of(vec![candidate("axe", 0)]), Err(expected));
}

#[test]
fn a_list_cannot_upgrade_past_the_item() {
    assert_eq!(rejected(candidate("sword", 12)), ItemProblem::InvalidLevel);
}

#[test]
fn a_weapon_cannot_hold_more_units_than_its_durability() {
    let overfull = LootCandidate {
        durability: DropDurability::Units(NonZeroU8::new(69).unwrap()),
        ..candidate("sword", 0)
    };
    let expected = ItemProblem::InvalidDurability {
        current: 69,
        maximum: 68,
    };
    assert_eq!(rejected(overfull), expected);
}

/// A sword of `units`, alone in the Excellent reserve.
fn reserve_of(units: u8, evolves: bool) -> LevelDrops {
    LevelDrops {
        common: Vec::new(),
        excellent: vec![LootCandidate {
            durability: DropDurability::Units(NonZeroU8::new(units).unwrap()),
            evolves,
            ..candidate("sword", 0)
        }],
    }
}

fn reserve_tables(units: u8, evolves: bool) -> Result<MonsterDropTables, MonsterDropTableError> {
    MonsterDropTables::new(&BTreeMap::from([(6, reserve_of(units, evolves))]), &catalog())
}

#[test]
fn a_reserve_that_only_drops_excellent_holds_up_to_the_excellent_durability() {
    // The sword holds 68, or 83 when Excellent.
    let death = Death {
        drops: reserve_of(83, false),
        ..Death::default()
    };
    let script = [
        (60, 1),
        (1, 0),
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
    let item = death.rolls(&script).item.unwrap();
    assert_eq!(item.durability, 83);
    assert!(catalog().validate_instance(&item).is_ok());
    assert!(reserve_tables(69, false).is_ok());
    assert!(reserve_tables(84, false).is_err());
}

#[test]
fn a_reserve_that_may_turn_common_holds_up_to_the_common_durability() {
    assert!(reserve_tables(68, true).is_ok());
    assert!(reserve_tables(69, true).is_err());
}

#[test]
fn a_death_without_extras_pays_the_ordinary_pile() {
    let death = Death::default();
    for face in [0, 2] {
        let zen = without_item(&death, &[(20, 9), (400, face)]);
        let amounts = death.prices(&zen, 24);
        assert_eq!(amounts.ordinary, NonZeroU32::new(31).map(Ok));
        assert_eq!(amounts.extra, None);
    }
}

#[test]
fn the_excellent_route_takes_its_skill_and_luck_odds_from_the_rules() {
    let death = Death {
        numbers: MonsterDropNumbers {
            excellent_options: OptionOdds {
                skill_below: 0,
                luck_below: 100,
            },
            ..numbers()
        },
        ..Death::default()
    };
    let script = [
        (60, 1),
        (1, 0),
        (100, 0),
        (100, 99),
        (3, 0),
        (100, 0),
        (6, 0),
        (100, 32),
        (100, 0),
        (100, 99),
        (400, 0),
    ];
    let item = death.rolls(&script).item.unwrap();
    let expected = BTreeMap::from([(OptionKind::Luck, 1), (OptionKind::Excellent, 1)]);
    assert_eq!(item.options, expected);
}

#[test]
fn a_threshold_past_every_face_lets_the_highest_one_through() {
    let death = Death {
        chance: f64::MAX,
        ..Death::default()
    };
    death.gives_an_item(99);
}

#[test]
fn the_weights_of_a_list_must_fit_one_roll() {
    let weighing = |weight| LootCandidate {
        weight: NonZeroU32::new(weight).unwrap(),
        ..candidate("orb", 0)
    };
    assert!(tables_of(vec![weighing(u32::MAX - 1), weighing(1)]).is_ok());
    let expected = MonsterDropTableError::WeightOverflow {
        level: 6,
        total: u32::MAX,
        weight: 1,
    };
    assert_eq!(tables_of(vec![weighing(u32::MAX), weighing(1)]), Err(expected));
}

fn refused(numbers: MonsterDropNumbers) -> Option<MonsterDropRulesError> {
    MonsterDropRules::new(numbers).err()
}

#[test]
fn an_excellent_route_that_could_never_open_is_refused() {
    let one_sided = MonsterDropNumbers {
        excellent_one_in: Some(NonZeroU32::MIN),
        ..numbers()
    };
    assert_eq!(refused(one_sided), Some(MonsterDropRulesError::ExcellentNeverDrops));
}

#[test]
fn extra_piles_that_could_never_fall_or_land_are_refused() {
    let extra = numbers().extra_zen.unwrap();
    let with = |extra_zen| MonsterDropNumbers {
        extra_zen: Some(extra_zen),
        ..numbers()
    };
    let missed = with(ExtraZenRules {
        remainder: 400,
        ..extra
    });
    let expected = MonsterDropRulesError::ExtraRemainder {
        remainder: 400,
        one_in: extra.one_in,
    };
    assert_eq!(refused(missed), Some(expected));
    let far = with(ExtraZenRules {
        offset_from: 126,
        ..extra
    });
    let expected = MonsterDropRulesError::ExtraOffsets {
        from: 126,
        count: extra.offset_count,
    };
    assert_eq!(refused(far), Some(expected));
}

#[test]
fn option_odds_above_certainty_or_impossible_grades_are_refused() {
    let mut above = numbers();
    above.excellent_options.luck_below = 101;
    assert_eq!(refused(above), Some(MonsterDropRulesError::OptionOdds { below: 101 }));
    let mut grade = numbers();
    grade.additional[2].grade = 8;
    assert_eq!(
        refused(grade),
        Some(MonsterDropRulesError::AdditionalGrade { grade: 8 })
    );
}

#[test]
fn option_odds_come_from_the_rules() {
    let death = Death {
        numbers: MonsterDropNumbers {
            common_options: OptionOdds {
                skill_below: 0,
                luck_below: 100,
            },
            additional: [(100, 1); 3].map(|(below, grade)| AdditionalTier { below, grade }),
            ..numbers()
        },
        ..Death::default()
    };
    let script = [
        (60, 0),
        (100, 0),
        (1, 0),
        (100, 99),
        (3, 0),
        (100, 0),
        (100, 99),
        (400, 0),
    ];
    let expected = BTreeMap::from([(OptionKind::Additional, 1), (OptionKind::Luck, 1)]);
    assert_eq!(death.rolls(&script).item.unwrap().options, expected);
}

/// Another list at levels 5 and 7, around the level 6 of the sword.
fn neighbours() -> Vec<(u16, LevelDrops)> {
    let drops = LevelDrops {
        common: vec![candidate("orb", 0)],
        excellent: Vec::new(),
    };
    vec![(5, drops.clone()), (7, drops)]
}

#[test]
fn a_monster_only_drops_from_the_list_of_its_level() {
    let death = Death {
        other_levels: neighbours(),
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
    assert_eq!(death.rolls(&script).item, Some(instance("sword", 2, 70, &[])));
}

#[test]
fn a_monster_of_a_level_without_list_drops_no_item() {
    let mut death = Death {
        other_levels: neighbours(),
        ..Death::default()
    };
    death.monster.level = 8;
    assert_eq!(death.rolls(&[(60, 0), (100, 0), (20, 19), (400, 0)]).item, None);
}

#[test]
fn a_world_without_excellent_drops_or_extra_piles_rolls_for_neither() {
    let death = Death {
        numbers: MonsterDropNumbers {
            excellent_one_in: None,
            extra_zen: None,
            ..numbers()
        },
        ..Death::default()
    };
    let loot = death.rolls(&[(100, 99), (20, 9)]);
    assert!(loot.zen.ordinary);
    assert_eq!(loot.zen.extra_offsets, None);
}

/// A common threshold of 40, as in the plan's rate trial.
fn forty() -> MonsterDropNumbers {
    MonsterDropNumbers {
        common_threshold: 40,
        ..numbers()
    }
}

#[test]
fn each_death_is_compared_with_its_own_rate() {
    let at = |chance| Death {
        numbers: forty(),
        chance,
        ..Death::default()
    };
    let fails = |death: &Death, face| death.rolls(&[(60, 0), (100, face), (20, 19), (400, 0)]).item;
    at(1.0).gives_an_item(39);
    assert_eq!((fails(&at(1.0), 40), fails(&at(1.0), 50)), (None, None));
    at(1.5).gives_an_item(50);
    at(1.5).gives_an_item(59);
    assert_eq!(fails(&at(1.5), 60), None);
}

const EIGHT_AXES: [(u32, u32); 8] = [(3, 0); 8];

fn paid(amounts: ZenAmounts) -> (Option<u32>, Option<u32>) {
    let value =
        |pile: Option<Result<NonZeroU32, _>>| pile.and_then(Result::<_, super::ZenLoss>::ok).map(NonZeroU32::get);
    (value(amounts.ordinary), value(amounts.extra))
}

/// What a death without item pays when both Zen gates open.
fn both_piles(zen_rate: f64, base: u64) -> (Option<u32>, Option<u32>) {
    let death = Death {
        zen: zen_rate,
        ..Death::default()
    };
    let mut gates = vec![(20, 9), (400, 1)];
    gates.extend(EIGHT_AXES);
    let zen = without_item(&death, &gates);
    paid(death.prices(&zen, base))
}

#[test]
fn a_death_pays_both_piles_with_its_zen_rate() {
    assert_eq!(both_piles(1.0, 3), (Some(10), Some(3)));
    assert_eq!(both_piles(2500.0, 3), (Some(7_507), Some(7_500)));
    assert_eq!(both_piles(2500.0, 24), (Some(60_007), Some(60_000)));
}

#[test]
fn a_death_whose_product_is_zero_still_spends_its_rolls() {
    assert_eq!(both_piles(0.1, 3), (None, None));
}

#[test]
fn an_item_leaves_its_extra_piles_and_no_ordinary_one() {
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
    script.extend(EIGHT_AXES);
    let death = Death::default();
    let loot = death.rolls(&script);
    assert_eq!(paid(death.prices(&loot.zen, 24)), (None, Some(24)));
}

#[test]
fn a_failed_ordinary_gate_still_leaves_the_extra_piles() {
    let mut gates = vec![(20, 10), (400, 1)];
    gates.extend(EIGHT_AXES);
    let death = Death::default();
    let zen = without_item(&death, &gates);
    assert_eq!(paid(death.prices(&zen, 24)), (None, Some(24)));
}

#[test]
fn an_extra_pile_outside_the_map_has_no_cell() {
    let offset = CellOffset { x: -2, y: 0 };
    assert_eq!(offset.from_cell(Cell { x: 1, y: 100 }), None);
}
