//! A skill cast from the client's packet to what the caster and the others receive.

use std::time::Duration;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::LevelUp;
use sqlx::PgPool;

use crate::attack::{arrivals, attack, next, still_monster};
use crate::characters::Generation;
use crate::experience::{mana_told, until_experience};
use crate::login::start;
use crate::program::Running;
use crate::skills::items_without_the_scroll;
use crate::support::{database_of, delay_resources};
use crate::world::{OPEN_CELL, Player, seed};

const WATCHER_CELL: [u8; 2] = [178, 117];
// Seven cells west of the monster, one more than Energy Ball reaches.
const FAR_CELL: [u8; 2] = [172, 116];
const ENERGY_BALL: u8 = 17;
const FIRE_BALL: u8 = 4;
const EAST: u8 = 3;

/// A monster that stays put and that every skill hits for its full damage.
async fn soft_monster(pool: &PgPool) {
    still_monster(pool).await;
    // More than the casts of a test can take.
    soft_monster_with_life(pool, 30000).await;
}

/// Leaves the monsters already published without defense or evasion, with this life.
pub(crate) async fn soft_monster_with_life(pool: &PgPool, life: u32) {
    let database = database_of(pool).await;
    let catalog = database.population("season-1", None).await.unwrap().unwrap();
    let mut monsters = catalog.monsters.clone();
    for (field, value) in [
        (r#""defense": ?\d+"#, r#""defense":0"#),
        (r#""evasion": ?\d+"#, r#""evasion":0"#),
        (r#""life": ?\d+"#, &format!(r#""life":{life}"#)),
    ] {
        let field = regex::Regex::new(field).unwrap();
        monsters = field.replace_all(&monsters, value).into_owned();
    }
    let published = database
        .publish_population("season-1", catalog.revision, &monsters, &catalog.rows)
        .await
        .unwrap();
    assert_eq!(published, Some(catalog.revision + 1));
}

struct Scene {
    _running: Running,
    caster: Player,
    watcher: Player,
    monster: [u8; 2],
}

async fn scene(running: Running) -> Scene {
    let mut caster = Player::login(&running, "Player", false).await;
    let mut watcher = Player::login(&running, "Second", false).await;
    caster.select("Caster").await;
    watcher.select("Watcher").await;
    // Each one sees the other and the monster, in either order.
    let monster = arrivals(&mut caster.client).await;
    arrivals(&mut watcher.client).await;
    Scene {
        _running: running,
        caster,
        watcher,
        monster,
    }
}

async fn seed_wizard(pool: &PgPool, cell: [u8; 2]) {
    seed(pool, "Player", "Caster", cell).await;
    seed(pool, "Second", "Watcher", WATCHER_CELL).await;
    sqlx::query(
        "UPDATE characters SET class = 'dark_wizard', energy = 200, current_mana = 10000 WHERE name = 'Caster'",
    )
    .execute(pool)
    .await
    .unwrap();
    soft_monster(pool).await;
}

fn cast(skill: u8, [high, low]: [u8; 2]) -> Packet {
    Packet::encrypted_short(0x19, &[skill, high, low]).unwrap()
}

/// The echo of a skill that was not resisted.
fn echo_of(skill: u8, [source_high, source_low]: [u8; 2], [high, low]: [u8; 2]) -> [u8; 8] {
    [0xc3, 8, 0x19, skill, source_high, source_low, high | 0x80, low]
}

/// Turns the caster, which the watcher sees, and checks that no skill was shown before it.
async fn assert_nothing_was_cast(scene: &mut Scene) {
    scene
        .caster
        .client
        .send(Packet::short(0x18, &[EAST, 0x7a]).unwrap())
        .await;
    loop {
        let packet = scene.watcher.client.receive().await;
        assert_ne!(packet.code(), 0x19, "a skill was shown");
        if packet.code() == 0x18 {
            break;
        }
    }
}

#[sqlx::test]
async fn energy_ball_hurts_the_monster_costs_mana_and_is_shown(pool: PgPool) {
    seed_wizard(&pool, OPEN_CELL).await;
    let running = start(&pool, "cast-hit", "", |config| config).await;
    let mut scene = scene(running).await;
    let echo = echo_of(ENERGY_BALL, scene.caster.key, scene.monster);

    for left in [399_u16, 398] {
        scene.caster.client.send(cast(ENERGY_BALL, scene.monster)).await;

        assert_eq!(next(&mut scene.caster.client, 0x19).await.as_bytes(), echo);
        let damage = scene.caster.client.receive().await;
        assert_eq!(
            &damage.as_bytes()[..5],
            &[0xc1, 8, 0xd7, scene.monster[0], scene.monster[1]]
        );
        // Energy 200: Energy Ball deals 200/9+3 = 25 to 200/4+3+1 = 54; Strength 28 bare hands only 3 to 7.
        let dealt = u16::from_be_bytes([damage.as_bytes()[5], damage.as_bytes()[6]]);
        assert!((25..=54).contains(&dealt), "{dealt}");
        let mana = scene.caster.client.receive().await;
        assert_eq!(&mana.as_bytes()[..4], &[0xc1, 8, 0x27, 0xff]);
        assert_eq!(&mana.as_bytes()[4..6], &left.to_be_bytes());
        assert_eq!(next(&mut scene.watcher.client, 0x19).await.as_bytes(), echo);
    }
}

#[sqlx::test]
async fn a_monster_felled_by_a_skill_costs_one_cast_and_gives_one_reward(pool: PgPool) {
    seed_wizard(&pool, OPEN_CELL).await;
    soft_monster_with_life(&pool, 1).await;
    let running = start(&pool, "cast-kill", "", delay_resources).await;
    let mut scene = scene(running).await;

    scene.caster.client.send(cast(ENERGY_BALL, scene.monster)).await;
    let (before, reward) = until_experience(&mut scene.caster).await;

    let levels: Vec<_> = before
        .iter()
        .filter_map(|packet| LevelUp::read(packet).unwrap())
        .collect();
    let [level] = &levels[..] else {
        panic!("one level: {before:?}");
    };
    assert_eq!(level.level, 2);
    let count = |code: u8| before.iter().filter(|packet| packet.code() == code).count();
    // A removal would take the corpse off the screen before its animation ends.
    assert_eq!((count(0x19), count(0x17), count(0x14)), (1, 1, 0), "{before:?}");
    // Counted from the echo, past whatever the entry still had to tell.
    let echo = before.iter().position(|packet| packet.code() == 0x19).expect("an echo");
    assert_eq!(mana_told(&before[echo..]), [399, level.max_mana]);
    assert!(reward.experience > 0, "{reward:?}");
    scene
        .caster
        .client
        .expect_none_of(&[0x14, 0x16, 0x17, 0x19, 0x27, 0xf3], Duration::from_millis(400))
        .await;
}

#[sqlx::test]
async fn a_learned_fire_ball_is_still_cast_after_its_scroll_leaves_the_catalog(pool: PgPool) {
    seed_wizard(&pool, OPEN_CELL).await;
    sqlx::query(
        "INSERT INTO character_skills (character_id, position, skill_key, level)
         SELECT id, 1, 'fire_ball', 0 FROM characters WHERE name = 'Caster'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let generation = Generation::copy("cast-without-scroll");
    generation.write("content/items.toml", &items_without_the_scroll());
    let running = start(&pool, "cast-without-scroll", "", |config| generation.apply(config)).await;
    let mut scene = scene(running).await;

    scene.caster.client.send(cast(FIRE_BALL, scene.monster)).await;

    let echo = echo_of(FIRE_BALL, scene.caster.key, scene.monster);
    assert_eq!(next(&mut scene.caster.client, 0x19).await.as_bytes(), echo);
    let mana = next(&mut scene.caster.client, 0x27).await;
    assert_eq!(&mana.as_bytes()[3..6], &[0xff, 1, 141]);
    assert_eq!(next(&mut scene.watcher.client, 0x19).await.as_bytes(), echo);
}

#[sqlx::test]
async fn a_renumbered_skill_is_cast_and_shown_by_its_new_number(pool: PgPool) {
    seed_wizard(&pool, OPEN_CELL).await;
    let generation = Generation::copy("cast-renumbered");
    let skills = include_str!("../../../../generations/season-1/content/skills.toml");
    generation.write("content/skills.toml", &skills.replace("number = 17 }", "number = 90 }"));
    let running = start(&pool, "cast-renumbered", "", |config| generation.apply(config)).await;
    let mut scene = scene(running).await;

    scene.caster.client.send(cast(ENERGY_BALL, scene.monster)).await;
    assert_nothing_was_paid(&mut scene, Duration::from_millis(300)).await;
    scene.caster.client.send(cast(90, scene.monster)).await;

    let echo = echo_of(90, scene.caster.key, scene.monster);
    assert_eq!(next(&mut scene.caster.client, 0x19).await.as_bytes(), echo);
}

#[sqlx::test]
async fn a_cast_without_mana_spends_the_attack_turn_and_nothing_else(pool: PgPool) {
    seed_wizard(&pool, OPEN_CELL).await;
    sqlx::query(
        "INSERT INTO character_skills (character_id, position, skill_key, level)
         SELECT id, 1, 'fire_ball', 0 FROM characters WHERE name = 'Caster'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let generation = Generation::copy("cast-shortage");
    let skills = include_str!("../../../../generations/season-1/content/skills.toml");
    generation.write(
        "content/skills.toml",
        &skills.replacen("mana = 3 }", "mana = 10000 }", 1),
    );
    // A minute per swing and no recovery of mana or AG, so that nothing is earned while the test runs.
    generation.write(
        "content/limit.toml",
        "[attack_speed]\nmode = 'limit'\nbase_interval_milliseconds = 60000\n\n[recovery.resources]\nevery_pulses = 86400\n",
    );
    let limit = generation.path("content/limit.toml");
    let running = start(&pool, "cast-shortage", "", |config| {
        let settings = format!("[world]\ncontent_settings = '{}'\n", limit.display());
        generation.apply(config).replace("[world]\n", &settings)
    })
    .await;
    let mut scene = scene(running).await;

    for _ in 0..2 {
        scene.caster.client.send(cast(FIRE_BALL, scene.monster)).await;
    }
    let swing = attack(0xd7, scene.monster, 0x78, EAST);
    scene.caster.client.send(swing).await;

    scene.caster.client.expect_silence(Duration::from_millis(150)).await;
}

/// The caster hears nothing of a refused cast: no damage, no mana, no echo.
async fn assert_nothing_was_paid(scene: &mut Scene, window: Duration) {
    scene.caster.client.expect_none_of(&[0x19, 0xd7, 0x27], window).await;
}

#[sqlx::test]
async fn a_skill_the_character_does_not_hold_is_not_cast_and_pays_nothing(pool: PgPool) {
    // Also covers another class's skill, which the book keeps out; `game` tests the class check itself.
    seed(&pool, "Player", "Caster", OPEN_CELL).await;
    seed(&pool, "Second", "Watcher", WATCHER_CELL).await;
    soft_monster(&pool).await;
    let running = start(&pool, "cast-unheld", "", delay_resources).await;
    let mut scene = scene(running).await;

    scene.caster.client.send(cast(ENERGY_BALL, scene.monster)).await;

    assert_nothing_was_cast(&mut scene).await;
    assert_nothing_was_paid(&mut scene, Duration::from_millis(300)).await;
}

#[sqlx::test]
async fn a_monster_past_the_range_of_the_skill_is_not_cast_on(pool: PgPool) {
    seed_wizard(&pool, FAR_CELL).await;
    let running = start(&pool, "cast-far", "", delay_resources).await;
    let mut scene = scene(running).await;

    scene.caster.client.send(cast(ENERGY_BALL, scene.monster)).await;

    assert_nothing_was_cast(&mut scene).await;
    assert_nothing_was_paid(&mut scene, Duration::from_millis(300)).await;
}

/// Falling Slash learned, with a Kris worn down to nothing in the right hand.
async fn seed_knight_with_a_broken_kris(pool: &PgPool) {
    seed(pool, "Player", "Caster", OPEN_CELL).await;
    seed(pool, "Second", "Watcher", WATCHER_CELL).await;
    for statement in [
        "INSERT INTO character_skills (character_id, position, skill_key, level)
         SELECT id, 0, 'falling_slash', 0 FROM characters WHERE name = 'Caster'",
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', 0, 'kris', 0, 0 FROM characters WHERE name = 'Caster'",
    ] {
        sqlx::query(statement).execute(pool).await.unwrap();
    }
    soft_monster(pool).await;
}

#[sqlx::test]
async fn a_learned_skill_is_cast_with_a_broken_weapon(pool: PgPool) {
    seed_knight_with_a_broken_kris(&pool).await;
    let running = start(&pool, "cast-broken", "", |config| config).await;
    let mut scene = scene(running).await;

    scene.caster.client.send(cast(19, scene.monster)).await;

    let echo = echo_of(19, scene.caster.key, scene.monster);
    assert_eq!(next(&mut scene.caster.client, 0x19).await.as_bytes(), echo);
    let damage = next(&mut scene.caster.client, 0xd7).await;
    // The bare hands of the knight, four to seven, doubled by the skill and its energy.
    let dealt = u16::from_be_bytes([damage.as_bytes()[5], damage.as_bytes()[6]]);
    assert!((8..=14).contains(&dealt), "{dealt}");
    let mana = next(&mut scene.caster.client, 0x27).await;
    assert_eq!(&mana.as_bytes()[3..6], &[0xff, 0, 11]);
}

#[sqlx::test]
async fn a_skill_asked_during_the_exit_countdown_is_neither_cast_nor_paid(pool: PgPool) {
    seed_wizard(&pool, OPEN_CELL).await;
    let running = start(
        &pool,
        "cast-leaving",
        "[presence]\nleave_seconds = 3",
        crate::support::delay_resources,
    )
    .await;
    let mut scene = scene(running).await;
    scene
        .caster
        .client
        .send(Packet::encrypted_short(0xf1, &[2, 1]).unwrap())
        .await;
    // The first notice shows that the countdown runs.
    assert_eq!(scene.caster.client.receive().await.code(), 0x0d);

    scene.caster.client.send(cast(ENERGY_BALL, scene.monster)).await;

    // The original drops a skill once the exit countdown runs: no echo, damage or mana.
    assert_nothing_was_paid(&mut scene, Duration::from_millis(400)).await;
    assert_nothing_was_cast(&mut scene).await;
}

#[sqlx::test]
async fn two_casts_of_one_turn_are_both_paid(pool: PgPool) {
    seed_wizard(&pool, OPEN_CELL).await;
    let running = start(&pool, "cast-twice", "", delay_resources).await;
    let mut scene = scene(running).await;

    // One write, so that the world takes both in the same turn.
    scene
        .caster
        .client
        .send_sequence([cast(ENERGY_BALL, scene.monster), cast(ENERGY_BALL, scene.monster)])
        .await;

    for left in [399_u16, 398] {
        let mana = next(&mut scene.caster.client, 0x27).await;
        assert_eq!(
            &mana.as_bytes()[2..6],
            &[0x27, 0xff, left.to_be_bytes()[0], left.to_be_bytes()[1]]
        );
    }
}

#[sqlx::test]
async fn a_hidden_offensive_caster_is_not_named_to_the_victim_or_observer(pool: PgPool) {
    seed(&pool, "Player", "Caster", OPEN_CELL).await;
    seed(&pool, "Second", "Watcher", WATCHER_CELL).await;
    seed(&pool, "Third", "Onlooker", [177, 117]).await;
    sqlx::query("UPDATE characters SET level = 30, agility = 0, vitality = 500, current_health = 800")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE characters SET class = 'dark_wizard', energy = 200, current_mana = 100, staff_role = 'game_master' WHERE name = 'Caster'")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO character_skills (character_id, position, skill_key, level) SELECT id, 0, 'fire_ball', 0 FROM characters WHERE name = 'Caster'")
        .execute(&pool).await.unwrap();
    let running = start(&pool, "hidden-offensive-cast", "", |config| {
        config.replace("pvp = false", "pvp = true")
    })
    .await;
    let mut caster = Player::login(&running, "Player", false).await;
    let mut victim = Player::login(&running, "Second", false).await;
    let mut observer = Player::login(&running, "Third", false).await;
    caster.select("Caster").await;
    victim.enter("Watcher", WATCHER_CELL).await;
    observer.enter("Onlooker", [177, 117]).await;

    caster.client.send(cast(FIRE_BALL, victim.key)).await;
    for recipient in [&mut victim, &mut observer] {
        let shown = packet_of(&mut recipient.client, 0x19).await;
        assert_eq!(&shown.as_bytes()[4..6], &caster.key);
    }
    let hit = packet_of(&mut victim.client, 0xd7).await;
    assert_eq!(&hit.as_bytes()[3..5], &victim.key);
    caster
        .client
        .send(Packet::short(0, b"Caster\0\0\0\0/hide\0").unwrap())
        .await;
    let _ = packet_of(&mut caster.client, 0x0d).await;
    for recipient in [&mut victim, &mut observer] {
        let _ = packet_of(&mut recipient.client, 0x14).await;
    }
    for attack in [cast(FIRE_BALL, victim.key), attack(0xd7, victim.key, 0x78, EAST)] {
        tokio::time::sleep(Duration::from_millis(400)).await;
        caster.client.send(attack).await;
        expect_anonymous_blow(&mut victim, &mut observer).await;
    }
}

async fn expect_anonymous_blow(victim: &mut Player, observer: &mut Player) {
    loop {
        let packet = victim.client.receive().await;
        assert!(
            ![0x18, 0x19].contains(&packet.code()),
            "the victim saw the hidden attacker"
        );
        if packet.code() == 0xd7 {
            assert_eq!(&packet.as_bytes()[3..5], &victim.key);
            assert_ne!(&packet.as_bytes()[5..7], &[0, 0], "the blow dealt no damage");
            break;
        }
    }
    victim
        .client
        .expect_none_of(&[0x18, 0x19], Duration::from_millis(200))
        .await;
    observer
        .client
        .expect_none_of(&[0x18, 0x19, 0xd7], Duration::from_millis(200))
        .await;
}

async fn packet_of(client: &mut crate::support::Client, code: u8) -> Packet {
    tokio::time::timeout(crate::support::WAIT, async {
        loop {
            let packet = client.receive().await;
            if packet.code() == code {
                return packet;
            }
        }
    })
    .await
    .expect("the expected packet")
}
