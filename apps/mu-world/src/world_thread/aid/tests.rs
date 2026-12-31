use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroU8, NonZeroUsize};
use std::sync::Arc;
use std::time::{Duration, Instant};

use game::items::ClassRequirement;
use game::skills::{
    AreaLimits, ClientSkill, Quantity, Restored, SkillAction, SkillBook, SkillCatalog, SkillKey, SkillKind, SkillPlace,
    SkillRequirements, SkillTarget, Terms,
};
use game::{
    Arrival, AttackReachRules, AttackSpeedMode, AttackSpeedRules, Cell, ClassKey, CombatAttributes, CountedHands,
    Direction, Fortitude, MapNumber, MapRules, PlayerId, Stats, Support, Terrain, WeaponReach, World,
};
use protocol::TextEncoding;

use crate::combat::PlayerCombat;
use crate::dice::SystemDice;
use crate::world_thread::cast::{CastRequest, QueuedCast};
use crate::world_thread::movement::Movement;
use crate::world_thread::{
    Attachment, AttackRules, Client, Features, Simulation, VisibleIndex, WorldLimits, simulation,
};

const INDEX: u16 = 1;
const ELF: &str = "fairy_elf";

fn flat(base: u16) -> Quantity {
    Quantity {
        terms: Terms {
            base: Some(base),
            ..Terms::default()
        },
        by_class: Vec::new(),
    }
}

fn kind(key: &str, number: u8, mana: u16, support: Support) -> SkillKind {
    SkillKind {
        key: SkillKey(key.to_owned()),
        client: ClientSkill { number },
        classes: vec![ClassRequirement {
            key: ClassKey(ELF.to_owned()),
            promoted: false,
        }],
        requires: SkillRequirements::default(),
        mana,
        ag: 0,
        range: 6,
        target: SkillTarget::Ally,
        action: SkillAction::Support(support),
    }
}

fn catalog() -> SkillCatalog {
    let fortitude = Support::Fortitude(Fortitude {
        percent: flat(12),
        seconds: flat(60),
    });
    let mut catalog = SkillCatalog::default();
    for skill in [
        kind("greater_fortitude", 48, 20, fortitude),
        kind("heal", 26, 10, Support::Heal(flat(100))),
    ] {
        catalog.insert(skill).expect("distinct skills");
    }
    catalog
}

fn attributes() -> CombatAttributes {
    CombatAttributes {
        level: 7,
        right_hand: [1, 2],
        left_hand: [1, 2],
        counted_hands: CountedHands::Left,
        reach: WeaponReach::Hand,
        magic_damage: [1, 2],
        energy: 10,
        magic_rise: 0,
        attack_rating: 1,
        defense: 1,
        dodge: 1,
        attack_speed: 1,
        magic_speed: 1,
        attack_interval_speed: 1,
        critical_rate: 0,
        excellent_rate: 0,
        damage_reduction: 0,
        damage_reflect: 0,
        equipment_recovery: Default::default(),
        zen_bonus_percent: 0,
        damage_bonus: 0,
        ammunition_damage: None,
        resistances: [0; 4],
        substitutions: Default::default(),
        max_health: 110.0,
        max_mana: 100.0,
        max_ag: 20,
    }
}

fn attack_rules(skills: Arc<SkillCatalog>) -> AttackRules {
    let tenths = |value| NonZeroU8::new(value).expect("a positive reach");
    let ms = Duration::from_millis;
    let speed = AttackSpeedRules::new(
        AttackSpeedMode::Observe,
        NonZeroU8::MIN,
        ms(800),
        Duration::ZERO,
        ms(200),
    );
    AttackRules {
        speed: speed.expect("valid rules"),
        reach: AttackReachRules {
            hand: tenths(18),
            spear: tenths(22),
            bow: tenths(60),
        },
        skills,
        area_skills: AreaLimits {
            window: ms(8000),
            lists_per_cast: 5,
            targets_per_list: 5,
        },
    }
}

fn full_book(skills: &SkillCatalog) -> SkillBook {
    let keys: BTreeSet<_> = skills.kinds().map(|kind| kind.key.clone()).collect();
    let mut book = SkillBook::new(20, keys.clone());
    for (position, skill) in (0..).zip(keys) {
        let place = SkillPlace {
            position,
            skill,
            level: 0,
        };
        assert_eq!(book.restore(place), Restored::Listed);
    }
    book
}

/// An elf with 50 of 110 life and every skill of the catalog.
fn elf() -> (Simulation, PlayerId) {
    let skills = Arc::new(catalog());
    let map = MapRules {
        terrain: Terrain::new(Box::new([0; 65_536])),
        view_cells: 15,
        step: Duration::from_millis(10),
        start_tolerance_cells: 3,
        longest_path_steps: 14,
    };
    let mut world = World::new(
        BTreeMap::from([(MapNumber(0), map)]),
        crate::test_monsters::HIT_RULES,
        crate::test_monsters::engagement_rules(),
    );
    let arrival = Arrival {
        name: "Elf".into(),
        class: ClassKey(ELF.into()),
        map: MapNumber(0),
        cell: Cell { x: 100, y: 100 },
        facing: Direction::South,
    };
    let player = world.enter_indexed(arrival, INDEX, &mut Vec::new()).expect("enters");
    let stats = Stats {
        strength: 1,
        agility: 1,
        vitality: 1,
        energy: 1,
        command: None,
    };
    assert!(world.set_stats(player, stats));
    let limits = WorldLimits {
        pending_messages_per_player: NonZeroUsize::MIN,
        messages_per_player_per_turn: NonZeroUsize::new(2).expect("two"),
        text_encoding: TextEncoding::Windows1252,
        trade_invite_duration: Duration::from_secs(30),
    };
    let features = Features {
        attacks: Some(attack_rules(Arc::clone(&skills))),
        ..Features::default()
    };
    let dice = SystemDice::from_system().expect("dice");
    let (_, mut sim, _) = simulation(world, limits, dice, features);
    let combat = PlayerCombat::entering(attributes(), 50.0, 100.0)
        .of_class(ELF)
        .with_skills(full_book(&skills), skills);
    let client = Client {
        name: "Elf".into(),
        index: VisibleIndex::Unmanaged(INDEX),
        attachment: Attachment::Detached,
        equipment: crate::profile::EMPTY_APPEARANCE,
        combat: Some(combat),
        death: None,
        fallen: None,
        reputation_clock: Default::default(),
        concealed_aid: Default::default(),
    };
    sim.clients.insert(player, client);
    (sim, player)
}

fn queue_on_self(sim: &mut Simulation, player: PlayerId, skill: &str) {
    let request = CastRequest {
        player,
        player_index: INDEX,
        skill: Some(SkillKey(skill.to_owned())),
        target: INDEX,
        received: Instant::now(),
    };
    let cast = QueuedCast::admit(&sim.world, request);
    sim.pending.entry(player).or_default().push_back(Movement::Cast(cast));
}

#[test]
fn a_buff_counts_for_what_comes_next_in_the_same_turn() {
    let (mut sim, player) = elf();
    queue_on_self(&mut sim, player, "greater_fortitude");
    queue_on_self(&mut sim, player, "heal");

    sim.turn(Duration::from_secs(1));

    let combat = sim.clients[&player].combat.as_ref().expect("combat");
    // The heal reaches the maximum that fortitude raised from 110, and both casts are paid.
    assert_eq!((combat.life(), combat.mana()), (123.0, 70.0));
}

#[test]
fn a_support_on_a_disconnected_player_costs_nothing() {
    let (mut sim, player) = elf();
    queue_on_self(&mut sim, player, "heal");
    sim.world.set_connected(player, false);

    sim.turn(Duration::from_secs(1));

    let combat = sim.clients[&player].combat.as_ref().expect("combat");
    assert_eq!((combat.life(), combat.mana()), (50.0, 100.0));
}
