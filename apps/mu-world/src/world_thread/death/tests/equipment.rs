//! A change of gear that was calculated before a level and applied after it.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use game::skills::SkillBook;
use game::{Arrival, ClassKey, Direction, MapNumber, Progress};
use protocol::Packet;
use sqlx::PgPool;
use storage::{Creation, Database, ItemId, ItemSlot, NewAccount, NewCharacter, PoolLimits};
use storage::{StoredCharacter, StoredInventory, StoredItem, StoredItemOption};
use tokio::net::TcpStream;
use tokio::sync::oneshot;

use super::super::super::wear::GearTracking;
use super::super::super::{EquipmentChange, JoiningOutput, PlayerCombat, VisibleIndex};
use super::{AT, Arena, Hero};
use crate::character_inventory::{CharacterInventory, SharedInventory, granted_skills};
use crate::death::DeathHandle;
use crate::live_character::LiveCharacter;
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
    let generation = content::load_for_world(&folder, "repack-1.02i", None, None).expect("season 1");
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
    async fn join_with(&mut self, combat: PlayerCombat) -> Hero {
        let socket = TcpStream::connect(self.address).await.expect("connect");
        let outbox = self.outboxes.recv().await.expect("outbox");
        let handle = DeathHandle::new(super::rules(), Arc::new(|| Some(0)), 1);
        let mut output = JoiningOutput::new(VisibleIndex::Unmanaged(1), outbox, [0xff; 17]);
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
    let combat = arena
        .sim
        .clients
        .get_mut(&player)
        .and_then(|client| client.combat.as_mut());
    combat.expect("combat").set_progress(reached);
    arena.sim.reach_level(player, 2, 5);
    let risen = arena.sim.gear_attributes(player).expect("gear values");
    assert_eq!((change.attributes.level, risen.level), (1, 2));
    assert_ne!(change.attributes, risen);

    arena.sim.change_equipment(player, change);

    let client = &arena.sim.clients[&player];
    let combat = client.combat.as_ref().expect("combat");
    assert_eq!(combat.progress(), Some(reached));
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
