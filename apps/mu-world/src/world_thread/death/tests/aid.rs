//! Lasting supports as they change the values a player fights and recovers with.

use std::time::Duration;

use game::inventory::equipment::EquipmentItem;
use game::items::{ClientItem, EquipKind, ItemDefinition, ItemInstance, ItemKey, ItemSkill, OptionKind, Requirements};
use game::skills::{Quantity, SkillKey, Terms};
use game::{Barrier, CombatAttributes, Fact, Fortitude, Halving, MonsterId, PlayerId, Raise, Support, SupportCast};

use super::super::super::EquipmentChange;
use super::super::DamageOutcome;
use super::strikes::with_bull_fighter;
use super::{Arena, PlayerCombat, knight};

const END: Duration = Duration::from_secs(60);
const BEFORE_END: Duration = Duration::from_secs(59);
const MAXIMUM_LIFE_123: [u8; 7] = [0xc1, 7, 0x26, 0xfe, 0, 123, 0];
const MAXIMUM_LIFE_110: [u8; 7] = [0xc1, 7, 0x26, 0xfe, 0, 110, 0];
const LIFE_110: [u8; 7] = [0xc1, 7, 0x26, 0xff, 0, 110, 0];

fn fixed(base: u16) -> Quantity {
    Quantity {
        terms: Terms {
            base: Some(base),
            ..Terms::default()
        },
        by_class: Vec::new(),
    }
}

pub(super) fn fortitude() -> Support {
    Support::Fortitude(Fortitude {
        percent: fixed(12),
        seconds: fixed(60),
    })
}

fn greater_defense() -> Support {
    Support::RaiseDefense(Raise {
        amount: fixed(20),
        seconds: fixed(60),
        class_percents: Vec::new(),
    })
}

fn barrier() -> Support {
    Support::Barrier(Barrier {
        percent: fixed(50),
        mana_cost_percent: 10,
        seconds: fixed(60),
    })
}

impl Arena {
    /// The player casts on themselves and the world applies it, as the session does.
    pub(super) fn buff(&mut self, player: PlayerId, support: &Support) {
        self.buff_holding(player, support, None);
    }

    fn buff_holding(&mut self, player: PlayerId, support: &Support, left_hand: Option<EquipmentItem<'_>>) {
        let skill = SkillKey("support".to_owned());
        let cast = SupportCast {
            caster: player,
            receiver: player,
            skill: &skill,
            support,
            stats: Requirements::default(),
            skill_level: 0,
            receiver_base_health: self.combat(player).support_base_health(),
            left_hand,
        };
        let now = self.sim.now;
        self.sim.world.support(cast, now).expect("accepted");
        self.sim.refresh_aid(player);
    }

    fn combat(&mut self, player: PlayerId) -> &mut PlayerCombat {
        let client = self.sim.clients.get_mut(&player).expect("joined");
        client.combat.as_mut().expect("combat")
    }

    fn values(&mut self, player: PlayerId) -> CombatAttributes {
        *self.combat(player).attributes()
    }
}

fn sturdier() -> CombatAttributes {
    CombatAttributes {
        max_health: 114.0,
        defense: knight().defense + 5,
        ..knight()
    }
}

impl Arena {
    /// The player's quiver empties, leaving `sturdier` worn and the paid lists with the full one.
    fn empty_quiver(&mut self, player: PlayerId) {
        let change = EquipmentChange {
            equipment: [0xff; 17],
            changes: Vec::new(),
            attributes: sturdier(),
            skills: Vec::new(),
        };
        let armed = crate::world_thread::attack::Loaded::worn(self.sim.combat_of(player).expect("in the world"));
        self.sim.change_equipment(player, change);
        let armed = armed.with_revision(self.sim.combat_of(player).expect("in the world").revision());
        self.sim
            .attacks
            .keep_loaded(player, 1, crate::world_thread::attack::Quiver::Loaded(armed));
    }

    fn paid_values(&self, player: PlayerId) -> CombatAttributes {
        let combat = self.sim.clients[&player].combat.as_ref().expect("combat");
        self.sim.attacks.loaded(player, Some(1), combat).expect("paid values")
    }
}

fn mana_left(mana: u8, ag: u32) -> [u8; 8] {
    let [high, low] = u16::try_from(ag).expect("ag").to_be_bytes();
    [0xc1, 8, 0x27, 0xff, 0, mana, high, low]
}

#[tokio::test]
async fn fortitude_raises_the_maximum_life_told_to_its_owner_and_does_not_add_up() {
    let mut arena = Arena::new().await;
    let mut hero = arena.hero("Alice", 1).await;
    let player = hero.player;

    arena.buff(player, &fortitude());
    arena.buff(player, &fortitude());

    assert_eq!(arena.values(player).max_health, 123.0);
    assert_eq!(arena.combat(player).support_base_health(), 110.0);
    hero.expects(&MAXIMUM_LIFE_123).await;
}

#[tokio::test]
async fn an_ended_fortitude_takes_back_the_life_above_the_maximum() {
    let mut arena = Arena::new().await;
    let mut hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    arena.buff(player, &fortitude());
    arena.combat(player).heal(100).expect("packet");

    arena.sim.expire_aid(BEFORE_END);
    assert_eq!(arena.combat(player).life(), 123.0);
    arena.sim.expire_aid(END);

    assert_eq!(arena.combat(player).life(), 110.0);
    assert_eq!(arena.values(player), knight());
    hero.expects(&LIFE_110).await;
    hero.expects(&MAXIMUM_LIFE_110).await;
    let at = |packet: [u8; 7]| hero.seen.windows(7).position(|window| window == packet);
    assert!(at(MAXIMUM_LIFE_110) < at(LIFE_110), "{:x?}", hero.seen);
}

#[tokio::test]
async fn a_heal_stops_at_the_maximum_and_always_tells_the_life() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    arena.hit(player, 50);

    let healed = arena.combat(player).heal(20).expect("packet");
    let full = arena.combat(player).heal(500).expect("packet");
    let again = arena.combat(player).heal(1).expect("packet");

    assert_eq!(healed.as_bytes(), [0xc1, 7, 0x26, 0xff, 0, 80, 0]);
    assert_eq!(full.as_bytes(), LIFE_110);
    assert_eq!(again.as_bytes(), LIFE_110);
}

#[tokio::test]
async fn a_buff_stays_over_new_equipment_without_adding_up() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    arena.buff(player, &greater_defense());

    arena.sim.refit_player(player, sturdier());
    arena.sim.refit_player(player, sturdier());

    assert_eq!(arena.values(player).defense, knight().defense + 25);
    arena.sim.expire_aid(END);
    assert_eq!(arena.values(player), sturdier());
}

#[tokio::test]
async fn a_level_refills_life_to_its_base_and_keeps_the_raised_maximum() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    arena.buff(player, &fortitude());

    arena.sim.refit_player(player, sturdier());
    arena.combat(player).refill_for_level(&sturdier());

    assert_eq!(arena.combat(player).life(), 114.0);
    // The 13 points were fixed when it was cast, over the 110 of then.
    assert_eq!(arena.values(player).max_health, 127.0);
    arena.combat(player).heal(100).expect("packet");
    assert_eq!(arena.combat(player).life(), 127.0);
    arena.sim.expire_aid(END);
    assert_eq!(arena.values(player).max_health, 114.0);
    assert_eq!(arena.combat(player).life(), 114.0);
}

#[tokio::test]
async fn a_buff_keeps_the_values_that_paid_for_loaded_shots() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    let paid = arena.combat(player).revision();

    arena.buff(player, &greater_defense());
    arena.sim.expire_aid(END);

    assert_eq!(arena.combat(player).revision(), paid);
}

#[tokio::test]
async fn a_barrier_takes_its_share_of_a_hit_for_mana_and_tells_both() {
    let mut arena = Arena::new().await;
    let mut hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    arena.buff(player, &barrier());

    let outcome = arena.hit(player, 40);

    assert_eq!(outcome, DamageOutcome::Hurt { life: 90 });
    assert_eq!(arena.combat(player).mana(), 18.0);
    let ag = arena.combat(player).ag();
    hero.expects(&mana_left(18, ag)).await;
}

#[tokio::test]
async fn a_barrier_is_gone_once_it_ends() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    arena.buff(player, &barrier());

    arena.sim.expire_aid(END);

    assert_eq!(arena.hit(player, 40), DamageOutcome::Hurt { life: 70 });
    assert_eq!(arena.combat(player).mana(), 20.0);
}

#[tokio::test]
async fn a_monster_blow_shows_what_the_barrier_let_through() {
    let mut arena = with_bull_fighter().await;
    let mut hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    let monster = arena.sim.world.monster_sightings(player)[0].monster;
    let unevasive = CombatAttributes {
        dodge: 0,
        defense: 3,
        ..knight()
    };
    arena.sim.refit_player(player, unevasive);
    arena.buff(player, &barrier());

    arena
        .sim
        .land_monster_blows(vec![Fact::MonsterStrike { monster, player }]);

    // Bare, this blow takes 16.
    hero.expects(&[0xc1, 8, 0xd7, 0, 1, 0, 8]).await;
    hero.expects(&[0xc1, 7, 0x26, 0xff, 0, 102, 0]).await;
}

#[tokio::test]
async fn death_ends_the_buffs_and_the_return_is_without_them() {
    let mut arena = Arena::new().await;
    let mut hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    arena.buff(player, &fortitude());
    arena.buff(player, &greater_defense());

    arena.hit(player, 500);

    assert_eq!(arena.values(player), knight());
    hero.expects(&MAXIMUM_LIFE_110).await;
    arena.sim.turn(Duration::from_secs(4));
    assert_eq!(arena.combat(player).life(), 110.0);
    assert_eq!(arena.values(player), knight());
}

#[tokio::test]
async fn a_buff_ends_on_time_while_its_owner_is_disconnected() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    arena.buff(player, &fortitude());
    arena.sim.detach(player).expect("kept in the world");

    arena.sim.expire_aid(END);

    assert_eq!(arena.values(player), knight());
}

#[tokio::test]
async fn a_buff_that_ends_no_longer_counts_for_shots_already_paid() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    arena.buff(player, &greater_defense());
    arena.empty_quiver(player);
    assert_eq!(arena.paid_values(player).defense, knight().defense + 20);

    arena.sim.expire_aid(END);

    assert_eq!(arena.paid_values(player), knight());
}

#[tokio::test]
async fn a_buff_cast_after_the_payment_counts_for_the_shots_already_paid() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    arena.empty_quiver(player);

    arena.buff(player, &greater_defense());

    assert_eq!(arena.paid_values(player).defense, knight().defense + 20);
}

#[tokio::test]
async fn death_leaves_no_buff_in_the_values_kept_for_paid_shots() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    arena.buff(player, &greater_defense());
    arena.empty_quiver(player);

    arena.hit(player, 500);

    assert_eq!(arena.paid_values(player).defense, knight().defense);
}

/// A shield whose skill option gives the skill the helpers cast.
fn guarding_shield() -> (ItemDefinition, ItemInstance) {
    let key = ItemKey("guarding_shield".to_owned());
    let definition = ItemDefinition {
        key: key.clone(),
        client: ClientItem {
            group: 6,
            number: 0,
            level: None,
        },
        size: [2, 2],
        durability: 20,
        base_level: 1,
        requirements: Requirements::default(),
        classes: Vec::new(),
        equip: Some(EquipKind::Shield),
        weapon: None,
        defense: None,
        blocking: 0,
        max_level: 15,
        upgrade_profile: None,
        options: [OptionKind::Skill].into(),
        resistance: [0; 4],
        skill: Some(ItemSkill::Grants(SkillKey("support".to_owned()))),
    };
    let instance = ItemInstance {
        definition: key,
        level: 0,
        durability: 20,
        options: [(OptionKind::Skill, 1)].into(),
    };
    (definition, instance)
}

/// A knight who cannot evade and has 3 defense, beside a bull fighter whose every blow is 19 before defense.
async fn knight_before_a_bull_fighter() -> (Arena, super::Hero, MonsterId) {
    let mut arena = with_bull_fighter().await;
    let hero = arena.hero("Alice", 1).await;
    let monster = arena.sim.world.monster_sightings(hero.player)[0].monster;
    let unevasive = CombatAttributes {
        dodge: 0,
        defense: 3,
        ..knight()
    };
    arena.sim.refit_player(hero.player, unevasive);
    (arena, hero, monster)
}

impl Arena {
    fn monster_blow(&mut self, monster: MonsterId, player: PlayerId) {
        self.sim
            .land_monster_blows(vec![Fact::MonsterStrike { monster, player }]);
    }
}

#[tokio::test]
async fn a_shield_guard_halves_a_monster_blow() {
    let (mut arena, mut hero, monster) = knight_before_a_bull_fighter().await;
    let player = hero.player;
    let guard = Support::Halving(Halving {
        percent: fixed(50),
        seconds: fixed(60),
    });
    let (definition, instance) = guarding_shield();
    let shield = EquipmentItem {
        definition: &definition,
        instance: &instance,
    };
    arena.buff_holding(player, &guard, Some(shield));

    arena.monster_blow(monster, player);

    // Unguarded, this blow takes 16.
    assert_eq!(arena.combat(player).life(), 102.0);
    hero.expects(&[0xc1, 8, 0xd7, 0, 1, 0, 8]).await;
}

#[tokio::test]
async fn greater_defense_softens_monster_blows_only_while_it_lasts() {
    let (mut arena, mut hero, monster) = knight_before_a_bull_fighter().await;
    let player = hero.player;
    let ten_more = Support::RaiseDefense(Raise {
        amount: fixed(10),
        seconds: fixed(60),
        class_percents: Vec::new(),
    });
    arena.buff(player, &ten_more);

    arena.monster_blow(monster, player);
    assert_eq!(arena.combat(player).life(), 104.0);
    hero.expects(&[0xc1, 8, 0xd7, 0, 1, 0, 6]).await;

    arena.sim.expire_aid(END);
    arena.monster_blow(monster, player);

    assert_eq!(arena.combat(player).life(), 88.0);
    hero.expects(&[0xc1, 8, 0xd7, 0, 1, 0, 16]).await;
}
