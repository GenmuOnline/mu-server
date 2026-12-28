use crate::world_thread::{AreaOrder, AreaRequest, Arming, LooseRequest, ToWorld};
use game::ammunition::{NoAmmunition, Shot};
use game::skills::{AreaLimits, ClientSkill, SkillAction, SkillCatalog, SkillDamage, SkillKey, SkillKind, SkillTarget};
use game::{Cell, Spawn, SpawnFacing};

use super::*;

const BOW_SKILL: &str = "fixture_bow_skill";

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
async fn a_new_announcement_replaces_the_paid_arrow_with_the_current_projectile(pool: PgPool) {
    let mut arena = monster_arena(6, 1).await;
    let (mut hero, inventory) = bow_user(&mut arena, &pool, 10, SkillTarget::Listed { radius: 4 }).await;
    queue_bow_release(&mut arena, hero.player, &inventory);
    arena.sim.turn(Duration::from_millis(20));

    inventory.state.lock().unwrap().slots.insert(
        0,
        crate::character_inventory::CharacterItem {
            id: ItemId::from_u128(3),
            instance: game::items::ItemInstance {
                definition: game::items::ItemKey("arrow".into()),
                level: 0,
                durability: 1,
                options: Default::default(),
            },
        },
    );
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
    queue_bow_area(
        &mut arena,
        hero.player,
        AreaOrder::Announce {
            skill: Some(bow_skill()),
            cell: AT,
            heading: 0,
        },
        Arming {
            shot: Ok(Some(Shot { slot: 0, remaining: 1 })),
            held: None,
        },
    );
    arena.sim.turn(Duration::from_millis(30));

    // The ordinary arrow adds no damage to the bow's maximum of 30.
    let target = monster_indices(&arena, hero.player)[0];
    arena.sim.dice.script([(180, 3), (12, 0), (14, 13), (26, 1)]);
    queue_bow_list(&mut arena, hero.player, target);
    arena.sim.turn(Duration::from_millis(40));
    assert_monster_damage(&mut hero, target, 24).await;
}

fn queue_bow_list(arena: &mut Arena, player: PlayerId, target: u16) {
    queue_bow_area(
        arena,
        player,
        AreaOrder::Hits {
            skill: Some(bow_skill()),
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
    let key = bow_skill();
    let mut skills = SkillCatalog::default();
    skills
        .insert(SkillKind {
            key: key.clone(),
            client: ClientSkill { number: 24 },
            classes: vec![game::items::ClassRequirement {
                key: ClassKey("fairy_elf".into()),
                promoted: false,
            }],
            requires: Default::default(),
            mana: 0,
            ag: 0,
            range: 6,
            target,
            action: SkillAction::Damage(SkillDamage::Bow {
                percent: 100,
                element: None,
            }),
        })
        .unwrap();
    let skills = Arc::new(skills);
    let mut rules = super::super::summons::rules();
    rules.skills = Arc::clone(&skills);
    rules.area_skills = AreaLimits {
        window: Duration::from_secs(8),
        lists_per_cast: 5,
        targets_per_list: 5,
    };
    arena.sim.attacks.rules = Some(rules);
    let mut book = SkillBook::new(20, [key.clone()].into());
    assert!(book.learn(&key, 0).is_some());
    (skills, book)
}

async fn bow_user(arena: &mut Arena, pool: &PgPool, durability: u16, target: SkillTarget) -> (Hero, SharedInventory) {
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
        .join_with(
            PlayerCombat::entering(attributes, 80.0, 30.0)
                .of_class("fairy_elf")
                .with_skills(book, skills),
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
    let (held, mut admitted) = oneshot::channel();
    queue_bow_area(
        arena,
        player,
        AreaOrder::Announce {
            skill: Some(bow_skill()),
            cell: AT,
            heading: 0,
        },
        Arming {
            shot: Ok(Some(Shot { slot: 0, remaining: 0 })),
            held: Some(held),
        },
    );
    arena.sim.turn(Duration::from_millis(10));
    assert_eq!(admitted.try_recv(), Ok(()));
    inventory
        .state
        .lock()
        .unwrap()
        .slots
        .remove(&0)
        .expect("last arrow spent");
    let emptied = EquipmentChange {
        equipment: crate::profile::EMPTY_APPEARANCE,
        changes: Vec::new(),
        attributes: arena.sim.gear_attributes(player).unwrap(),
        skills: Vec::new(),
    };
    arena.sim.handle(ToWorld::Loose(LooseRequest {
        player,
        player_index: 1,
        emptied: Some(emptied),
        announced: true,
    }));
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
