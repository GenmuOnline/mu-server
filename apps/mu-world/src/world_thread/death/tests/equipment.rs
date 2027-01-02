//! A change of gear that was calculated before a level and applied after it.

mod area_wear;

use std::num::{NonZeroU16, NonZeroU32, NonZeroUsize};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use game::skills::SkillBook;
use game::{Arrival, ClassKey, CombatAttributes, Dice, Direction, MapNumber, PlayerId, Progress, Stat};
use game::{ExperienceWaiting, ItemDrop, LevelPoints, PointTier, ProgressionRules, ShareMode, Strike};
use protocol::Packet;
use sqlx::PgPool;
use storage::{Creation, Database, ItemId, ItemSlot, NewAccount, NewCharacter, PoolLimits};
use storage::{StoredCharacter, StoredInventory, StoredItem, StoredItemOption};
use tokio::net::TcpStream;
use tokio::sync::oneshot;

use super::super::super::experience::kills_in;
use super::super::super::stats::{StatOutcome, StatRequest};
use super::super::super::wear::GearTracking;
use super::super::super::{EquipmentChange, Experience, JoiningOutput, PlayerCombat, VisibleIndex};
use super::aid::fortitude;
use super::strikes::with_bull_fighter;
use super::{AT, Arena, DamageOutcome, Hero};
use crate::character_inventory::{CharacterInventory, SharedInventory, granted_skills};
use crate::combat::{ag_word, resource_word};
use crate::config::MonsterExperienceLimits;
use crate::death::DeathHandle;
use crate::dice::SystemDice;
use crate::live_character::LiveCharacter;
use crate::monster_experience::tests::custom;
use crate::profile::items::appearance_equipment;

const TRIPLE_SHOT_ADDED: [u8; 8] = [0xc1, 8, 0xf3, 0x11, 0xfe, 0, 24, 0];
const TRIPLE_SHOT_REMOVED: [u8; 8] = [0xc1, 8, 0xf3, 0x11, 0xff, 0, 24, 0];
const TRIPLE_SHOT_LIST: [u8; 8] = [0xc1, 8, 0xf3, 0x11, 1, 0, 24, 0];
const LAST: [u8; 4] = [0xc1, 4, 0xfb, 0xfb];
// Nobody signs in here; the schema only asks for the shape of a hash.
const UNUSED_HASH: &str = "$argon2id$unused";

/// A level 1 elf row, which only the database can hand out.
async fn stored_elf(pool: &PgPool) -> StoredCharacter {
    let base = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let (server, _) = base.rsplit_once('/').expect("a database URL");
    let name = pool
        .connect_options()
        .get_database()
        .expect("a test database")
        .to_owned();
    let limits = PoolLimits {
        connections: 2,
        acquire: Duration::from_secs(30),
    };
    let database = Database::connect(&format!("{server}/{name}"), limits)
        .await
        .expect("connect");
    database.migrate().await.expect("migrate");
    let account = database
        .create_account("Player", UNUSED_HASH, UNUSED_HASH)
        .await
        .expect("account");
    let NewAccount::Created(account) = account else {
        panic!("a new account");
    };
    let character = NewCharacter {
        name: "Elf".to_owned(),
        class: "fairy_elf".to_owned(),
        strength: 100,
        agility: 100,
        vitality: 20,
        energy: 20,
        command: 0,
        current_health: 80.0,
        current_mana: 30.0,
        map_number: 0,
        position_x: AT.x,
        position_y: AT.y,
    };
    let created = database.create_character(account, &character, 5).await.expect("create");
    assert!(matches!(created, Creation::Created(_)), "{created:?}");
    let loaded = database.load_character(account, "Elf").await.expect("load");
    loaded.expect("the elf")
}

fn bow_in_hand(character: &StoredCharacter) -> StoredInventory {
    let skill = StoredItemOption {
        definition: "skill".to_owned(),
        rank: 1,
    };
    let bow = StoredItem {
        id: ItemId::from_u128(1),
        slot: ItemSlot::Equipment(1),
        definition: "short_bow".to_owned(),
        level: 0,
        durability: 20,
        options: vec![skill],
    };
    StoredInventory {
        character: character.id,
        zen: 0,
        has_items_locked: false,
        items: vec![bow],
    }
}

/// An elf whose bow is already in the inventory while the world has not heard of the change.
async fn elf_about_to_wear_a_bow(arena: &mut Arena, pool: &PgPool) -> (Hero, EquipmentChange, SharedInventory) {
    let character = stored_elf(pool).await;
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let generation = content::load_for_world(&folder, "repack-1.02i", None, None)
        .map(|server| server.generation)
        .expect("season 1");
    let elf = ClassKey("fairy_elf".into());
    let data = generation.classes.iter().find(|data| data.key == elf).expect("elves");
    let class = data.class_combat().expect("combat rules");
    let items = Arc::new(generation.items().clone());
    let state = CharacterInventory::load(items, bow_in_hand(&character)).expect("inventory");
    let bare = state.bare_attributes(&class, &character).expect("bare values");
    let equipped = state.equipment().expect("equipment");
    let change = EquipmentChange {
        equipment: appearance_equipment(&equipped).expect("appearance"),
        changes: Vec::new(),
        attributes: state.combat_attributes(&class, &character).expect("worn values"),
        skills: granted_skills(equipped),
    };
    let inventory = SharedInventory {
        character: character.id,
        state: Arc::new(Mutex::new(state)),
        trade: Arc::default(),
        class: Arc::new(class),
        takes_command: false,
        rules: None,
        economy: Arc::default(),
        live: Arc::new(LiveCharacter::new(&character, Vec::new())),
    };
    let skills = generation.skills();
    let book = SkillBook::new(generation.skill_places(), skills.usable_by(&elf));
    let combat = PlayerCombat::entering(bare, 80.0, 30.0)
        .with_experience(0)
        .with_skills(book, Arc::new(skills.clone()));
    let hero = arena.join_with(combat).await;
    let gear = GearTracking {
        inventory: inventory.clone(),
        character: Arc::new(character),
    };
    arena.sim.track_gear(hero.player, gear);
    (hero, change, inventory)
}

impl Arena {
    fn enable_death_item_loss(&mut self, hero: &mut Hero) {
        let drop = ItemDrop {
            one_in: NonZeroU32::new(32).unwrap(),
            equipment_attempts: 1,
            backpack_attempts: 1,
        };
        for rank in &mut Arc::make_mut(&mut hero.handle.rules).ranks {
            rank.item_drop = Some(drop);
        }
        self.sim.clients.get_mut(&hero.player).unwrap().death = Some(hero.handle.clone());
    }

    async fn join_with(&mut self, combat: PlayerCombat) -> Hero {
        self.join_with_index(combat, 1).await
    }

    async fn join_with_index(&mut self, combat: PlayerCombat, index: u16) -> Hero {
        let socket = TcpStream::connect(self.address).await.expect("connect");
        let outbox = self.outboxes.recv().await.expect("outbox");
        let handle = DeathHandle::new(super::rules(), Arc::new(|| Some(0)), 1);
        let mut output = JoiningOutput::new(VisibleIndex::Unmanaged(index), outbox, [0xff; 17]);
        output.combat = Some(combat);
        let arrival = Arrival {
            name: "Elf".to_owned(),
            class: ClassKey("fairy_elf".into()),
            map: MapNumber(0),
            cell: AT,
            facing: Direction::NorthEast,
        };
        let (entered, mut player) = oneshot::channel();
        self.sim.enter(arrival, output, entered, |_, _| true);
        let player = player.try_recv().expect("reply").expect("entered");
        Hero {
            player,
            socket,
            handle,
            busy: Arc::default(),
            seen: Vec::new(),
        }
    }
}

#[sqlx::test]
async fn a_lethal_hit_captures_the_item_held_before_the_slot_changes(pool: PgPool) {
    let mut arena = Arena::new().await;
    let (mut hero, _, inventory) = elf_about_to_wear_a_bow(&mut arena, &pool).await;
    arena.enable_death_item_loss(&mut hero);
    arena.sim.dice.script([(32, 0), (12, 1)]);

    assert_eq!(arena.hit(hero.player, 500), DamageOutcome::Killed);
    inventory.state.lock().unwrap().slots.get_mut(&1).unwrap().id = ItemId::from_u128(2);

    assert_eq!(hero.handle.inbox.pop().unwrap().item, Some(ItemId::from_u128(1)));
}

#[sqlx::test]
async fn a_death_waits_to_choose_while_a_trade_still_holds_the_inventory(pool: PgPool) {
    let mut arena = Arena::new().await;
    let (mut hero, _, inventory) = elf_about_to_wear_a_bow(&mut arena, &pool).await;
    arena.enable_death_item_loss(&mut hero);
    let buyer = PlayerId::default();
    arena.sim.trades.invite(hero.player, buyer, 100).unwrap();
    let trade = arena.sim.trades.trade_id(hero.player).unwrap();
    assert!(inventory.trade.reserve(trade));
    arena.sim.dice.script([(32, 0), (12, 1)]);

    assert_eq!(arena.hit(hero.player, 500), DamageOutcome::Killed);

    let death = hero.handle.inbox.pop().unwrap();
    assert_eq!(death.item, None, "the committing trade still owns the held item");
    assert!(hero.handle.inbox.item_choice_is_pending(death.serial));

    let remaining = ItemId::from_u128(2);
    inventory.state.lock().unwrap().slots.get_mut(&1).unwrap().id = remaining;
    assert!(inventory.trade.release(trade));
    let (reply, mut choice) = oneshot::channel();
    arena
        .sim
        .handle_death_message(crate::world_thread::ToWorld::ChooseDeathItem {
            player: hero.player,
            serial: death.serial,
            reply,
        });
    assert_eq!(choice.try_recv().unwrap(), Some(Some(remaining)));
}

#[sqlx::test]
async fn capturing_the_item_reserves_its_id_before_enqueuing_the_death(pool: PgPool) {
    let mut arena = Arena::new().await;
    let (mut hero, _, _) = elf_about_to_wear_a_bow(&mut arena, &pool).await;
    arena.enable_death_item_loss(&mut hero);
    arena.sim.dice.script([(32, 0), (12, 1)]);
    assert_eq!(arena.hit(hero.player, 500), DamageOutcome::Killed);
    let mut facts = hero.handle.inbox.pop().unwrap();
    hero.handle.inbox.item_settled(facts.serial);
    arena.sim.dice.script([(32, 0), (12, 1)]);

    arena
        .sim
        .capture_death_item(hero.player, &mut facts, &hero.handle.inbox);

    let captured = facts.item.expect("the held bow");
    assert!(hero.handle.inbox.owes_item(captured));
    assert!(hero.handle.inbox.pop().is_none());
}

#[sqlx::test]
async fn deferred_selection_rechecks_a_manual_drop_and_reserves_before_replying(pool: PgPool) {
    let mut arena = Arena::new().await;
    let (mut hero, _, inventory) = elf_about_to_wear_a_bow(&mut arena, &pool).await;
    arena.enable_death_item_loss(&mut hero);
    inventory.state.lock().unwrap().ground_pending = Some(crate::character_inventory::GroundRequestKind::Drop);
    arena.sim.dice.script([(32, 0), (12, 1)]);
    assert_eq!(arena.hit(hero.player, 500), DamageOutcome::Killed);
    let death = hero.handle.inbox.pop().unwrap();

    let choose = |arena: &mut Arena| {
        let (reply, mut result) = oneshot::channel();
        arena
            .sim
            .handle_death_message(crate::world_thread::ToWorld::ChooseDeathItem {
                player: hero.player,
                serial: death.serial,
                reply,
            });
        result.try_recv().unwrap()
    };
    assert_eq!(choose(&mut arena), None);
    assert!(hero.handle.inbox.item_choice_is_pending(death.serial));

    inventory.state.lock().unwrap().ground_pending = None;
    let selected = choose(&mut arena)
        .flatten()
        .expect("the bow chosen once the transfer is safe");
    assert!(hero.handle.inbox.owes_item(selected));
}

#[sqlx::test]
async fn a_death_waits_to_choose_while_a_manual_drop_is_pending(pool: PgPool) {
    let mut arena = Arena::new().await;
    let (mut hero, _, inventory) = elf_about_to_wear_a_bow(&mut arena, &pool).await;
    arena.enable_death_item_loss(&mut hero);
    inventory.state.lock().unwrap().ground_pending = Some(crate::character_inventory::GroundRequestKind::Drop);
    arena.sim.dice.script([(32, 0), (12, 1)]);

    assert_eq!(arena.hit(hero.player, 500), DamageOutcome::Killed);

    let death = hero.handle.inbox.pop().unwrap();
    assert_eq!(death.item, None);
    assert!(hero.handle.inbox.item_choice_is_pending(death.serial));
}

#[sqlx::test]
async fn an_item_acquired_after_the_second_death_stays_in_the_backpack(pool: PgPool) {
    let mut arena = Arena::new().await;
    let (mut hero, _, inventory) = elf_about_to_wear_a_bow(&mut arena, &pool).await;
    arena.enable_death_item_loss(&mut hero);
    arena.sim.dice.script([(32, 0), (12, 1)]);
    assert_eq!(arena.hit(hero.player, 500), DamageOutcome::Killed);
    arena.sim.dice = SystemDice::from_system().unwrap();
    arena.sim.stand_up(hero.player, None);

    let held_at_second_death = ItemId::from_u128(2);
    {
        let mut state = inventory.state.lock().unwrap();
        let mut bow = state.slots.remove(&1).unwrap();
        bow.id = held_at_second_death;
        let size = state.catalog.validate_instance(&bow.instance).unwrap().size;
        state
            .backpack
            .place(
                bow.id,
                game::inventory::Grid::backpack().position(0).unwrap(),
                game::Size {
                    width: size[0],
                    height: size[1],
                },
            )
            .unwrap();
        state.slots.insert(12, bow);
    }
    arena.sim.dice.script([(32, 0), (64, 0)]);
    assert_eq!(arena.hit(hero.player, 500), DamageOutcome::Killed);
    arena.sim.dice = SystemDice::from_system().unwrap();
    arena.sim.stand_up(hero.player, None);

    let acquired_after_death = ItemId::from_u128(3);
    let mut state = inventory.state.lock().unwrap();
    let (position, size) = state.backpack.remove(held_at_second_death).unwrap();
    state.backpack.place(acquired_after_death, position, size).unwrap();
    state.slots.get_mut(&12).unwrap().id = acquired_after_death;
    let first = hero.handle.inbox.pop().unwrap();
    let second = hero.handle.inbox.pop().unwrap();
    assert_eq!(
        (first.item, second.item),
        (Some(ItemId::from_u128(1)), Some(held_at_second_death))
    );
    assert_eq!(state.slots[&12].id, acquired_after_death);
}

fn times(seen: &[u8], packet: &[u8]) -> usize {
    seen.windows(packet.len()).filter(|window| *window == packet).count()
}

#[sqlx::test]
async fn a_bow_prepared_before_a_level_keeps_the_level_and_gives_its_skill_once(pool: PgPool) {
    let mut arena = Arena::new().await;
    let (mut hero, change, inventory) = elf_about_to_wear_a_bow(&mut arena, &pool).await;
    let player = hero.player;
    let reached = Progress {
        level: 2,
        experience: 100,
        unspent_stat_points: 5,
    };
    assert!(arena.sim.world.set_progress(player, reached));
    arena.sim.reach_level(player, 2, 5);
    let risen = arena.sim.gear_attributes(player).expect("gear values");
    assert_eq!((change.attributes.level, risen.level), (1, 2));
    assert_ne!(change.attributes, risen);

    arena.sim.change_equipment(player, change);

    let client = &arena.sim.clients[&player];
    let combat = client.combat.as_ref().expect("combat");
    assert_eq!(arena.sim.world.progress(player), Some(reached));
    assert_eq!(combat.attributes(), &risen);
    assert_eq!(combat.skill_list().expect("list").as_bytes(), TRIPLE_SHOT_LIST);
    assert_eq!(inventory.state.lock().unwrap().slots.len(), 1);
    // A marker behind everything queued, so that nothing later can be missed.
    let marker = Packet::short(0xfb, &LAST[3..]).expect("marker");
    let connection = client.connection().expect("online");
    assert!(connection.outbox.push_all(vec![marker]).is_ok());
    hero.expects(&LAST).await;
    assert_eq!(times(&hero.seen, &TRIPLE_SHOT_ADDED), 1, "{:x?}", hero.seen);
    assert_eq!(times(&hero.seen, &TRIPLE_SHOT_REMOVED), 0, "{:x?}", hero.seen);
}

/// The `F3 05`, `26` and `27` packets sent from the level on, in the order of the wire.
async fn told_from_the_level(hero: &mut Hero, arena: &Arena) -> Vec<Vec<u8>> {
    let connection = arena.sim.clients[&hero.player].connection().expect("online");
    let marker = Packet::short(0xfb, &LAST[3..]).expect("marker");
    assert!(connection.outbox.push_all(vec![marker]).is_ok());
    hero.expects(&LAST).await;
    let mut rest = hero.seen.as_slice();
    let mut packets = Vec::new();
    while let [header, length, ..] = *rest {
        let length = match header {
            0xc1 | 0xc3 => usize::from(length),
            _ => usize::from(u16::from_be_bytes([rest[1], rest[2]])),
        };
        let (packet, left) = rest.split_at(length);
        packets.push(packet.to_vec());
        rest = left;
    }
    let level = |packet: &Vec<u8>| packet[2..4] == [0xf3, 0x05];
    let from = packets.iter().position(level).expect("the level");
    let resources = |packet: &Vec<u8>| level(packet) || matches!(packet[2], 0x26 | 0x27);
    packets.split_off(from).into_iter().filter(resources).collect()
}

fn current_resources(arena: &Arena, player: PlayerId) -> [Vec<u8>; 2] {
    let combat = arena.sim.clients[&player].combat.as_ref().expect("combat");
    let [life_high, life_low] = resource_word(combat.life()).to_be_bytes();
    let [mana_high, mana_low] = resource_word(combat.mana()).to_be_bytes();
    let [ag_high, ag_low] = ag_word(combat.ag()).to_be_bytes();
    [
        vec![0xc1, 7, 0x26, 0xff, life_high, life_low, 0],
        vec![0xc1, 8, 0x27, 0xff, mana_high, mana_low, ag_high, ag_low],
    ]
}

/// What follows the level that tells current values, which the client would otherwise take as full.
fn current_values(told: &[Vec<u8>]) -> Vec<Vec<u8>> {
    told.iter().filter(|packet| packet[3] == 0xff).cloned().collect()
}

#[sqlx::test]
async fn a_level_reached_while_fallen_is_followed_by_the_empty_life(pool: PgPool) {
    let mut arena = Arena::new().await;
    let (mut hero, ..) = elf_about_to_wear_a_bow(&mut arena, &pool).await;
    let fallen = arena
        .sim
        .clients
        .get_mut(&hero.player)
        .and_then(|client| client.combat.as_mut());
    assert!(fallen.expect("combat").damage(500));

    arena.sim.reach_level(hero.player, 2, 5);

    let told = told_from_the_level(&mut hero, &arena).await;
    let [life, mana] = current_resources(&arena, hero.player);
    assert_eq!(life[4..6], [0, 0]);
    assert_eq!(current_values(&told), [life, mana], "{told:x?}");
}

#[sqlx::test]
async fn a_level_reached_alive_tells_each_current_value_once(pool: PgPool) {
    let mut arena = Arena::new().await;
    let (mut hero, ..) = elf_about_to_wear_a_bow(&mut arena, &pool).await;

    arena.sim.reach_level(hero.player, 2, 5);

    let told = told_from_the_level(&mut hero, &arena).await;
    assert_eq!(
        current_values(&told),
        current_resources(&arena, hero.player),
        "{told:x?}"
    );
}

fn combat_values(arena: &Arena, player: PlayerId) -> CombatAttributes {
    let combat = arena.sim.clients[&player].combat.as_ref().expect("combat");
    *combat.attributes()
}

fn maximum_life(maximum: f32) -> Vec<u8> {
    let [high, low] = resource_word(maximum).to_be_bytes();
    vec![0xc1, 7, 0x26, 0xfe, high, low, 0]
}

#[sqlx::test]
async fn a_level_reached_under_fortitude_tells_the_raised_maximum(pool: PgPool) {
    let mut arena = Arena::new().await;
    let (mut hero, ..) = elf_about_to_wear_a_bow(&mut arena, &pool).await;
    let player = hero.player;
    arena.buff(player, &fortitude());

    arena.sim.reach_level(player, 2, 5);

    let told = told_from_the_level(&mut hero, &arena).await;
    let raised = combat_values(&arena, player).max_health;
    assert!(raised > arena.sim.gear_attributes(player).expect("gear values").max_health);
    let level = told.first().expect("the level");
    assert_eq!(level[8..10], resource_word(raised).to_le_bytes(), "{told:x?}");
    assert!(told.contains(&maximum_life(raised)), "{told:x?}");
}

#[sqlx::test]
async fn a_vitality_point_under_fortitude_tells_the_raised_maximum(pool: PgPool) {
    let mut arena = Arena::new().await;
    let (mut hero, ..) = elf_about_to_wear_a_bow(&mut arena, &pool).await;
    let player = hero.player;
    arena.sim.world.set_maximum_stat_value(u16::MAX);
    let unspent = Progress {
        level: 1,
        experience: 0,
        unspent_stat_points: 5,
    };
    assert!(arena.sim.world.set_progress(player, unspent));
    arena.buff(player, &fortitude());
    let before = combat_values(&arena, player).max_health;
    let (reply, mut outcome) = oneshot::channel();

    arena.sim.handle_stat_point(StatRequest {
        player,
        player_index: 1,
        stat: Stat::Vitality,
        reply,
    });

    assert!(matches!(outcome.try_recv(), Ok(StatOutcome::Spent(_))));
    let raised = combat_values(&arena, player).max_health;
    assert!(raised > before);
    hero.expects(&maximum_life(raised)).await;
}

/// Has `player` kill the monster beside them and leaves its proposal for the next turn to apply.
fn propose_a_level(arena: &mut Arena, player: PlayerId) {
    let budget = MonsterExperienceLimits::default();
    let body = "local member = kill.contributions[1]
         return { shares = { { recipient = member.recipient, base_experience = 100000 } } }";
    let rule = custom("level-as-fortitude-ends", body, &budget).expect("a valid rule");
    let (experience, mut jobs, replies) = Experience::new(Arc::new(rule), &budget);
    arena.sim.experience = Some(experience);
    let points = LevelPoints::new(vec![PointTier {
        from_level: 2,
        points: 5,
    }]);
    let rules = ProgressionRules {
        maximum_level: 400,
        maximum_stat_value: 64_000,
        stat_points: [(ClassKey("fairy_elf".into()), points.expect("covers level two"))].into(),
    };
    // Long enough for the proposal to be in time when the support ends.
    let waiting = ExperienceWaiting {
        capacity: NonZeroUsize::MIN,
        wait: Duration::from_secs(120),
    };
    arena.sim.world.set_progression_rules(rules, waiting);
    let aim = arena.sim.world.monster_at(player, 1).expect("the monster");
    let strike = Strike {
        attacker: player,
        level: 1,
        mode: ShareMode::Individual,
        damage: 10_000,
    };
    let mut facts = Vec::new();
    let struck = arena.sim.world.strike_monster(aim, strike, arena.sim.now, &mut facts);
    struck.expect("an applied blow");
    arena.sim.request_experience(kills_in(&facts).collect());
    let mut dice = SystemDice::from_system().expect("dice");
    let reply = jobs.try_recv().expect("a queued kill").evaluate(&mut dice);
    assert!(replies.send(reply).is_ok(), "the world reads replies");
}

#[sqlx::test]
async fn a_level_in_the_turn_fortitude_ends_is_told_without_it(pool: PgPool) {
    let mut arena = with_bull_fighter().await;
    let (mut hero, ..) = elf_about_to_wear_a_bow(&mut arena, &pool).await;
    let player = hero.player;
    let unraised = combat_values(&arena, player).max_health;
    arena.buff(player, &fortitude());
    propose_a_level(&mut arena, player);

    arena.sim.turn(Duration::from_secs(60));

    let told = told_from_the_level(&mut hero, &arena).await;
    let bare = arena.sim.gear_attributes(player).expect("gear values");
    assert_eq!(bare.level, 2);
    assert_eq!(combat_values(&arena, player).max_health, bare.max_health);
    let level = told.first().expect("the level");
    assert_eq!(level[8..10], resource_word(bare.max_health).to_le_bytes(), "{told:x?}");
    let at = |bytes: &[u8]| hero.seen.windows(bytes.len()).position(|window| window == bytes);
    let ended = at(&maximum_life(unraised)).expect("the end of fortitude");
    assert!(Some(ended) < at(level), "{:x?}", hero.seen);
}

#[sqlx::test]
async fn an_area_list_settles_armor_and_death_before_rolling_its_next_entry(pool: PgPool) {
    let mut arena = Arena::new().await;
    let attacker = arena.hero("Alice", 1).await;
    let victim = arena.hero("Bobby", 2).await;
    equip_brittle_shield(&mut arena, &pool, victim.player).await;
    let skill = prepare_wear_attacker(
        &mut arena,
        attacker.player,
        game::skills::SkillTarget::Listed { radius: 8 },
    );
    queue_area(&mut arena, attacker.player, skill.clone(), false);
    arena.sim.turn(Duration::from_millis(20));

    // Accuracy and both hands, then the victim's armor slot, for each of the two hits.
    arena.sim.dice.script([
        (100, 49),
        (96, 0),
        (96, 0),
        (7, 1),
        (100, 49),
        (96, 95),
        (96, 95),
        (7, 1),
    ]);
    queue_area(&mut arena, attacker.player, skill, true);
    arena.sim.turn(Duration::from_millis(40));

    assert!(arena.sim.is_dead(victim.player));
    assert_eq!(
        victim.handle.inbox.pop().expect("one death").cause,
        crate::death::DeathCause::Player(attacker.player)
    );
    assert!(victim.handle.inbox.pop().is_none());
}

async fn equip_brittle_shield(arena: &mut Arena, pool: &PgPool, victim: PlayerId) {
    equip_shield_for_wear(arena, stored_elf(pool).await, victim);
}

fn equip_shield_for_wear(arena: &mut Arena, mut character: StoredCharacter, victim: PlayerId) {
    (character.level, character.agility) = (6, 0);
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let generation = content::load_for_world(&folder, "repack-1.02i", None, None)
        .expect("season 1")
        .generation;
    let mut class = generation
        .classes
        .iter()
        .find(|entry| entry.key.0 == "fairy_elf")
        .expect("elf class")
        .class_combat()
        .expect("combat rules");
    class.health = 95.0;
    let mut wear = generation.wear.clone().expect("wear rules");
    wear.wear.armor_limit = 0;
    let mut stored = bow_in_hand(&character);
    let shield = &mut stored.items[0];
    shield.definition = "small_shield".into();
    shield.durability = 1;
    shield.options = vec![StoredItemOption {
        definition: "excellent_maximum_life".into(),
        rank: 1,
    }];
    let state = CharacterInventory::load(Arc::new(generation.items().clone()), stored).expect("shield");
    let mut attributes = state.combat_attributes(&class, &character).expect("shield attributes");
    assert_eq!(attributes.max_health, 104.0);
    attributes.defense = 4;
    attributes.dodge = 0;
    arena.sim.clients.get_mut(&victim).expect("joined").combat = Some(PlayerCombat::entering(attributes, 104.0, 20.0));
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
        victim,
        GearTracking {
            inventory,
            character: Arc::new(character),
        },
    );
}

pub(super) fn prepare_wear_attacker(
    arena: &mut Arena,
    player: PlayerId,
    target: game::skills::SkillTarget,
) -> game::skills::SkillKey {
    use game::skills::{
        AreaLimits, ClientSkill, Quantity, SkillAction, SkillCatalog, SkillDamage, SkillKey, SkillKind, Terms,
    };
    let key = SkillKey("listed_blow".into());
    let mut skills = SkillCatalog::default();
    skills
        .insert(SkillKind {
            key: key.clone(),
            client: ClientSkill { number: 9 },
            classes: vec![game::items::ClassRequirement {
                key: ClassKey("dark_knight".into()),
                promoted: false,
            }],
            requires: Default::default(),
            mana: 0,
            ag: 0,
            range: 6,
            target,
            action: SkillAction::Damage(SkillDamage::Weapon {
                percent: Quantity {
                    terms: Terms {
                        base: Some(100),
                        ..Terms::default()
                    },
                    by_class: Vec::new(),
                },
                element: None,
            }),
        })
        .expect("one skill");
    let skills = Arc::new(skills);
    let mut rules = super::summons::rules();
    rules.skills = Arc::clone(&skills);
    rules.area_skills = AreaLimits {
        window: Duration::from_secs(8),
        lists_per_cast: 5,
        targets_per_list: 5,
    };
    arena.sim.attacks.rules = Some(rules);
    enable_wear_pvp(arena);
    let mut attributes = super::knight();
    (attributes.level, attributes.attack_rating) = (6, 100);
    attributes.right_hand = [5, 100];
    attributes.left_hand = [5, 100];
    let mut book = SkillBook::new(20, [key.clone()].into());
    assert!(book.learn(&key, 0).is_some());
    arena.sim.clients.get_mut(&player).expect("joined").combat =
        Some(PlayerCombat::entering(attributes, 110.0, 20.0).with_skills(book, skills));
    key
}

pub(super) fn queue_area(arena: &mut Arena, player: PlayerId, skill: game::skills::SkillKey, listed: bool) {
    use crate::world_thread::ToWorld;
    use crate::world_thread::area::{AreaOrder, AreaRequest};
    let order = if listed {
        AreaOrder::Hits {
            skill: Some(skill),
            targets: vec![2, 2, 2],
        }
    } else {
        AreaOrder::Announce {
            skill: Some(skill),
            cell: AT,
            heading: 0,
        }
    };
    arena.sim.handle(ToWorld::Area(AreaRequest {
        player,
        player_index: arena.sim.clients[&player].index.number(),
        order,
        arming: crate::world_thread::arming::Arming::bare(),
        received: std::time::Instant::now(),
    }));
}

fn enable_wear_pvp(arena: &mut Arena) {
    arena.sim.world.set_versus_rules(Some(game::VersusRules {
        minimum_level: std::num::NonZeroU16::MIN.saturating_add(5),
        automatic_area_targets: game::AutomaticAreaTargets::MonstersOnly,
    }));
}

#[sqlx::test]
async fn a_targeted_player_skill_uses_the_casters_minimum_for_armor_wear(pool: PgPool) {
    let mut arena = Arena::new().await;
    let attacker = arena.hero("Alice", 1).await;
    let victim = arena.hero("Bobby", 2).await;
    equip_brittle_shield(&mut arena, &pool, victim.player).await;
    let skill = prepare_wear_attacker(&mut arena, attacker.player, game::skills::SkillTarget::Enemy);
    arena.sim.dice.script([(100, 49), (96, 0), (96, 0), (7, 1)]);
    arena.sim.handle(crate::world_thread::ToWorld::Cast(
        crate::world_thread::cast::CastRequest {
            player: attacker.player,
            player_index: 1,
            skill: Some(skill),
            target: 2,
            received: std::time::Instant::now(),
        },
    ));
    arena.sim.turn(Duration::from_millis(20));

    assert_brittle_shield_broke(&arena, victim.player);
    assert_eq!(arena.sim.combat_of(victim.player).expect("victim").life(), 100.0);
}

#[sqlx::test]
async fn a_zero_damage_monster_hit_leaves_a_shield_that_a_positive_hit_wears(pool: PgPool) {
    let mut arena = with_bull_fighter().await;
    let mut hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    equip_brittle_shield(&mut arena, &pool, player).await;
    let monster = arena.sim.world.monster_sightings(player)[0].monster;
    let blow = || vec![game::Fact::MonsterStrike { monster, player }];
    let set_defense = |arena: &mut Arena, defense| {
        let combat = arena
            .sim
            .clients
            .get_mut(&player)
            .expect("joined")
            .combat
            .as_mut()
            .expect("combat");
        let mut gear = *combat.attributes();
        gear.defense = defense;
        combat.refit(gear).expect("valid combat attributes");
    };
    let durability = |arena: &Arena| {
        arena.sim.gear[&player].inventory.state.lock().expect("inventory").slots[&1]
            .instance
            .durability
    };
    assert_eq!(durability(&arena), 1);

    set_defense(&mut arena, 19);
    arena.sim.dice.script([(1, 0), (1, 0), (7, 1)]);
    arena.sim.land_monster_blows(blow());
    hero.expects(&[0xc1, 8, 0xd7, 0, 1, 0, 0, 0]).await;
    assert_eq!(durability(&arena), 1, "a connected hit of zero must spare the shield");
    assert_eq!(
        arena.sim.dice.roll(NonZeroU32::new(7).expect("armor wear die")),
        1,
        "the zero-damage hit must leave the next wear roll in the script"
    );

    set_defense(&mut arena, 18);
    arena.sim.dice.script([(1, 0), (1, 0), (7, 1)]);
    arena.sim.land_monster_blows(blow());
    hero.expects(&[0xc1, 8, 0xd7, 0, 1, 0, 1, 0]).await;
    hero.expects(&[0xc1, 6, 0x2a, 1, 0, 0]).await;
    assert_eq!(durability(&arena), 0);
}

#[sqlx::test]
async fn a_summon_uses_its_own_minimum_for_armor_wear_against_a_player(pool: PgPool) {
    let (mut arena, owner, _hero) = super::summons::summoner().await;
    let victim = arena.hero("Bobby", 2).await;
    equip_brittle_shield(&mut arena, &pool, victim.player).await;
    let armor = arena
        .sim
        .clients
        .get_mut(&victim.player)
        .expect("victim")
        .combat
        .as_mut()
        .expect("combat");
    let mut defense = *armor.attributes();
    defense.defense = 8;
    armor.refit(defense).expect("a one-point blow");
    enable_wear_pvp(&mut arena);
    let combat = arena
        .sim
        .clients
        .get_mut(&owner)
        .expect("owner")
        .combat
        .as_mut()
        .expect("combat");
    let mut attributes = *combat.attributes();
    attributes.level = 6;
    attributes.left_hand = [1, 1];
    combat.refit(attributes).expect("owner attributes");
    let summon = arena.sim.world.summon_of(owner).expect("goblin");
    let Some(game::Target::Player(target)) = arena.sim.world.target_at(owner, 2) else {
        panic!("visible target")
    };
    arena.sim.dice.script([(1, 0), (1, 0), (7, 1)]);
    arena.sim.land_summon_player_blows(vec![(summon, target)]);

    assert_brittle_shield_broke(&arena, victim.player);
    assert_eq!(arena.sim.combat_of(victim.player).expect("victim").life(), 100.0);
}

#[sqlx::test]
async fn killing_a_summon_reaches_its_owner_out_of_view_without_wearing_their_shield(pool: PgPool) {
    use super::summons::{fence_summon_turn, queue_bare_attack, summon_opponent};

    let (mut arena, owner, mut attacker, mut owner_client) = summon_opponent().await;
    equip_brittle_shield(&mut arena, &pool, owner).await;
    let index = arena.sim.world.monster_sightings(owner)[0].index;
    arena
        .sim
        .world
        .relocate(
            owner,
            game::Location {
                map: MapNumber(0),
                cell: game::Cell { x: AT.x + 20, y: AT.y },
                facing: Direction::East,
            },
            &mut Vec::new(),
        )
        .expect("owner steps out of view");
    assert!(arena.sim.world.monster_sightings(owner).is_empty());
    fence_summon_turn(&arena, &mut owner_client, 0xe8).await;
    let mut cursor = owner_client.seen.len();
    let baseline = cursor;

    queue_bare_attack(&mut arena, attacker.player, index);
    arena.sim.play_movements(Default::default(), &mut Vec::new());

    let [high, low] = index.to_be_bytes();
    let death = [0xc1, 5, 0x17, high, low];
    attacker.expects(&death).await;
    owner_client.expects_after(&mut cursor, &[0xc1, 5, 0xf3, 0x20, 0]).await;
    fence_summon_turn(&arena, &mut owner_client, 0xe9).await;
    assert!(
        !owner_client.seen[baseline..]
            .windows(death.len())
            .any(|packet| packet == death)
    );
    let combat = arena.sim.combat_of(owner).expect("summon owner");
    assert_eq!((combat.life(), combat.attributes().defense), (104.0, 4));
    let gear = &arena.sim.gear[&owner];
    assert_eq!(gear.inventory.state.lock().unwrap().slots[&1].instance.durability, 1);
}

fn assert_brittle_shield_broke(arena: &Arena, victim: PlayerId) {
    let combat = arena.sim.combat_of(victim).expect("victim");
    assert_eq!(combat.attributes().max_health, 100.0);
}

#[sqlx::test]
async fn an_axe_broken_by_the_first_attack_is_bare_for_the_second_attack_of_the_turn(pool: PgPool) {
    let mut arena = Arena::new().await;
    let mut attacker = arena.hero("Alice", 1).await;
    let victim = arena.hero("Bobby", 2).await;
    equip_brittle_axe(&mut arena, &pool, attacker.player).await;
    enable_wear_pvp(&mut arena);
    wear_target(&mut arena, victim.player);

    arena.sim.attacks.rules = Some(super::summons::rules());
    arena.sim.limits.messages_per_player_per_turn = NonZeroUsize::MIN.saturating_add(1);
    // F19, F38–F40 and F119: the 1/18 Small Axe adds [1, 3] to [4, 7] until it breaks.
    arena
        .sim
        .dice
        .script([(67, 0), (6, 0), (4, 0), (67, 0), (4, 0), (4, 0)]);
    queue_wear_attacks(&mut arena, attacker.player, 2);
    arena.sim.turn(Duration::from_millis(20));

    assert_eq!(arena.sim.combat_of(victim.player).unwrap().life(), 105.0);
    let mut cursor = 0;
    attacker.expects_after(&mut cursor, &[0xc1, 6, 0x2a, 0, 0, 0]).await;
    attacker
        .expects_after(&mut cursor, &[0xc1, 8, 0xd7, 0, 2, 0, 3, 0])
        .await;
    attacker
        .expects_after(&mut cursor, &[0xc1, 8, 0xd7, 0, 2, 0, 2, 0])
        .await;
}

#[sqlx::test]
async fn a_shield_uses_the_minimum_after_the_attackers_axe_breaks(pool: PgPool) {
    let mut arena = Arena::new().await;
    let attacker = arena.hero("Alice", 1).await;
    let victim = arena.hero("Bobby", 2).await;
    let character = stored_elf(&pool).await;
    equip_axe_for_wear(&mut arena, character.clone(), attacker.player);
    equip_shield_for_wear(&mut arena, character, victim.player);
    wear_target(&mut arena, victim.player);
    enable_wear_pvp(&mut arena);
    arena.sim.attacks.rules = Some(super::summons::rules());
    arena.sim.dice.script([(67, 0), (6, 0), (4, 0), (7, 1)]);

    queue_wear_attacks(&mut arena, attacker.player, 1);
    arena.sim.turn(Duration::from_millis(20));

    // F39: after the break, 4 divided by the shield's 1 × 5 is zero wear.
    let combat = arena.sim.combat_of(victim.player).unwrap();
    assert_eq!(combat.attributes().max_health, 104.0);
    assert_eq!(combat.life(), 101.0);
}

#[sqlx::test]
async fn a_bare_blow_cannot_wear_the_axe_equipped_after_its_rolls(pool: PgPool) {
    let mut arena = Arena::new().await;
    let mut attacker = arena.hero("Alice", 1).await;
    let player = attacker.player;
    let victim = arena.hero("Bobby", 2).await;
    equip_brittle_axe(&mut arena, &pool, player).await;
    let armed = *arena.sim.combat_of(player).unwrap().attributes();
    let gear = arena.sim.gear.remove(&player).unwrap();
    let inventory = gear.inventory.state.clone();
    let axe = inventory.lock().unwrap().slots.remove(&0).unwrap();
    let bare = inventory
        .lock()
        .unwrap()
        .combat_attributes(&gear.inventory.class, &gear.character)
        .unwrap();
    arena.sim.refit_player(player, bare);
    arena.sim.track_gear(player, gear);
    enable_wear_pvp(&mut arena);
    wear_target(&mut arena, victim.player);
    arena.sim.attacks.rules = Some(super::summons::rules());

    let (notice, queued) = std::sync::mpsc::channel();
    let imported = inventory.clone();
    arena.sim.dice.script([(67, 0), (4, 0), (4, 0)]);
    arena.sim.dice.after_script(move || {
        imported.lock().unwrap().slots.insert(0, axe);
        notice
            .send(crate::world_thread::ToWorld::EquipmentChanged {
                player,
                change: EquipmentChange {
                    equipment: crate::profile::EMPTY_APPEARANCE,
                    changes: Vec::new(),
                    attributes: armed,
                    skills: Vec::new(),
                },
            })
            .unwrap();
    });

    queue_wear_attacks(&mut arena, player, 1);
    arena.sim.turn(Duration::from_millis(20));

    attacker.expects(&[0xc1, 8, 0xd7, 0, 2, 0, 2, 0]).await;
    assert_eq!(inventory.lock().unwrap().slots[&0].instance.durability, 1);
    arena
        .sim
        .handle(queued.try_recv().expect("the equipment notice was left queued"));
}

#[sqlx::test]
async fn a_blow_banked_during_an_inventory_write_wears_without_another_blow(pool: PgPool) {
    let mut arena = Arena::new().await;
    let mut attacker = arena.hero("Alice", 1).await;
    let player = attacker.player;
    let victim = arena.hero("Bobby", 2).await;
    equip_brittle_axe(&mut arena, &pool, player).await;
    enable_wear_pvp(&mut arena);
    wear_target(&mut arena, victim.player);
    arena.sim.attacks.rules = Some(super::summons::rules());
    let inventory = arena.sim.gear[&player].inventory.clone();
    let write = inventory.hold().await;
    let held = inventory.state.lock().unwrap().wear.hold();
    arena.sim.dice.script([(67, 0), (6, 0), (4, 0)]);

    queue_wear_attacks(&mut arena, player, 1);
    arena.sim.turn(Duration::from_millis(20));
    attacker.expects(&[0xc1, 8, 0xd7, 0, 2, 0, 3, 0]).await;
    assert_eq!(inventory.state.lock().unwrap().slots[&0].instance.durability, 1);
    drop(held);
    drop(write);

    arena.sim.turn(Duration::from_millis(40));

    assert_eq!(inventory.state.lock().unwrap().slots[&0].instance.durability, 0);
    attacker.expects(&[0xc1, 6, 0x2a, 0, 0, 0]).await;
}

fn queue_wear_attacks(arena: &mut Arena, attacker: PlayerId, count: u8) {
    let received = std::time::Instant::now();
    for _ in 0..count {
        arena.sim.handle(crate::world_thread::ToWorld::Attack(
            crate::world_thread::AttackRequest {
                player: attacker,
                player_index: 1,
                target: 2,
                action: 0x78,
                facing: Direction::North,
                received,
                aimed: None,
                weapon: game::WeaponReach::Hand,
                projectile: None,
                hold: None,
                emptied: None,
            },
        ));
    }
}

async fn equip_brittle_axe(arena: &mut Arena, pool: &PgPool, player: PlayerId) {
    equip_axe_for_wear(arena, stored_elf(pool).await, player);
}

fn equip_axe_for_wear(arena: &mut Arena, mut character: StoredCharacter, player: PlayerId) {
    (character.level, character.strength, character.agility) = (6, 28, 20);
    (character.vitality, character.energy) = (25, 10);
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let generation = content::load_for_world(&folder, "repack-1.02i", None, None)
        .expect("season 1")
        .generation;
    let class = generation
        .classes
        .iter()
        .find(|entry| entry.key.0 == "dark_knight")
        .expect("knight class")
        .class_combat()
        .expect("combat rules");
    let mut wear = generation.wear.clone().expect("wear rules");
    wear.wear.normal_weapon_limit = 0;
    let mut stored = bow_in_hand(&character);
    let axe = &mut stored.items[0];
    axe.slot = ItemSlot::Equipment(0);
    axe.definition = "small_axe".into();
    axe.durability = 1;
    axe.options.clear();
    let state = CharacterInventory::load(Arc::new(generation.items().clone()), stored).expect("axe");
    let attributes = state.combat_attributes(&class, &character).expect("axe attributes");
    arena
        .sim
        .clients
        .get_mut(&player)
        .unwrap()
        .combat
        .as_mut()
        .unwrap()
        .refit(attributes)
        .unwrap();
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
        player,
        GearTracking {
            inventory,
            character: Arc::new(character),
        },
    );
}

fn wear_target(arena: &mut Arena, target: PlayerId) {
    let combat = arena.sim.clients.get_mut(&target).unwrap().combat.as_mut().unwrap();
    let mut defense = *combat.attributes();
    (defense.level, defense.defense, defense.dodge) = (6, 2, 0);
    combat.refit(defense).expect("the same defense for both attacks");
}

#[sqlx::test]
async fn a_listed_skill_reads_the_axe_wear_before_its_second_blow(pool: PgPool) {
    use crate::world_thread::ToWorld;
    use crate::world_thread::area::{AreaOrder, AreaRequest};

    let mut arena = Arena::new().await;
    let attacker = arena.hero("Alice", 1).await;
    let victim = arena.hero("Bobby", 2).await;
    let skill = prepare_wear_attacker(
        &mut arena,
        attacker.player,
        game::skills::SkillTarget::Listed { radius: 8 },
    );
    equip_brittle_axe(&mut arena, &pool, attacker.player).await;
    wear_target(&mut arena, victim.player);
    queue_area(&mut arena, attacker.player, skill.clone(), false);
    arena.sim.turn(Duration::from_millis(20));

    arena
        .sim
        .dice
        .script([(67, 0), (6, 0), (4, 0), (67, 0), (4, 0), (4, 0)]);
    arena.sim.handle(ToWorld::Area(AreaRequest {
        player: attacker.player,
        player_index: 1,
        order: AreaOrder::Hits {
            skill: Some(skill),
            targets: vec![2, 2],
        },
        arming: crate::world_thread::arming::Arming::bare(),
        received: std::time::Instant::now(),
    }));
    arena.sim.turn(Duration::from_millis(40));

    // The first entry deals 3 with the axe and the second deals 2 without it (F38–F40).
    assert_eq!(arena.sim.combat_of(victim.player).unwrap().life(), 105.0);
}

#[sqlx::test]
async fn an_automatic_area_skill_reads_wear_between_its_targets(pool: PgPool) {
    let mut arena = Arena::new().await;
    let attacker = arena.hero("Alice", 1).await;
    let first = arena.hero("Bobby", 2).await;
    let second = arena.hero("Carol", 3).await;
    let skill = prepare_wear_attacker(
        &mut arena,
        attacker.player,
        game::skills::SkillTarget::Around { radius: 4 },
    );
    arena.sim.world.set_versus_rules(Some(game::VersusRules {
        minimum_level: NonZeroU16::MIN.saturating_add(5),
        automatic_area_targets: game::AutomaticAreaTargets::MonstersAndPlayers,
    }));
    equip_brittle_axe(&mut arena, &pool, attacker.player).await;
    wear_target(&mut arena, first.player);
    wear_target(&mut arena, second.player);

    arena
        .sim
        .dice
        .script([(67, 0), (6, 0), (4, 0), (67, 0), (4, 0), (4, 0)]);
    queue_area(&mut arena, attacker.player, skill, false);
    arena.sim.turn(Duration::from_millis(20));

    let mut life = [first.player, second.player].map(|player| arena.sim.combat_of(player).unwrap().life());
    life.sort_by(f32::total_cmp);
    assert_eq!(life, [107.0, 108.0]);
}

#[sqlx::test]
async fn a_pvp_death_cannot_choose_an_item_acquired_after_respawn(pool: PgPool) {
    let mut arena = Arena::new().await;
    let (mut victim, _, inventory) = elf_about_to_wear_a_bow(&mut arena, &pool).await;
    let attacker = arena.hero("Attacker", 2).await;
    enable_pvp_death_choice(&mut arena, &mut victim);
    {
        let mut state = inventory.state.lock().unwrap();
        state.ground_pending = Some(crate::character_inventory::GroundRequestKind::Drop);
        let original = state.slots.remove(&1).unwrap();
        state.slots.insert(14, original);
    }
    arena.sim.dice.script([(32, 0)]);

    assert_eq!(
        arena
            .sim
            .damage_player(victim.player, 500, crate::death::DeathCause::Player(attacker.player)),
        DamageOutcome::Killed
    );
    let facts = victim.handle.inbox.pop().unwrap();
    assert!(victim.handle.inbox.item_choice_is_pending(facts.serial));
    assert!(!victim.handle.inbox.owes_zen());

    arena.sim.turn(Duration::from_secs(10));
    assert!(!arena.sim.is_dead(victim.player));
    let claimed = ItemId::from_u128(1);
    let acquired = ItemId::from_u128(2);
    {
        let mut state = inventory.state.lock().unwrap();
        state.ground_pending = None;
        let instance = state.slots[&14].instance.clone();
        state
            .slots
            .insert(12, crate::character_inventory::CharacterItem { id: acquired, instance });
    }
    arena.sim.clients.get_mut(&attacker.player).unwrap().death =
        Some(attacker.handle.clone().ranked(game::Reputation::Warned));
    arena.sim.dice.script([(64, 0), (64, 2)]);
    for _ in 0..2 {
        let (reply, mut choice) = oneshot::channel();
        arena
            .sim
            .handle_death_message(crate::world_thread::ToWorld::ChooseDeathItem {
                player: victim.player,
                serial: facts.serial,
                reply,
            });
        assert_eq!(choice.try_recv().unwrap(), Some(Some(claimed)));
    }
    assert!(victim.handle.inbox.owes_item(claimed));
    assert!(!victim.handle.inbox.owes_item(acquired));
    assert_eq!(inventory.state.lock().unwrap().slots[&12].id, acquired);
}

fn enable_pvp_death_choice(arena: &mut Arena, victim: &mut Hero) {
    Arc::make_mut(&mut victim.handle.rules).pvp_item_drop = Some(game::PvpItemDrop {
        maps: [MapNumber(0)].into(),
        pk_item_drop: false,
    });
    arena.enable_death_item_loss(victim);
    for rank in &mut Arc::make_mut(&mut victim.handle.rules).ranks {
        rank.item_drop.as_mut().unwrap().backpack_attempts = 2;
    }
    arena.sim.clients.get_mut(&victim.player).unwrap().death = Some(victim.handle.clone());
    arena.sim.world.set_versus_rules(Some(game::VersusRules {
        minimum_level: NonZeroU16::MIN,
        automatic_area_targets: game::AutomaticAreaTargets::MonstersOnly,
    }));
}
