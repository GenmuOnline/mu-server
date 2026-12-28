//! An elf's summon skill, from the client's packet to what she and those around her receive.

use std::time::Duration;

use protocol::Packet;
use sqlx::PgPool;

use crate::attack::{arrivals, next, still_monster};
use crate::casting::soft_monster_with_life;
use crate::experience::until_experience;
use crate::login::start;
use crate::program::Running;
use crate::support::delay_resources;
use crate::world::{OPEN_CELL, Player, seed};

const WATCHER_CELL: [u8; 2] = [178, 117];
const SUMMON_GOBLIN: u8 = 30;
pub(super) const GOBLIN_ONLY: [u8; 8] = [0xc1, 8, 0xf3, 0x11, 1, 0, SUMMON_GOBLIN, 6];
// One cell west and one south of the elf.
const BIRTH_CELL: [u8; 2] = [177, 117];
const OWNER: [u8; 10] = *b"Caster\0\0\0\0";
const NEWCOMER: u8 = 0x80;

/// An elf with 100 mana who knows Summon Goblin, and a watcher beside her.
async fn seed_elf(pool: &PgPool) {
    seed(pool, "Player", "Caster", OPEN_CELL).await;
    seed(pool, "Second", "Watcher", WATCHER_CELL).await;
    for statement in [
        "UPDATE characters SET class = 'fairy_elf', energy = 200, current_mana = 100 WHERE name = 'Caster'",
        "INSERT INTO character_skills (character_id, position, skill_key, level)
         SELECT id, 0, 'summon_goblin', 0 FROM characters WHERE name = 'Caster'",
    ] {
        sqlx::query(statement).execute(pool).await.unwrap();
    }
}

struct Scene {
    _running: Running,
    elf: Player,
    watcher: Player,
}

async fn scene(pool: &PgPool, label: &str) -> Scene {
    let running = start(pool, label, "", delay_resources).await;
    let mut elf = Player::login(&running, "Player", false).await;
    elf.enter_listing("Caster", OPEN_CELL, &GOBLIN_ONLY).await;
    let mut watcher = Player::login(&running, "Second", false).await;
    watcher.enter("Watcher", WATCHER_CELL).await;
    Scene {
        _running: running,
        elf,
        watcher,
    }
}

/// A skill on oneself names the caster's own object number.
pub(super) async fn cast_summon(elf: &mut Player) {
    let [high, low] = elf.key;
    let request = Packet::encrypted_short(0x19, &[SUMMON_GOBLIN, high, low]).unwrap();
    elf.client.send(request).await;
}

struct Summoned {
    appearance: Packet,
    life: Packet,
    mana: Packet,
}

impl Summoned {
    /// The object number of the summon, without the newcomer mark.
    fn key(&self) -> [u8; 2] {
        key_of(&self.appearance)
    }
}

pub(super) fn key_of(appearance: &Packet) -> [u8; 2] {
    let bytes = appearance.as_bytes();
    [bytes[5] & !NEWCOMER, bytes[6]]
}

fn is_summon_life(packet: &Packet) -> bool {
    packet.code() == 0xf3 && packet.as_bytes()[3] == 0x20
}

/// The three answers to a summon, in whatever order they come.
async fn summoned(elf: &mut Player) -> Summoned {
    let (mut appearance, mut life, mut mana) = (None, None, None);
    loop {
        let packet = elf.client.receive().await;
        match packet.code() {
            0x1f => appearance = Some(packet),
            0x27 => mana = Some(packet),
            _ if is_summon_life(&packet) => life = Some(packet),
            _ => {}
        }
        if let (Some(appearance), Some(life), Some(mana)) = (&appearance, &life, &mana) {
            return Summoned {
                appearance: appearance.clone(),
                life: life.clone(),
                mana: mana.clone(),
            };
        }
    }
}

/// Waits for a departure that names this object.
pub(super) async fn sees_withdrawn(player: &mut Player, key: [u8; 2]) {
    loop {
        let packet = next(&mut player.client, 0x14).await;
        if packet.as_bytes()[4..].chunks(2).any(|gone| gone == key) {
            return;
        }
    }
}

/// One goblin of the elf, with the newcomer mark, its cells and its facing.
fn assert_newborn_goblin(appearance: &Packet) {
    let bytes = appearance.as_bytes();
    assert_eq!(bytes.len(), 29, "{appearance:?}");
    assert_eq!(&bytes[..5], &[0xc2, 0, 29, 0x1f, 1]);
    assert_eq!(bytes[5] & NEWCOMER, NEWCOMER);
    assert_eq!(&bytes[7..13], &[0, 26, 0, 0, 0, 0]);
    assert_eq!(&bytes[13..17], &[BIRTH_CELL, BIRTH_CELL].concat());
    assert_eq!(bytes[17] & 0xf0, 0x20);
    assert_eq!(&bytes[18..28], &OWNER);
}

#[sqlx::test]
async fn a_summon_skill_brings_the_monster_and_charges_its_mana(pool: PgPool) {
    seed_elf(&pool).await;
    let mut scene = scene(&pool, "summon-arrives").await;

    cast_summon(&mut scene.elf).await;

    let summon = summoned(&mut scene.elf).await;
    assert_newborn_goblin(&summon.appearance);
    assert_eq!(summon.life.as_bytes(), [0xc1, 5, 0xf3, 0x20, 100]);
    assert_eq!(&summon.mana.as_bytes()[3..6], &[0xff, 0, 60]);
    let shown = next(&mut scene.watcher.client, 0x1f).await;
    assert_newborn_goblin(&shown);
    assert_eq!(key_of(&shown), summon.key());
}

#[sqlx::test]
async fn a_player_who_arrives_later_sees_the_summon_as_an_old_one_with_its_owner(pool: PgPool) {
    seed_elf(&pool).await;
    let running = start(&pool, "summon-later", "", delay_resources).await;
    let mut elf = Player::login(&running, "Player", false).await;
    elf.enter_listing("Caster", OPEN_CELL, &GOBLIN_ONLY).await;
    cast_summon(&mut elf).await;
    let summon = summoned(&mut elf).await;

    let mut watcher = Player::login(&running, "Second", false).await;
    watcher.enter("Watcher", WATCHER_CELL).await;

    let shown = loop {
        let packet = watcher.client.receive().await;
        assert_ne!(
            packet.code(),
            0x13,
            "the summon was shown as a wild monster: {packet:?}"
        );
        if packet.code() == 0x1f {
            break packet;
        }
    };
    assert_eq!(shown.as_bytes()[5] & NEWCOMER, 0);
    assert_eq!(key_of(&shown), summon.key());
    assert_eq!(&shown.as_bytes()[18..28], &OWNER);
}

#[sqlx::test]
async fn asking_for_a_summon_again_dismisses_it_at_no_cost(pool: PgPool) {
    seed_elf(&pool).await;
    let mut scene = scene(&pool, "summon-dismiss").await;
    cast_summon(&mut scene.elf).await;
    let key = summoned(&mut scene.elf).await.key();

    cast_summon(&mut scene.elf).await;

    let (mut gone, mut hidden) = (false, false);
    while !(gone && hidden) {
        let packet = scene.elf.client.receive().await;
        assert_ne!(packet.code(), 0x27, "the dismissal was charged");
        gone |= packet.as_bytes() == [0xc1, 6, 0x14, 1, key[0], key[1]];
        hidden |= packet.as_bytes() == [0xc1, 5, 0xf3, 0x20, 0];
    }
    sees_withdrawn(&mut scene.watcher, key).await;
    let quiet = Duration::from_millis(400);
    scene.elf.client.expect_none_of(&[0x1f, 0x27], quiet).await;
}

#[sqlx::test]
async fn a_summon_leaves_when_its_owner_disconnects(pool: PgPool) {
    seed_elf(&pool).await;
    let Scene {
        _running,
        mut elf,
        mut watcher,
    } = scene(&pool, "summon-owner-gone").await;
    cast_summon(&mut elf).await;
    let key = summoned(&mut elf).await.key();

    drop(elf);

    sees_withdrawn(&mut watcher, key).await;
}

#[sqlx::test]
async fn what_a_summon_kills_gives_its_owner_the_experience(pool: PgPool) {
    seed_elf(&pool).await;
    still_monster(&pool).await;
    soft_monster_with_life(&pool, 1).await;
    let Scene {
        _running,
        mut elf,
        mut watcher,
    } = scene(&pool, "summon-kill").await;
    let monster = arrivals(&mut elf.client).await;

    cast_summon(&mut elf).await;

    let (before, reward) = until_experience(&mut elf).await;
    let death = [0xc1, 5, 0x17, monster[0], monster[1]];
    let told: Vec<_> = before.iter().filter(|packet| packet.code() == 0x17).collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].as_bytes(), death);
    // A removal would take the corpse off the screen before its animation ends.
    assert!(before.iter().all(|packet| packet.code() != 0x14), "{before:?}");
    assert_eq!(next(&mut watcher.client, 0x17).await.as_bytes(), death);
    assert_eq!(reward.key.to_be_bytes(), monster);
    assert!(reward.experience > 0 && reward.damage > 0, "{reward:?}");
    let quiet = Duration::from_millis(400);
    // One death pays once: neither is told again.
    elf.client.expect_none_of(&[0x16, 0x17], quiet).await;
    watcher.client.expect_none_of(&[0x14, 0x16, 0x17], quiet).await;
}

#[sqlx::test]
async fn a_view_with_a_wild_monster_and_a_summon_shows_each_as_what_it_is(pool: PgPool) {
    seed_elf(&pool).await;
    still_monster(&pool).await;
    // Enough life to outlast the test under the goblin's blows.
    soft_monster_with_life(&pool, 30000).await;
    let running = start(&pool, "summon-among-monsters", "", delay_resources).await;
    let mut elf = Player::login(&running, "Player", false).await;
    elf.enter_listing("Caster", OPEN_CELL, &GOBLIN_ONLY).await;
    let wild = key_of(&next(&mut elf.client, 0x13).await);
    cast_summon(&mut elf).await;
    let summon = summoned(&mut elf).await.key();

    let mut watcher = Player::login(&running, "Second", false).await;
    watcher.enter("Watcher", WATCHER_CELL).await;

    let (mut seen_wild, mut seen_summon) = (None, None);
    while seen_wild.is_none() || seen_summon.is_none() {
        let packet = watcher.client.receive().await;
        match packet.code() {
            0x13 => seen_wild = Some(packet),
            0x1f => seen_summon = Some(packet),
            _ => {}
        }
    }
    let (seen_wild, seen_summon) = (seen_wild.unwrap(), seen_summon.unwrap());
    assert_eq!((seen_wild.as_bytes()[4], key_of(&seen_wild)), (1, wild));
    assert_eq!((seen_summon.as_bytes()[4], key_of(&seen_summon)), (1, summon));
}

#[sqlx::test]
async fn a_hidden_owner_does_not_name_its_summon_to_a_new_observer(pool: PgPool) {
    seed_elf(&pool).await;
    sqlx::query("UPDATE characters SET staff_role = 'game_master' WHERE name = 'Caster'")
        .execute(&pool)
        .await
        .unwrap();
    let running = start(&pool, "summon-hidden-owner", "", delay_resources).await;
    let mut elf = Player::login(&running, "Player", false).await;
    elf.enter_listing("Caster", OPEN_CELL, &GOBLIN_ONLY).await;
    elf.client
        .send(Packet::short(0, b"Caster\0\0\0\0/hide\0").unwrap())
        .await;
    assert_eq!(elf.client.receive().await.code(), 0x0d);
    cast_summon(&mut elf).await;
    let summon = summoned(&mut elf).await;
    let mut watcher = Player::login(&running, "Second", false).await;
    watcher.enter("Watcher", WATCHER_CELL).await;
    let shown = loop {
        let packet = watcher.client.receive().await;
        if packet.code() == 0x1f {
            break packet;
        }
    };
    assert_eq!(key_of(&shown), summon.key());
    assert_eq!(&shown.as_bytes()[18..28], &[0; 10]);
}
