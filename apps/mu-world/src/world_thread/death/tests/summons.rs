use std::collections::BTreeSet;
use std::num::{NonZeroU8, NonZeroU32};
use std::sync::Arc;
use std::time::{Duration, Instant};

use game::items::ClassRequirement;
use game::skills::{AreaLimits, ClientSkill, SkillAction, SkillBook, SkillCatalog, SkillKey, SkillKind, SkillTarget};
use game::{AttackReachRules, AttackSpeedMode, AttackSpeedRules, Attribute, ClassKey, MonsterKind, PlayerId};
use tokio::net::TcpStream;
use tokio::sync::oneshot;

use super::{Arena, knight};
use crate::combat::PlayerCombat;
use crate::world_thread::cast::CastRequest;
use crate::world_thread::{AttackRules, ToWorld};

#[tokio::test]
async fn reconnecting_before_the_next_turn_does_not_keep_the_summon() {
    let (mut arena, player, _hero) = summoner().await;
    let _socket = reconnect(&mut arena, player).await;
    arena.sim.turn(Duration::from_secs(2));
    assert_eq!(arena.sim.world.summon_of(player), None);
}

#[tokio::test]
async fn a_lost_connection_shows_observers_the_summon_leaving() {
    let (mut arena, player, _hero) = summoner().await;
    let mut observer = arena.hero("Bobby", 2).await;
    detach(&mut arena, player);
    observer.expects(&[0xc1, 6, 0x14, 1, 0, 1]).await;
}

#[tokio::test]
async fn a_summon_still_queued_does_not_arrive_after_reconnecting() {
    let (mut arena, hero) = caster().await;
    cast(&mut arena, hero.player);
    let _socket = reconnect(&mut arena, hero.player).await;
    arena.sim.turn(Duration::from_secs(1));
    assert_eq!(arena.sim.world.summon_of(hero.player), None);
}

#[tokio::test]
async fn an_owner_revived_by_the_next_turn_comes_back_without_the_summon() {
    let (mut arena, player, _hero) = summoner().await;
    arena.hit(player, 500);
    arena.sim.turn(Duration::from_secs(10));
    assert!(!arena.sim.is_dead(player), "the hero is back");
    assert_eq!(arena.sim.world.summon_of(player), None);
}

#[tokio::test]
async fn a_death_tells_the_owner_and_observers_at_once_that_the_summon_left() {
    let (mut arena, player, mut owner) = summoner().await;
    let mut observer = arena.hero("Bobby", 2).await;
    arena.hit(player, 500);
    owner.expects(&[0xc1, 5, 0xf3, 0x20, 0]).await;
    observer.expects(&[0xc1, 6, 0x14, 1, 0, 1]).await;
}

#[tokio::test]
async fn a_summoned_goblin_damages_a_player_in_the_world_turn() {
    let (mut arena, owner, victim, _hero) = summon_opponent().await;
    aim_summon(&mut arena, owner);
    for tick in 51..200 {
        arena.sim.turn(Duration::from_millis(20 * tick));
        let life = arena.sim.clients[&victim.player]
            .combat
            .as_ref()
            .expect("combat")
            .life();
        if life < 110.0 {
            assert_eq!(life, 104.0, "the goblin rolls 9 against defense 3");
            return;
        }
    }
    panic!("the summoned goblin did not land a blow");
}

pub(super) async fn summon_opponent() -> (Arena, PlayerId, super::Hero, super::Hero) {
    summon_opponent_with_life(NonZeroU32::MIN).await
}

pub(super) async fn summon_opponent_with_life(life: NonZeroU32) -> (Arena, PlayerId, super::Hero, super::Hero) {
    let (mut arena, hero) = caster_with_goblin(MonsterKind { life, ..goblin() }).await;
    let owner = hero.player;
    cast(&mut arena, owner);
    arena.sim.turn(Duration::from_secs(1));
    assert!(arena.sim.world.summon_of(owner).is_some(), "the goblin arrives");
    let victim = arena.hero("Bobby", 2).await;
    arena.sim.world.set_monster_rules(super::strikes::rules());
    arena.sim.world.set_versus_rules(Some(game::VersusRules {
        minimum_level: std::num::NonZeroU16::MIN.saturating_add(5),
        automatic_area_targets: game::AutomaticAreaTargets::MonstersOnly,
    }));
    for player in [owner, victim.player] {
        let combat = arena
            .sim
            .clients
            .get_mut(&player)
            .expect("joined")
            .combat
            .as_mut()
            .expect("combat");
        let mut attributes = *combat.attributes();
        attributes.level = 6;
        // The owner's swing points the summon without damaging the victim.
        attributes.attack_rating = 0;
        attributes.dodge = 0;
        attributes.defense = 3;
        combat.refit(attributes).expect("eligible fighters");
    }
    (arena, owner, victim, hero)
}

fn aim_summon(arena: &mut Arena, owner: PlayerId) {
    use crate::world_thread::AttackRequest;
    arena.sim.handle(ToWorld::Attack(AttackRequest {
        player: owner,
        player_index: 1,
        target: 2,
        action: 0x78,
        facing: game::Direction::East,
        received: Instant::now(),
        aimed: None,
        weapon: game::WeaponReach::Hand,
        projectile: None,
        hold: None,
        emptied: None,
    }));
}

#[tokio::test]
async fn a_summon_never_shows_a_swing_at_a_player_its_owner_just_grouped_with() {
    assert!(
        shows_summon_swing(|arena, _, _| enable_summon_party(arena)).await,
        "the control must show a swing"
    );
    assert!(!shows_summon_swing(join_summon_party).await);
}

#[tokio::test]
async fn a_summon_never_shows_a_swing_at_a_player_who_is_leaving() {
    assert!(shows_summon_swing(|_, _, _| {}).await, "the control must show a swing");
    assert!(
        !shows_summon_swing(|arena, _, victim| {
            assert!(arena.sim.stop_for_exit(victim).is_some());
            assert!(
                arena.sim.world.where_is(victim).is_some(),
                "the leaver is still on the map"
            );
        })
        .await
    );
}

#[tokio::test]
async fn a_summon_can_show_a_swing_at_a_detached_player_during_grace() {
    assert!(shows_summon_swing(|arena, _, victim| detach(arena, victim)).await);
}

async fn shows_summon_swing(change: impl FnOnce(&mut Arena, PlayerId, PlayerId)) -> bool {
    let (mut arena, owner, victim, mut observer) = summon_opponent().await;
    aim_summon(&mut arena, owner);
    arena.sim.turn(Duration::from_millis(1020));
    change(&mut arena, owner, victim.player);
    let seen = arena.sim.world.monster_sightings(owner)[0];
    let [high, low] = seen.index.to_be_bytes();
    fence_summon_turn(&arena, &mut observer, 0xea).await;
    let start = observer.seen.len();
    arena.sim.turn(Duration::from_secs(3));
    fence_summon_turn(&arena, &mut observer, 0xeb).await;
    let swing = [0xc1, 7, 0x18, high, low];
    observer.seen[start..].windows(swing.len()).any(|bytes| bytes == swing)
}

pub(super) async fn fence_summon_turn(arena: &Arena, observer: &mut super::Hero, fence: u8) {
    let barrier = protocol::Packet::short(0xfb, &[fence]).expect("turn marker");
    let connection = arena.sim.clients[&observer.player]
        .connection()
        .expect("still attached");
    assert!(connection.outbox.push_all(vec![barrier]).is_ok());
    observer.expects(&[0xc1, 4, 0xfb, fence]).await;
}

fn enable_summon_party(arena: &mut Arena) {
    use game::party::{Parties, PartyRules};
    arena.sim.parties = Some(Parties::new(
        PartyRules::new(5, 130, Duration::from_secs(5), Duration::from_secs(1), 10).expect("party rules"),
    ));
}

fn join_summon_party(arena: &mut Arena, owner: PlayerId, victim: PlayerId) {
    use crate::world_thread::party::PartyAction;
    enable_summon_party(arena);
    let by_owner = arena.sim.clients[&owner]
        .connection()
        .expect("owner attached")
        .outbox
        .clone();
    let by_victim = arena.sim.clients[&victim]
        .connection()
        .expect("victim attached")
        .outbox
        .clone();
    let now = Instant::now();
    arena
        .sim
        .handle_party((owner, 1, &by_owner), PartyAction::Invite(2), now);
    arena.sim.handle_party(
        (victim, 2, &by_victim),
        PartyAction::Answer {
            inviter: 1,
            accept: true,
        },
        now,
    );
    assert!(
        arena
            .sim
            .parties
            .as_ref()
            .expect("parties")
            .slots_of(owner)
            .expect("joined")
            .contains(&Some(victim))
    );
}

fn detach(arena: &mut Arena, player: PlayerId) {
    let (safe, _detached) = oneshot::channel();
    arena.sim.handle(ToWorld::Detach { player, safe });
}

/// Both messages are handled with no turn between them; the socket keeps the new connection open.
pub(super) async fn reconnect(arena: &mut Arena, player: PlayerId) -> TcpStream {
    reconnect_at(arena, player, 1).await
}

async fn reconnect_at(arena: &mut Arena, player: PlayerId, player_index: u16) -> TcpStream {
    let socket = TcpStream::connect(arena.address).await.expect("connect");
    let outbox = arena.outboxes.recv().await.expect("outbox");
    detach(arena, player);
    let (attached, mut returned) = oneshot::channel();
    arena.sim.handle(ToWorld::Reattach {
        player,
        player_index,
        outbox,
        session: None,
        introduce: Box::new(|_, _| true),
        attached,
    });
    assert!(returned.try_recv().is_ok(), "the connection returns");
    socket
}

/// A hero with a goblin already out, and the connection that keeps the hero.
pub(super) async fn summoner() -> (Arena, PlayerId, super::Hero) {
    summoner_with_defense(0).await
}

pub(super) async fn summoner_with_defense(defense: u32) -> (Arena, PlayerId, super::Hero) {
    let kind = MonsterKind { defense, ..goblin() };
    let (mut arena, hero) = caster_with_goblin(kind).await;
    let player = hero.player;
    cast(&mut arena, player);
    arena.sim.turn(Duration::from_secs(1));
    assert!(arena.sim.world.summon_of(player).is_some(), "the goblin arrives");
    (arena, player, hero)
}

/// A hero who holds the summon skill.
async fn caster() -> (Arena, super::Hero) {
    caster_with_goblin(goblin()).await
}

async fn caster_with_goblin(kind: MonsterKind) -> (Arena, super::Hero) {
    let mut arena = Arena::new().await;
    assert!(
        arena
            .sim
            .world
            .set_monsters(
                &[kind],
                &[],
                &mut arena.sim.dice,
                crate::test_monsters::monster_limits()
            )
            .is_ok()
    );
    arena.sim.attacks.rules = Some(rules());
    let hero = arena.hero("Alice", 1).await;
    let key = summon_key();
    let mut book = SkillBook::new(20, BTreeSet::from([key.clone()]));
    assert!(book.learn(&key, 0).is_some());
    let client = arena.sim.clients.get_mut(&hero.player).expect("client");
    client.combat = Some(PlayerCombat::entering(knight(), 110.0, 20.0).with_skills(book, rules().skills));
    (arena, hero)
}

fn cast(arena: &mut Arena, player: PlayerId) {
    arena.sim.handle(ToWorld::Cast(CastRequest {
        player,
        player_index: 1,
        skill: Some(summon_key()),
        target: 1,
        received: Instant::now(),
    }));
}

fn summon_key() -> SkillKey {
    SkillKey("summon_goblin".into())
}

pub(super) fn rules() -> AttackRules {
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
        skills: Arc::new(catalog()),
        area_skills: AreaLimits {
            window: ms(8000),
            lists_per_cast: 5,
            targets_per_list: 5,
        },
    }
}

fn catalog() -> SkillCatalog {
    let mut catalog = SkillCatalog::default();
    let skill = SkillKind {
        key: summon_key(),
        client: ClientSkill { number: 30 },
        classes: vec![ClassRequirement {
            key: ClassKey("dark_knight".into()),
            promoted: false,
        }],
        requires: Default::default(),
        mana: 0,
        ag: 0,
        range: 0,
        target: SkillTarget::Caster,
        action: SkillAction::Summon {
            monster: "goblin".into(),
        },
    };
    catalog.insert(skill).expect("one skill");
    catalog
}

fn goblin() -> MonsterKind {
    MonsterKind {
        key: "goblin".into(),
        number: 26,
        attribute: Attribute(2),
        level: 3,
        life: NonZeroU32::MIN,
        min_damage: 9,
        max_damage: 9,
        defense: 0,
        magic_defense: 0,
        accuracy: 1,
        evasion: 0,
        move_range: 0,
        attack_type: 0,
        attack_range: 1,
        view_range: 5,
        move_interval: Duration::from_millis(400),
        attack_interval: Duration::from_millis(1600),
        respawn: Duration::from_secs(600),
        item_rate: NonZeroU32::MIN,
        money_rate: NonZeroU32::MIN,
        max_item_level: 0,
        skill: 0,
        resistances: [0; 4],
    }
}

#[tokio::test]
async fn a_player_killing_a_summon_shows_the_death_to_three_clients() {
    let (mut arena, summoner, mut killer, mut owner) = summon_opponent().await;
    let mut witness = arena.hero("Witness", 3).await;
    let index = arena.sim.world.monster_sightings(summoner)[0].index;
    let [high, low] = index.to_be_bytes();
    strike_summon(&mut arena, killer.player, index);

    let died = [0xc1, 5, 0x17, high, low];
    owner.expects_after(&mut 0, &[0xc1, 5, 0xf3, 0x20, 0]).await;
    for hero in [&mut owner, &mut killer, &mut witness] {
        fence_summon_turn(&arena, hero, 0xec).await;
        assert_eq!(
            hero.seen.windows(died.len()).filter(|packet| *packet == died).count(),
            1
        );
        assert!(
            !hero
                .seen
                .windows(6)
                .any(|packet| packet == [0xc1, 6, 0x14, 1, high, low])
        );
    }
    let life = owner
        .seen
        .windows(5)
        .position(|packet| packet == [0xc1, 5, 0xf3, 0x20, 0])
        .expect("owner life");
    let death = owner
        .seen
        .windows(5)
        .position(|packet| packet == died)
        .expect("owner death");
    assert!(life < death);
    assert!(
        !killer
            .seen
            .windows(5)
            .any(|packet| packet == [0xc1, 8, 0xd7, high, low])
    );
    assert!(arena.sim.world.summon_of(summoner).is_none());
    assert!(!arena.sim.is_dead(summoner));
}

fn strike_summon(arena: &mut Arena, killer: PlayerId, index: u16) {
    queue_bare_attack(arena, killer, index);
    arena.sim.turn(Duration::from_millis(1020));
}

pub(super) fn queue_bare_attack(arena: &mut Arena, killer: PlayerId, index: u16) {
    use crate::world_thread::AttackRequest;
    let combat = arena
        .sim
        .clients
        .get_mut(&killer)
        .expect("killer")
        .combat
        .as_mut()
        .expect("combat");
    let mut attributes = *combat.attributes();
    attributes.attack_rating = 100;
    combat.refit(attributes).expect("ready to attack");
    let request = AttackRequest {
        player: killer,
        player_index: arena.sim.clients[&killer].index.number(),
        target: index,
        action: 0x78,
        facing: game::Direction::East,
        received: Instant::now(),
        aimed: None,
        weapon: game::WeaponReach::Hand,
        projectile: None,
        hold: None,
        emptied: None,
    };
    arena.sim.handle(ToWorld::Attack(request));
}

#[tokio::test]
async fn killing_a_goblin_recovers_on_the_first_tick_after_the_deadline_with_its_number_free() {
    let (mut arena, owner, mut killer, _) = summon_opponent().await;
    let index = arena.sim.world.monster_sightings(owner)[0].index;
    prepare_summon_recovery(&mut arena, killer.player, 1);
    strike_summon(&mut arena, killer.player, index);
    assert!(arena.sim.world.summon_of(owner).is_none());
    assert_eq!(arena.sim.world.summon_level_at(index), Some(3));
    for tick in [3019, 3020] {
        arena.sim.turn(Duration::from_millis(tick));
        assert_eq!(arena.sim.combat_of(killer.player).unwrap().life(), 40.0);
    }
    fence_summon_turn(&arena, &mut killer, 0xed).await;
    let mut cursor = killer.seen.len();

    arena.sim.turn(Duration::from_millis(3021));

    killer
        .expects_after(&mut cursor, &[0xc1, 7, 0x26, 0xff, 0, 43, 0])
        .await;
    killer.expects_after(&mut cursor, &[0xc1, 8, 0x27, 0xff, 0, 6]).await;
}

fn prepare_summon_recovery(arena: &mut Arena, player: PlayerId, mana_per_kill: u32) {
    let mut attributes = knight();
    attributes.level = 6;
    attributes.equipment_recovery.mana_per_kill = mana_per_kill;
    super::recovery::equip_for_recovery(arena, player, attributes, (40.0, 4.0), &super::recovery::generation());
}

#[tokio::test]
async fn leaving_discards_the_pending_recovery_from_a_summon_kill() {
    let (mut arena, owner, killer, _) = summon_opponent().await;
    prepare_summon_recovery(&mut arena, killer.player, 0);
    let index = arena.sim.world.monster_sightings(owner)[0].index;
    strike_summon(&mut arena, killer.player, index);

    arena.sim.stop_for_exit(killer.player).expect("starts leaving");
    arena.sim.turn(Duration::from_millis(3021));

    let saved = arena.sim.save_snapshot(killer.player, true).unwrap().condition.unwrap();
    assert_eq!((saved.health, saved.mana), (40.0, 4.0));
}

#[tokio::test]
async fn death_discards_the_pending_recovery_from_a_summon_kill() {
    let (mut arena, owner, killer, _) = summon_opponent().await;
    prepare_summon_recovery(&mut arena, killer.player, 0);
    let index = arena.sim.world.monster_sightings(owner)[0].index;
    strike_summon(&mut arena, killer.player, index);

    arena.hit(killer.player, 500);
    arena.sim.turn(Duration::from_millis(3021));

    assert!(arena.sim.is_dead(killer.player));
    assert_eq!(arena.sim.combat_of(killer.player).unwrap().life(), 0.0);
}

#[tokio::test]
async fn rejoining_during_grace_preserves_pending_recovery_from_a_summon_kill() {
    let (mut arena, owner, mut killer, _) = summon_opponent().await;
    prepare_summon_recovery(&mut arena, killer.player, 0);
    let index = arena.sim.world.monster_sightings(owner)[0].index;
    strike_summon(&mut arena, killer.player, index);

    killer.socket = reconnect_at(&mut arena, killer.player, 2).await;
    arena.sim.turn(Duration::from_millis(3020));
    assert_eq!(arena.sim.combat_of(killer.player).unwrap().life(), 40.0);
    arena.sim.turn(Duration::from_millis(3021));
    killer.expects(&[0xc1, 7, 0x26, 0xff, 0, 43, 0]).await;
}

#[tokio::test]
async fn a_directed_miss_reports_d7_before_the_cast_only_to_the_attacker() {
    reports_directed_summon_result(0, 4).await;
}

#[tokio::test]
async fn a_normal_zero_reports_d7_only_to_the_attacker_and_no_summon_life() {
    reports_directed_summon_result(100, 0).await;
}

async fn reports_directed_summon_result(attack_rating: u32, damage_type: u8) {
    let (mut arena, owner_id, mut attacker, mut owner) = summon_opponent().await;
    let mut witness = arena.hero("Witness", 3).await;
    let index = arena.sim.world.monster_sightings(owner_id)[0].index;
    let [high, low] = index.to_be_bytes();
    let result = [0xc1, 8, 0xd7, high, low, 0, 0, damage_type];
    let cast = [0xc3, 8, 0x19, 17, 0, 2, high | 0x80, low];

    for hero in [&mut owner, &mut attacker, &mut witness] {
        fence_summon_turn(&arena, hero, 0xea).await;
    }
    let start = [owner.seen.len(), attacker.seen.len(), witness.seen.len()];
    cast_at_summon(&mut arena, attacker.player, index, attack_rating);
    arena.sim.turn(Duration::from_millis(1020));

    assert_summon_cast_order(&mut attacker, start[1], result, cast, damage_type).await;
    let attacker_id = attacker.player;
    assert_summon_cast_reports(&arena, &mut owner, start[0], cast, attacker_id).await;
    assert_summon_cast_reports(&arena, &mut attacker, start[1], cast, attacker_id).await;
    assert_summon_cast_reports(&arena, &mut witness, start[2], cast, attacker_id).await;
    assert!(arena.sim.world.summon_of(owner_id).is_some());
}

async fn assert_summon_cast_order(
    attacker: &mut super::Hero,
    mut cursor: usize,
    result: [u8; 8],
    cast: [u8; 8],
    damage_type: u8,
) {
    let ordered = if damage_type == 4 {
        [result, cast]
    } else {
        [cast, result]
    };
    for packet in ordered {
        attacker.expects_after(&mut cursor, &packet).await;
    }
}

async fn assert_summon_cast_reports(
    arena: &Arena,
    hero: &mut super::Hero,
    start: usize,
    cast: [u8; 8],
    attacker: PlayerId,
) {
    fence_summon_turn(arena, hero, 0xeb).await;
    let packets = &hero.seen[start..];
    assert!(packets.windows(cast.len()).any(|packet| packet == cast));
    assert!(!packets.windows(4).any(|packet| packet == [0xc1, 5, 0xf3, 0x20]));
    if hero.player != attacker {
        assert!(!packets.windows(3).any(|packet| packet == [0xc1, 8, 0xd7]));
    }
}

fn cast_at_summon(arena: &mut Arena, player: PlayerId, index: u16, attack_rating: u32) {
    use game::skills::{Quantity, SkillDamage, Terms};

    let key = SkillKey("test_directed_skill".into());
    let mut skills = catalog();
    skills
        .insert(SkillKind {
            key: key.clone(),
            client: ClientSkill { number: 17 },
            classes: vec![ClassRequirement {
                key: ClassKey("dark_knight".into()),
                promoted: false,
            }],
            requires: Default::default(),
            mana: 0,
            ag: 0,
            range: 6,
            target: SkillTarget::Enemy,
            action: SkillAction::Damage(SkillDamage::Weapon {
                percent: Quantity {
                    terms: Terms {
                        base: Some(1),
                        ..Terms::default()
                    },
                    ..Quantity::default()
                },
                element: None,
            }),
        })
        .expect("directed skill");
    let skills = Arc::new(skills);
    let mut book = SkillBook::new(20, BTreeSet::from([key.clone()]));
    assert!(book.learn(&key, 0).is_some());
    let combat = &mut arena.sim.clients.get_mut(&player).expect("attacker").combat;
    let mut attributes = *combat.as_ref().expect("combat").attributes();
    attributes.attack_rating = attack_rating;
    *combat = Some(PlayerCombat::entering(attributes, 110.0, 20.0).with_skills(book, skills.clone()));
    arena.sim.attacks.rules.as_mut().expect("attack rules").skills = skills;
    arena.sim.handle(ToWorld::Cast(CastRequest {
        player,
        player_index: 2,
        skill: Some(key),
        target: index,
        received: Instant::now(),
    }));
}
