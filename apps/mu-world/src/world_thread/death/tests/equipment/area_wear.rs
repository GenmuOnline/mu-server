use crate::world_thread::cast::CastRequest;
use crate::world_thread::{AreaOrder, AreaRequest, Arming, AttackRequest, LooseRequest, PaidProjectile, ToWorld};
use game::ammunition::{NoAmmunition, Shot};
use game::skills::{AreaLimits, ClientSkill, SkillAction, SkillCatalog, SkillDamage, SkillKey, SkillKind, SkillTarget};
use game::{Cell, Spawn, SpawnFacing, WeaponReach};

use super::*;

const BOW_SKILL: &str = "fixture_bow_skill";

#[sqlx::test]
async fn a_paid_basic_shot_keeps_its_last_arrow_after_banked_wear(pool: PgPool) {
    let mut arena = monster_arena(6, 1).await;
    let (mut hero, inventory) = bow_user(&mut arena, &pool, 10, SkillTarget::Listed { radius: 4 }).await;
    let target = monster_indices(&arena, hero.player)[0];
    queue_basic_shot(&mut arena, hero.player, &inventory, target);
    bank_bow_wear(&mut arena, hero.player, &inventory);

    // F19 and F40: at 9/20 the bow reaches 29, plus two for the arrow and minus six for defense.
    arena.sim.dice.script([(180, 3), (12, 0), (14, 13), (26, 1)]);
    arena.sim.turn(Duration::from_millis(20));
    assert_monster_damage(&mut hero, target, 25).await;
    assert_eq!(inventory.state.lock().unwrap().slots[&1].instance.durability, 8);
}

#[sqlx::test]
async fn a_paid_basic_shot_keeps_its_last_arrow_after_the_preceding_blow_wears_the_bow(pool: PgPool) {
    let mut arena = monster_arena(6, 2).await;
    arena.sim.limits.messages_per_player_per_turn = NonZeroUsize::MIN.saturating_add(1);
    let (mut hero, inventory) = bow_user(&mut arena, &pool, 10, SkillTarget::Listed { radius: 4 }).await;
    equip_arrows(&mut arena, hero.player, &inventory, 2, 2);
    let targets = monster_indices(&arena, hero.player);
    for &target in &targets {
        queue_basic_shot(&mut arena, hero.player, &inventory, target);
    }

    arena.sim.dice.script([
        (180, 3),
        (12, 0),
        (15, 14),
        (26, 1),
        (180, 3),
        (12, 0),
        (14, 13),
        (26, 1),
    ]);
    arena.sim.turn(Duration::from_millis(20));
    assert_monster_damage(&mut hero, targets[0], 26).await;
    assert_monster_damage(&mut hero, targets[1], 25).await;
    assert_eq!(inventory.state.lock().unwrap().slots[&1].instance.durability, 8);
}

#[sqlx::test]
async fn a_paid_basic_shot_cannot_use_a_different_short_bow(pool: PgPool) {
    let mut arena = monster_arena(6, 1).await;
    let (hero, inventory) = bow_user(&mut arena, &pool, 10, SkillTarget::Listed { radius: 4 }).await;
    let target = monster_indices(&arena, hero.player)[0];
    queue_basic_shot(&mut arena, hero.player, &inventory, target);
    replace_bow(&mut arena, hero.player, &inventory);
    equip_arrows(&mut arena, hero.player, &inventory, 2, 1);

    arena.sim.dice.script([]);
    arena.sim.turn(Duration::from_millis(20));
    assert_eq!(inventory.state.lock().unwrap().slots[&1].instance.durability, 10);
}

#[sqlx::test]
async fn a_paid_basic_shot_keeps_its_ordinary_arrow_after_an_equipment_change(pool: PgPool) {
    let mut arena = monster_arena(6, 1).await;
    let (mut hero, inventory) = bow_user(&mut arena, &pool, 10, SkillTarget::Listed { radius: 4 }).await;
    equip_arrows(&mut arena, hero.player, &inventory, 0, 2);
    let target = monster_indices(&arena, hero.player)[0];
    queue_basic_shot(&mut arena, hero.player, &inventory, target);
    equip_arrows(&mut arena, hero.player, &inventory, 2, 1);

    arena.sim.dice.script([(180, 3), (12, 0), (14, 13), (26, 1)]);
    arena.sim.turn(Duration::from_millis(20));
    assert_monster_damage(&mut hero, target, 24).await;
}

fn bank_bow_wear(arena: &mut Arena, player: PlayerId, inventory: &SharedInventory) {
    let held = inventory.state.lock().unwrap().wear.hold();
    let weapons = crate::world_thread::attack::WeaponWear::of(arena.sim.combat_of(player).unwrap());
    let blow = crate::world_thread::attack::Struck {
        weapons,
        defense: 6,
        stroke: game::durability::Stroke::Physical,
    };
    arena.sim.wear_before_telling(player, [blow], &mut [], None);
    assert_eq!(inventory.state.lock().unwrap().slots[&1].instance.durability, 10);
    drop(held);
}

fn queue_basic_shot(arena: &mut Arena, player: PlayerId, inventory: &SharedInventory, target: u16) {
    let (remaining, projectile) = {
        let state = inventory.state.lock().unwrap();
        let arrow = &state.slots[&0].instance;
        let payment = PaidProjectile {
            weapon: state.slots[&1].id,
            grade: arrow.level,
        };
        (arrow.durability - 1, payment)
    };
    let emptied = spend_fixture_arrow(arena, player, inventory, remaining);
    arena.sim.handle(ToWorld::Attack(AttackRequest {
        player,
        player_index: 1,
        target,
        action: 0x78,
        facing: Direction::East,
        received: std::time::Instant::now(),
        aimed: arena
            .sim
            .world
            .living_monster_in_view(player, target)
            .map(game::Target::Monster),
        weapon: WeaponReach::Bow,
        projectile: Some(projectile),
        emptied,
        hold: None,
    }));
}

#[sqlx::test]
async fn the_paid_last_arrow_keeps_its_bonus_after_the_bow_wears_in_a_list(pool: PgPool) {
    let mut arena = monster_arena(6, 2).await;
    let (mut hero, inventory) = bow_user(&mut arena, &pool, 10, SkillTarget::Listed { radius: 4 }).await;
    queue_bow_release(&mut arena, hero.player, &inventory);
    arena.sim.turn(Duration::from_millis(20));
    let targets = monster_indices(&arena, hero.player);
    assert_eq!(targets.len(), 2);

    // F19 and F40: the bow hand reaches 30, then 29. The +2 arrow adds 2 to each.
    arena.sim.dice.script([
        (180, 3),
        (12, 0),
        (15, 14),
        (26, 1),
        (180, 3),
        (12, 0),
        (14, 13),
        (26, 1),
    ]);
    queue_bow_area(
        &mut arena,
        hero.player,
        AreaOrder::Hits {
            skill: Some(bow_skill()),
            targets: targets.clone(),
        },
        Arming {
            shot: Err(NoAmmunition),
            held: None,
        },
    );
    arena.sim.turn(Duration::from_millis(30));

    assert_monster_damage(&mut hero, targets[0], 26).await;
    assert_monster_damage(&mut hero, targets[1], 25).await;
    hero.expects(&[0xc1, 6, 0x2a, 1, 9, 0]).await;
}

#[sqlx::test]
async fn the_paid_last_arrow_keeps_its_bonus_in_a_second_list(pool: PgPool) {
    let mut arena = monster_arena(6, 2).await;
    let (mut hero, inventory) = bow_user(&mut arena, &pool, 10, SkillTarget::Listed { radius: 4 }).await;
    queue_bow_release(&mut arena, hero.player, &inventory);
    arena.sim.turn(Duration::from_millis(20));
    let targets = monster_indices(&arena, hero.player);
    assert_eq!(targets.len(), 2);

    // F19 and F40: the bow hand reaches 30, then 29. The +2 arrow adds 2 to each.
    arena.sim.dice.script([
        (180, 3),
        (12, 0),
        (15, 14),
        (26, 1),
        (180, 3),
        (12, 0),
        (14, 13),
        (26, 1),
    ]);
    for (target, turn) in targets.iter().copied().zip([30, 40]) {
        queue_bow_area(
            &mut arena,
            hero.player,
            AreaOrder::Hits {
                skill: Some(bow_skill()),
                targets: vec![target],
            },
            Arming {
                shot: Err(NoAmmunition),
                held: None,
            },
        );
        arena.sim.turn(Duration::from_millis(turn));
    }

    assert_monster_damage(&mut hero, targets[0], 26).await;
    assert_monster_damage(&mut hero, targets[1], 25).await;
    hero.expects(&[0xc1, 6, 0x2a, 1, 9, 0]).await;
}

#[sqlx::test]
async fn banked_wear_between_paid_lists_keeps_the_arrow_on_the_worn_bow(pool: PgPool) {
    let mut arena = monster_arena(6, 2).await;
    let (mut hero, inventory) = bow_user(&mut arena, &pool, 10, SkillTarget::Listed { radius: 4 }).await;
    queue_bow_release(&mut arena, hero.player, &inventory);
    arena.sim.turn(Duration::from_millis(20));
    let targets = monster_indices(&arena, hero.player);

    let write = inventory.hold().await;
    let held = inventory.state.lock().unwrap().wear.hold();
    arena.sim.dice.script([(180, 3), (12, 0), (15, 14), (26, 1)]);
    queue_bow_list(&mut arena, hero.player, targets[0]);
    arena.sim.turn(Duration::from_millis(30));
    assert_monster_damage(&mut hero, targets[0], 26).await;
    assert_eq!(inventory.state.lock().unwrap().slots[&1].instance.durability, 10);
    drop(held);
    drop(write);

    // The banked unit puts the same Short Bow at 9/20 before the second list.
    arena.sim.turn(Duration::from_millis(40));
    assert_eq!(inventory.state.lock().unwrap().slots[&1].instance.durability, 9);
    arena.sim.dice.script([(180, 3), (12, 0), (14, 13), (26, 1)]);
    queue_bow_list(&mut arena, hero.player, targets[1]);
    arena.sim.turn(Duration::from_millis(50));
    assert_monster_damage(&mut hero, targets[1], 25).await;
}

#[sqlx::test]
async fn a_different_short_bow_cannot_inherit_the_list_paid_by_the_original(pool: PgPool) {
    let mut arena = monster_arena(6, 1).await;
    let (hero, inventory) = bow_user(&mut arena, &pool, 10, SkillTarget::Listed { radius: 4 }).await;
    queue_bow_release(&mut arena, hero.player, &inventory);
    arena.sim.turn(Duration::from_millis(20));
    let target = monster_indices(&arena, hero.player)[0];

    inventory.state.lock().unwrap().slots.get_mut(&1).unwrap().id = ItemId::from_u128(3);
    let attributes = arena.sim.gear_attributes(hero.player).unwrap();
    arena.sim.handle(ToWorld::EquipmentChanged {
        player: hero.player,
        change: EquipmentChange {
            equipment: crate::profile::EMPTY_APPEARANCE,
            changes: Vec::new(),
            attributes,
            skills: Vec::new(),
        },
    });

    arena.sim.dice.script([]);
    queue_bow_list(&mut arena, hero.player, target);
    arena.sim.turn(Duration::from_millis(30));
}

#[sqlx::test]
async fn banked_wear_before_releasing_the_last_arrow_changes_the_first_list(pool: PgPool) {
    let mut arena = monster_arena(6, 1).await;
    let (mut hero, inventory) = bow_user(&mut arena, &pool, 10, SkillTarget::Listed { radius: 4 }).await;
    queue_bow_release(&mut arena, hero.player, &inventory);
    bank_bow_wear(&mut arena, hero.player, &inventory);
    arena.sim.turn(Duration::from_millis(20));

    assert_eq!(inventory.state.lock().unwrap().slots[&1].instance.durability, 9);
    let target = monster_indices(&arena, hero.player)[0];
    // At 9/20 the maximum is 29, plus two for the arrow and minus six for defense.
    arena.sim.dice.script([(180, 3), (12, 0), (14, 13), (26, 1)]);
    queue_bow_list(&mut arena, hero.player, target);
    arena.sim.turn(Duration::from_millis(30));
    assert_monster_damage(&mut hero, target, 25).await;
}

#[sqlx::test]
async fn a_bow_replaced_before_release_does_not_inherit_the_paid_list(pool: PgPool) {
    let mut arena = monster_arena(6, 1).await;
    let (hero, inventory) = bow_user(&mut arena, &pool, 10, SkillTarget::Listed { radius: 4 }).await;
    queue_bow_release(&mut arena, hero.player, &inventory);
    replace_bow(&mut arena, hero.player, &inventory);
    arena.sim.turn(Duration::from_millis(20));

    let target = monster_indices(&arena, hero.player)[0];
    arena.sim.dice.script([]);
    queue_bow_list(&mut arena, hero.player, target);
    arena.sim.turn(Duration::from_millis(30));
}

#[sqlx::test]
async fn a_new_announcement_replaces_the_paid_arrow_with_the_current_projectile(pool: PgPool) {
    let mut arena = monster_arena(6, 1).await;
    let (mut hero, inventory) = bow_user(&mut arena, &pool, 10, SkillTarget::Listed { radius: 4 }).await;
    queue_bow_release(&mut arena, hero.player, &inventory);
    arena.sim.turn(Duration::from_millis(20));
    equip_arrows(&mut arena, hero.player, &inventory, 0, 2);
    queue_paid_window(&mut arena, hero.player, &inventory, 30, None);
    arena.sim.turn(Duration::from_millis(40));

    let target = monster_indices(&arena, hero.player)[0];
    arena.sim.dice.script([(180, 3), (12, 0), (14, 13), (26, 1)]);
    queue_bow_list(&mut arena, hero.player, target);
    arena.sim.turn(Duration::from_millis(50));
    assert_monster_damage(&mut hero, target, 24).await;
}

#[sqlx::test]
async fn targeted_window_replaces_an_older_paid_grade(pool: PgPool) {
    let mut arena = monster_arena(6, 2).await;
    let (mut hero, inventory) = bow_user(&mut arena, &pool, 20, SkillTarget::Listed { radius: 4 }).await;
    queue_bow_release(&mut arena, hero.player, &inventory);
    arena.sim.turn(Duration::from_millis(20));
    equip_arrows(&mut arena, hero.player, &inventory, 0, 2);
    let targets = monster_indices(&arena, hero.player);

    queue_paid_window(&mut arena, hero.player, &inventory, 30, Some(targets[0]));
    arena.sim.dice.script([(180, 3), (12, 0), (14, 13), (26, 1)]);
    arena.sim.turn(Duration::from_millis(40));
    assert_monster_damage(&mut hero, targets[0], 24).await;
    ice_list(&mut arena, &mut hero, targets[1], 50, (14, 24)).await;
}

#[sqlx::test]
async fn targeted_window_keeps_its_own_last_arrow_after_replacing_the_bow(pool: PgPool) {
    let mut arena = monster_arena(6, 2).await;
    let (mut hero, inventory) = bow_user(&mut arena, &pool, 20, SkillTarget::Listed { radius: 4 }).await;
    queue_bow_release(&mut arena, hero.player, &inventory);
    arena.sim.turn(Duration::from_millis(20));
    replace_bow(&mut arena, hero.player, &inventory);
    equip_arrows(&mut arena, hero.player, &inventory, 1, 1);
    let targets = monster_indices(&arena, hero.player);
    arena.sim.dice.script([]);
    queue_bow_list(&mut arena, hero.player, targets[0]);
    arena.sim.turn(Duration::from_millis(30));

    queue_paid_window(&mut arena, hero.player, &inventory, 40, Some(targets[0]));
    arena.sim.dice.script([(180, 3), (12, 0), (14, 13), (26, 1)]);
    arena.sim.turn(Duration::from_millis(50));
    assert_monster_damage(&mut hero, targets[0], 25).await;
    ice_list(&mut arena, &mut hero, targets[1], 60, (14, 25)).await;
}

#[sqlx::test]
async fn targeted_window_keeps_an_ordinary_payment_after_upgrading_the_equipped_arrows(pool: PgPool) {
    let mut arena = monster_arena(6, 3).await;
    let (mut hero, inventory) = bow_user(&mut arena, &pool, 20, SkillTarget::Listed { radius: 4 }).await;
    equip_arrows(&mut arena, hero.player, &inventory, 0, 1);
    let targets = monster_indices(&arena, hero.player);
    queue_paid_window(&mut arena, hero.player, &inventory, 10, Some(targets[0]));
    arena.sim.dice.script([(180, 3), (12, 0), (14, 13), (26, 1)]);
    arena.sim.turn(Duration::from_millis(20));
    ice_list(&mut arena, &mut hero, targets[1], 30, (14, 24)).await;
    equip_arrows(&mut arena, hero.player, &inventory, 2, 1);
    ice_list(&mut arena, &mut hero, targets[2], 40, (14, 24)).await;
}

#[sqlx::test]
async fn a_rejected_cast_and_an_unlisted_shot_leave_the_older_window_paid(pool: PgPool) {
    let mut arena = monster_arena(6, 2).await;
    let (mut hero, inventory) = bow_user(&mut arena, &pool, 20, SkillTarget::Listed { radius: 4 }).await;
    queue_bow_release(&mut arena, hero.player, &inventory);
    arena.sim.turn(Duration::from_millis(20));
    let window = arena.sim.world.area_window(hero.player).expect("the paid list window");
    equip_arrows(&mut arena, hero.player, &inventory, 0, 2);

    let (held, mut admitted) = oneshot::channel();
    send_targeted(
        &mut arena,
        hero.player,
        SkillKey("ice_arrow".into()),
        u16::MAX,
        Arming {
            shot: Ok(Some(Shot { slot: 0, remaining: 1 })),
            held: Some(held),
        },
    );
    arena.sim.turn(Duration::from_millis(30));
    assert_eq!(admitted.try_recv(), Err(oneshot::error::TryRecvError::Closed));
    assert_eq!(arena.sim.world.area_window(hero.player), Some(window));

    let targets = monster_indices(&arena, hero.player);
    queue_paid_cast(
        &mut arena,
        hero.player,
        &inventory,
        40,
        Some((SkillKey("unlisted_bow_skill".into()), targets[0])),
    );
    arena.sim.dice.script([(180, 3), (12, 0), (14, 13), (26, 1)]);
    arena.sim.turn(Duration::from_millis(50));
    assert_monster_damage(&mut hero, targets[0], 24).await;
    assert_eq!(arena.sim.world.area_window(hero.player), Some(window));

    arena.sim.dice.script([(180, 3), (12, 0), (15, 14), (26, 1)]);
    queue_bow_list(&mut arena, hero.player, targets[1]);
    arena.sim.turn(Duration::from_millis(60));
    assert_monster_damage(&mut hero, targets[1], 26).await;
}

async fn ice_list(arena: &mut Arena, hero: &mut Hero, target: u16, now: u64, (sides, damage): (u32, u16)) {
    arena.sim.dice.script([(180, 3), (12, 0), (sides, sides - 1), (26, 1)]);
    queue_list(arena, hero.player, SkillKey("ice_arrow".into()), target);
    arena.sim.turn(Duration::from_millis(now));
    assert_monster_damage(hero, target, damage).await;
}

fn replace_bow(arena: &mut Arena, player: PlayerId, inventory: &SharedInventory) {
    inventory.state.lock().unwrap().slots.get_mut(&1).unwrap().id = ItemId::from_u128(4);
    announce_equipment(arena, player);
}

fn equip_arrows(arena: &mut Arena, player: PlayerId, inventory: &SharedInventory, level: u8, durability: u8) {
    inventory.state.lock().unwrap().slots.insert(
        0,
        crate::character_inventory::CharacterItem {
            id: ItemId::from_u128(3),
            instance: game::items::ItemInstance {
                definition: game::items::ItemKey("arrow".into()),
                level,
                durability,
                options: std::collections::BTreeMap::new(),
            },
        },
    );
    announce_equipment(arena, player);
}

fn announce_equipment(arena: &mut Arena, player: PlayerId) {
    let attributes = arena.sim.gear_attributes(player).unwrap();
    arena.sim.handle(ToWorld::EquipmentChanged {
        player,
        change: EquipmentChange {
            equipment: crate::profile::EMPTY_APPEARANCE,
            changes: Vec::new(),
            attributes,
            skills: Vec::new(),
        },
    });
}

fn queue_bow_list(arena: &mut Arena, player: PlayerId, target: u16) {
    queue_list(arena, player, bow_skill(), target);
}

fn queue_list(arena: &mut Arena, player: PlayerId, skill: SkillKey, target: u16) {
    queue_bow_area(
        arena,
        player,
        AreaOrder::Hits {
            skill: Some(skill),
            targets: vec![target],
        },
        Arming {
            shot: Err(NoAmmunition),
            held: None,
        },
    );
}

const AXE_BLOWS: [(u32, u32); 6] = [(67, 3), (6, 0), (4, 0), (67, 3), (4, 0), (4, 0)];

#[sqlx::test]
async fn monsters_in_a_list_use_the_axe_then_bare_hand(pool: PgPool) {
    let mut arena = monster_arena(2, 1).await;
    let mut hero = arena.hero("Alice", 1).await;
    let skill = prepare_wear_attacker(&mut arena, hero.player, SkillTarget::Listed { radius: 4 });
    equip_brittle_axe(&mut arena, &pool, hero.player).await;
    let target = monster_indices(&arena, hero.player)[0];
    queue_area(&mut arena, hero.player, skill.clone(), false);
    arena.sim.turn(Duration::from_millis(10));

    arena.sim.dice.script(AXE_BLOWS);
    queue_bow_area(
        &mut arena,
        hero.player,
        AreaOrder::Hits {
            skill: Some(skill),
            targets: vec![target, target],
        },
        Arming::bare(),
    );
    arena.sim.turn(Duration::from_millis(20));

    let [high, low] = target.to_be_bytes();
    let mut cursor = 0;
    hero.expects_after(&mut cursor, &[0xc1, 8, 0xd7, high, low, 0, 3, 0])
        .await;
    hero.expects_after(&mut cursor, &[0xc1, 8, 0xd7, high, low, 0, 2, 0])
        .await;
}

#[sqlx::test]
async fn monsters_only_uses_the_axe_then_bare_hand(pool: PgPool) {
    let mut arena = monster_arena(2, 2).await;
    let mut hero = arena.hero("Alice", 1).await;
    let skill = prepare_wear_attacker(&mut arena, hero.player, SkillTarget::Around { radius: 4 });
    equip_brittle_axe(&mut arena, &pool, hero.player).await;
    let targets = monster_indices(&arena, hero.player);
    assert_eq!(targets.len(), 2);

    arena.sim.dice.script(AXE_BLOWS);
    queue_area(&mut arena, hero.player, skill, false);
    arena.sim.turn(Duration::from_millis(10));

    assert_monster_damage(&mut hero, targets[0], 3).await;
    assert_monster_damage(&mut hero, targets[1], 2).await;
}

#[sqlx::test]
async fn monsters_in_a_loose_release_see_the_bow_break_between_blows(pool: PgPool) {
    let mut arena = monster_arena(14, 2).await;
    let (mut hero, inventory) = bow_user(&mut arena, &pool, 1, SkillTarget::Around { radius: 4 }).await;
    let targets = monster_indices(&arena, hero.player);
    assert_eq!(targets.len(), 2);
    queue_bow_release(&mut arena, hero.player, &inventory);

    // F19 and F40: the bow at 1/20 rolls 17. Broken, it rolls 16 from the next fixed face.
    arena
        .sim
        .dice
        .script([(180, 3), (12, 0), (14, 0), (180, 3), (12, 0), (13, 1)]);
    arena.sim.turn(Duration::from_millis(20));

    assert_monster_damage(&mut hero, targets[0], 3).await;
    assert_monster_damage(&mut hero, targets[1], 2).await;
}

async fn monster_arena(defense: u32, count: u16) -> Arena {
    let mut arena = Arena::new().await;
    let cell = Cell { x: AT.x + 1, y: AT.y };
    let mut kind = crate::test_monsters::bull_fighter();
    kind.defense = defense;
    let spawn = Spawn {
        id: None,
        monster: "bull_fighter".into(),
        map: MapNumber(0),
        start: cell,
        end: cell,
        distance: 0,
        facing: SpawnFacing::from(0),
        count: NonZeroU16::new(count).unwrap(),
        life: None,
        respawn: None,
    };
    let sim = &mut arena.sim;
    assert_eq!(
        sim.world
            .set_monsters(&[kind], &[spawn], &mut sim.dice, crate::test_monsters::monster_limits()),
        Ok(Vec::new())
    );
    sim.world.set_monster_rules(super::super::strikes::rules());
    arena
}

fn monster_indices(arena: &Arena, player: PlayerId) -> Vec<u16> {
    let mut targets: Vec<_> = arena
        .sim
        .world
        .monster_sightings(player)
        .iter()
        .map(|seen| seen.index)
        .collect();
    targets.sort_unstable();
    targets
}

fn bow_skill() -> SkillKey {
    SkillKey(BOW_SKILL.into())
}

fn bow_skill_rules(arena: &mut Arena, target: SkillTarget) -> (Arc<SkillCatalog>, SkillBook) {
    let kinds = [
        (bow_skill(), 24, target),
        (
            SkillKey("ice_arrow".into()),
            51,
            SkillTarget::EnemyThenListed { radius: 4 },
        ),
        (SkillKey("unlisted_bow_skill".into()), 52, SkillTarget::Enemy),
    ];
    let mut skills = SkillCatalog::default();
    for (key, number, target) in &kinds {
        skills
            .insert(SkillKind {
                key: key.clone(),
                client: ClientSkill { number: *number },
                classes: vec![game::items::ClassRequirement {
                    key: ClassKey("fairy_elf".into()),
                    promoted: false,
                }],
                requires: Default::default(),
                mana: 0,
                ag: 0,
                range: 6,
                target: *target,
                action: SkillAction::Damage(SkillDamage::Bow {
                    percent: 100,
                    element: None,
                }),
            })
            .unwrap();
    }
    let skills = Arc::new(skills);
    let mut rules = super::super::summons::rules();
    rules.skills = Arc::clone(&skills);
    rules.area_skills = AreaLimits {
        window: Duration::from_secs(8),
        lists_per_cast: 5,
        targets_per_list: 5,
    };
    arena.sim.attacks.rules = Some(rules);
    let mut book = SkillBook::new(20, kinds.iter().map(|(key, _, _)| key.clone()).collect());
    for (key, _, _) in kinds {
        assert!(book.learn(&key, 0).is_some());
    }
    (skills, book)
}

async fn bow_user(arena: &mut Arena, pool: &PgPool, durability: u16, target: SkillTarget) -> (Hero, SharedInventory) {
    bow_user_at_index(arena, pool, durability, target, 1).await
}

async fn bow_user_at_index(
    arena: &mut Arena,
    pool: &PgPool,
    durability: u16,
    target: SkillTarget,
    index: u16,
) -> (Hero, SharedInventory) {
    let character = stored_elf(pool).await;
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let generation = content::load_for_world(&folder, "repack-1.02i", None, None)
        .unwrap()
        .generation;
    let class = generation
        .classes
        .iter()
        .find(|entry| entry.key.0 == "fairy_elf")
        .unwrap()
        .class_combat()
        .unwrap();
    let mut stored = bow_in_hand(&character);
    stored.items[0].durability = durability;
    stored.items[0].options.clear();
    stored.items.push(StoredItem {
        id: ItemId::from_u128(2),
        slot: ItemSlot::Equipment(0),
        definition: "arrow".into(),
        level: 2,
        durability: 1,
        options: Vec::new(),
    });
    let state = CharacterInventory::load(bow_catalog(generation.items()), stored).unwrap();
    let attributes = state.combat_attributes(&class, &character).unwrap();
    let (skills, book) = bow_skill_rules(arena, target);
    let hero = arena
        .join_with_index(
            PlayerCombat::entering(attributes, 80.0, 30.0)
                .of_class("fairy_elf")
                .with_skills(book, skills),
            index,
        )
        .await;
    let mut wear = generation.wear.clone().unwrap();
    wear.wear.bow_limit = 0;
    let inventory = SharedInventory {
        character: character.id,
        state: Arc::new(Mutex::new(state)),
        trade: Arc::default(),
        class: Arc::new(class),
        takes_command: false,
        rules: Some(Arc::new(wear)),
        economy: Arc::default(),
        live: Arc::new(LiveCharacter::new(&character, Vec::new())),
    };
    arena.sim.track_gear(
        hero.player,
        GearTracking {
            inventory: inventory.clone(),
            character: Arc::new(character),
        },
    );
    (hero, inventory)
}

fn bow_catalog(definitions: &game::items::ItemCatalog) -> Arc<game::items::ItemCatalog> {
    let mut catalog = game::items::ItemCatalog::new(definitions.durability_rules().clone());
    catalog.insert(definitions.get("short_bow").unwrap().clone()).unwrap();
    // This fixture admits the +2 projectile that the shipped catalog does not stock.
    let mut arrow = definitions.get("arrow").unwrap().clone();
    arrow.max_level = 2;
    arrow.durability = 20;
    catalog.insert(arrow).unwrap();
    Arc::new(catalog)
}

fn queue_bow_release(arena: &mut Arena, player: PlayerId, inventory: &SharedInventory) {
    queue_paid_window(arena, player, inventory, 10, None);
}

fn queue_paid_window(arena: &mut Arena, player: PlayerId, inventory: &SharedInventory, now: u64, target: Option<u16>) {
    queue_paid_cast(
        arena,
        player,
        inventory,
        now,
        target.map(|target| (SkillKey("ice_arrow".into()), target)),
    );
}

fn queue_paid_cast(
    arena: &mut Arena,
    player: PlayerId,
    inventory: &SharedInventory,
    now: u64,
    cast: Option<(SkillKey, u16)>,
) {
    let (held, mut admitted) = oneshot::channel();
    let remaining = inventory.state.lock().unwrap().slots[&0].instance.durability - 1;
    let arming = Arming {
        shot: Ok(Some(Shot { slot: 0, remaining })),
        held: Some(held),
    };
    let announced = cast.is_none();
    if let Some((skill, target)) = cast {
        send_targeted(arena, player, skill, target, arming);
    } else {
        queue_bow_area(
            arena,
            player,
            AreaOrder::Announce {
                skill: Some(bow_skill()),
                cell: AT,
                heading: 0,
            },
            arming,
        );
    }
    arena.sim.turn(Duration::from_millis(now));
    assert_eq!(admitted.try_recv(), Ok(()));
    let projectile = {
        let state = inventory.state.lock().unwrap();
        PaidProjectile {
            weapon: state.slots[&1].id,
            grade: state.slots[&0].instance.level,
        }
    };
    let emptied = spend_fixture_arrow(arena, player, inventory, remaining);
    arena.sim.handle(ToWorld::Loose(LooseRequest {
        player,
        player_index: 1,
        emptied,
        projectile,
        announced,
    }));
}

fn spend_fixture_arrow(
    arena: &Arena,
    player: PlayerId,
    inventory: &SharedInventory,
    remaining: u8,
) -> Option<EquipmentChange> {
    if remaining == 0 {
        inventory
            .state
            .lock()
            .unwrap()
            .slots
            .remove(&0)
            .expect("last arrow spent");
        let attributes = arena.sim.gear_attributes(player).unwrap();
        Some(EquipmentChange {
            equipment: crate::profile::EMPTY_APPEARANCE,
            changes: Vec::new(),
            attributes,
            skills: Vec::new(),
        })
    } else {
        inventory
            .state
            .lock()
            .unwrap()
            .slots
            .get_mut(&0)
            .unwrap()
            .instance
            .durability = remaining;
        None
    }
}

fn send_targeted(arena: &mut Arena, player: PlayerId, skill: SkillKey, target: u16, arming: Arming) {
    arena.sim.handle(ToWorld::ArmedCast {
        request: CastRequest {
            player,
            player_index: 1,
            skill: Some(skill),
            target,
            received: std::time::Instant::now(),
        },
        arming,
    });
}

fn queue_bow_area(arena: &mut Arena, player: PlayerId, order: AreaOrder, arming: Arming) {
    arena.sim.handle(ToWorld::Area(AreaRequest {
        player,
        player_index: 1,
        order,
        arming,
        received: std::time::Instant::now(),
    }));
}

async fn assert_monster_damage(hero: &mut Hero, target: u16, damage: u16) {
    let [target_high, target_low] = target.to_be_bytes();
    let [damage_high, damage_low] = damage.to_be_bytes();
    hero.expects(&[0xc1, 8, 0xd7, target_high, target_low, damage_high, damage_low, 0])
        .await;
}

async fn held_shot_at_foreign_summon(pool: &PgPool) -> (Arena, Hero, SharedInventory, Hero, u16) {
    let (mut arena, owner, summoner) = super::super::summons::summoner_with_defense(6).await;
    let combat = arena
        .sim
        .clients
        .get_mut(&owner)
        .and_then(|client| client.combat.as_mut())
        .unwrap();
    let mut attributes = *combat.attributes();
    attributes.level = 6;
    let _ = combat.refit(attributes).unwrap();
    arena.sim.world.set_versus_rules(Some(game::VersusRules {
        minimum_level: NonZeroU16::new(6).unwrap(),
        automatic_area_targets: game::AutomaticAreaTargets::MonstersOnly,
    }));
    let (hero, inventory) = bow_user_at_index(&mut arena, pool, 10, SkillTarget::Listed { radius: 4 }, 2).await;
    assert!(arena.sim.world.set_progress(
        hero.player,
        game::Progress {
            level: 6,
            experience: 0,
            unspent_stat_points: 0,
        }
    ));
    let target = arena.sim.world.monster_sightings(owner)[0].index;
    assert!(matches!(
        arena.sim.world.target_at(hero.player, target),
        Some(game::Target::Summon(_))
    ));
    assert_eq!(
        arena.sim.combat_of(hero.player).unwrap().attributes().reach,
        WeaponReach::Bow
    );
    let (hold, mut admitted) = oneshot::channel();
    let attack = AttackRequest {
        player: hero.player,
        player_index: 2,
        target,
        action: 0x78,
        facing: game::Direction::West,
        received: std::time::Instant::now(),
        aimed: None,
        weapon: WeaponReach::Bow,
        projectile: None,
        hold: Some(hold),
        emptied: None,
    };
    arena.sim.handle(ToWorld::Attack(attack));
    arena.sim.turn(Duration::from_millis(1020));
    assert_eq!(admitted.try_recv(), Ok(()));
    (arena, hero, inventory, summoner, target)
}

fn release_foreign_summon_shot(arena: &mut Arena, player: PlayerId, inventory: &SharedInventory) {
    let emptied = spend_fixture_arrow(arena, player, inventory, 0);
    arena.sim.handle(ToWorld::Loose(LooseRequest {
        player,
        player_index: 2,
        emptied,
        projectile: PaidProjectile {
            weapon: ItemId::from_u128(1),
            grade: 2,
        },
        announced: false,
    }));
}

#[sqlx::test]
async fn a_paid_foreign_summon_shot_does_not_switch_to_another_short_bow(pool: PgPool) {
    let (mut arena, hero, inventory, owner, _) = held_shot_at_foreign_summon(&pool).await;
    release_foreign_summon_shot(&mut arena, hero.player, &inventory);
    replace_bow(&mut arena, hero.player, &inventory);

    arena.sim.dice.script([]);
    arena.sim.turn(Duration::from_millis(1040));

    assert!(arena.sim.world.summon_of(owner.player).is_some());
    let state = inventory.state.lock().unwrap();
    assert!(!state.slots.contains_key(&0), "the paid arrow stays spent");
    assert_eq!(state.slots[&1].instance.durability, 10);
}

#[sqlx::test]
async fn a_paid_foreign_summon_shot_wears_the_bow_that_paid_for_it(pool: PgPool) {
    let (mut arena, mut hero, inventory, owner, target) = held_shot_at_foreign_summon(&pool).await;
    release_foreign_summon_shot(&mut arena, hero.player, &inventory);

    arena.sim.dice.script([(180, 3), (12, 0), (15, 14), (26, 1)]);
    arena.sim.turn(Duration::from_millis(1040));

    let [high, low] = target.to_be_bytes();
    hero.expects(&[0xc1, 5, 0x17, high, low]).await;
    assert!(arena.sim.world.summon_of(owner.player).is_none());
    let state = inventory.state.lock().unwrap();
    assert!(!state.slots.contains_key(&0), "the paid arrow stays spent");
    assert_eq!(state.slots[&1].instance.durability, 9);
}
