//! The teleport request from the client's packet to what both players receive.

use std::time::Duration;

use protocol::Packet;
use sqlx::PgPool;

use crate::characters::Generation;
use crate::login::start;
use crate::program::Running;
use crate::support::{Client, delay_resources};
use crate::world::{OPEN_CELL, Player, seed};

const WATCHER_CELL: [u8; 2] = [178, 117];
const SAFE_CELL: [u8; 2] = [133, 127];
const NEXT_TO_WALL: [u8; 2] = [173, 116];
const TARGET: [u8; 2] = [180, 116];
const QUIET: Duration = Duration::from_millis(300);
// Energy Ball in the first place and Teleport in the second.
const WIZARD_LIST: [u8; 11] = [0xc1, 11, 0xf3, 0x11, 2, 0, 17, 1, 1, 6, 6];
const NO_TELEPORT_LIST: [u8; 8] = [0xc1, 8, 0xf3, 0x11, 1, 0, 17, 1];

/// The knight of `seed` turned into a wizard with `mana`, who knows Energy Ball.
async fn seed_wizard_without_teleport(pool: &PgPool, cell: [u8; 2], mana: f32) {
    seed(pool, "Player", "Knight", cell).await;
    sqlx::query("UPDATE characters SET class = 'dark_wizard', energy = 100, current_mana = $1")
        .bind(mana)
        .execute(pool)
        .await
        .unwrap();
    learn(pool, "energy_ball", 0).await;
}

async fn seed_wizard(pool: &PgPool, cell: [u8; 2], mana: f32) {
    seed_wizard_without_teleport(pool, cell, mana).await;
    learn(pool, "teleport", 1).await;
}

async fn learn(pool: &PgPool, skill: &str, place: i16) {
    sqlx::query(
        "INSERT INTO character_skills (character_id, skill_key, position, level)
         SELECT id, $1, $2, 0 FROM characters WHERE name = 'Knight'",
    )
    .bind(skill)
    .bind(place)
    .execute(pool)
    .await
    .unwrap();
}

struct Pair {
    _running: Running,
    caster: Player,
    watcher: Player,
}

/// Both players in view of each other, with no recovery pulse to move the mana.
async fn pair(pool: &PgPool, label: &str, cell: [u8; 2], skills: &[u8]) -> Pair {
    pair_with(pool, label, cell, skills, delay_resources).await
}

async fn pair_with(
    pool: &PgPool,
    label: &str,
    cell: [u8; 2],
    skills: &[u8],
    amend: impl FnOnce(String) -> String,
) -> Pair {
    let watcher_cell = if cell == SAFE_CELL { [134, 127] } else { WATCHER_CELL };
    seed(pool, "Second", "Watcher", watcher_cell).await;
    let running = start(pool, label, "[presence]\nleave_seconds = 1", amend).await;
    let mut caster = Player::login(&running, "Player", false).await;
    let mut watcher = Player::login(&running, "Second", false).await;
    caster.enter_listing("Knight", cell, skills).await;
    watcher.enter("Watcher", watcher_cell).await;
    appearance(&mut caster.client).await;
    appearance(&mut watcher.client).await;
    Pair {
        _running: running,
        caster,
        watcher,
    }
}

async fn wizards(pool: &PgPool, label: &str, cell: [u8; 2], mana: f32) -> Pair {
    seed_wizard(pool, cell, mana).await;
    pair(pool, label, cell, &WIZARD_LIST).await
}

async fn appearance(client: &mut Client) -> Packet {
    loop {
        let packet = client.receive().await;
        if packet.code() == 0x12 {
            return packet;
        }
    }
}

fn teleport([x, y]: [u8; 2]) -> Packet {
    Packet::encrypted_short(0x1c, &[0, x, y]).unwrap()
}

/// The answer keeps the client's view: gate 0, the map, the cell and the facing.
fn assert_stands(packet: &Packet, cell: [u8; 2]) {
    assert_stands_facing(packet, cell, 1);
}

fn assert_stands_facing(packet: &Packet, [x, y]: [u8; 2], facing: u8) {
    assert_eq!(packet.as_bytes(), [0xc3, 8, 0x1c, 0, 0, x, y, facing]);
}

/// Refused: the answer names the old cell, nothing is charged and nobody else hears of it.
async fn assert_refused(pair: &mut Pair, target: [u8; 2], cell: [u8; 2]) {
    pair.caster.client.send(teleport(target)).await;
    assert_stands(&pair.caster.client.receive().await, cell);
    tokio::join!(
        pair.caster.client.expect_silence(QUIET),
        pair.watcher.client.expect_silence(QUIET)
    );
}

#[sqlx::test]
async fn a_teleport_moves_the_wizard_and_shows_it_to_the_others(pool: PgPool) {
    let mut pair = wizards(&pool, "teleport", OPEN_CELL, 100.0).await;
    let [high, low] = pair.caster.key;

    pair.caster.client.send(teleport(TARGET)).await;

    assert_eq!(
        pair.caster.client.receive().await.as_bytes(),
        [0xc1, 8, 0x27, 0xff, 0, 70, 0, 19]
    );
    assert_stands(&pair.caster.client.receive().await, TARGET);
    pair.watcher.sees_leave(pair.caster.key, QUIET).await;
    let shown = pair.watcher.client.receive().await;
    // No newcomer bit on the key, and state 1 in the low half of the class byte.
    assert_eq!(
        shown.as_bytes()[..10],
        [0xc2, 0, 49, 0x12, 1, high, low, TARGET[0], TARGET[1], 0x01]
    );
    tokio::join!(
        pair.caster.client.expect_silence(QUIET),
        pair.watcher.client.expect_silence(QUIET)
    );
}

#[sqlx::test]
async fn a_teleport_keeps_the_cell_and_the_mana_after_leaving(pool: PgPool) {
    let mut pair = wizards(&pool, "teleport-saved", OPEN_CELL, 100.0).await;
    pair.caster.client.send(teleport(TARGET)).await;
    pair.caster.client.receive().await;
    pair.caster.client.receive().await;

    exit_to_selection(&mut pair.caster.client).await;
    let saved: f32 = sqlx::query_scalar("SELECT current_mana FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(saved, 70.0);
    pair.caster.select("Knight").await;
    let entry = pair.caster.client.receive().await;
    assert_eq!(entry.as_bytes()[4..6], TARGET);
    assert_eq!(entry.as_bytes()[30..32], [70, 0]);
}

async fn exit_to_selection(client: &mut Client) {
    client.send(Packet::encrypted_short(0xf1, &[2, 1]).unwrap()).await;
    while client.receive().await.code() != 0xf1 {}
}

#[sqlx::test]
async fn a_wizard_who_never_learnt_teleport_is_answered_where_it_stands(pool: PgPool) {
    seed_wizard_without_teleport(&pool, OPEN_CELL, 100.0).await;
    let mut pair = pair(&pool, "teleport-unknown", OPEN_CELL, &NO_TELEPORT_LIST).await;

    assert_refused(&mut pair, TARGET, OPEN_CELL).await;
}

#[sqlx::test]
async fn a_refused_teleport_charges_nothing(pool: PgPool) {
    let mut pair = wizards(&pool, "teleport-free-refusal", OPEN_CELL, 30.0).await;
    assert_refused(&mut pair, [OPEN_CELL[0] + 9, OPEN_CELL[1]], OPEN_CELL).await;

    pair.caster.client.send(teleport(TARGET)).await;

    assert_eq!(
        pair.caster.client.receive().await.as_bytes(),
        [0xc1, 8, 0x27, 0xff, 0, 0, 0, 19]
    );
    assert_stands(&pair.caster.client.receive().await, TARGET);
    pair.watcher.sees_leave(pair.caster.key, QUIET).await;
    pair.watcher.client.receive().await;
    assert_refused(&mut pair, OPEN_CELL, TARGET).await;
}

/// A wizard with 19 AG in a world whose Teleport also costs `ag`.
async fn wizards_paying_ag(pool: &PgPool, label: &str, ag: u16) -> Pair {
    let generation = Generation::copy(label);
    let skills = include_str!("../../../../generations/season-1/content/skills.toml");
    let (before, teleport) = skills.split_once("[skills.teleport]").expect("the teleport skill");
    let teleport = teleport.replacen("mana = 30 }", &format!("mana = 30, ag = {ag} }}"), 1);
    generation.write("content/skills.toml", &format!("{before}[skills.teleport]{teleport}"));
    seed_wizard(pool, OPEN_CELL, 100.0).await;
    pair_with(pool, label, OPEN_CELL, &WIZARD_LIST, |config| {
        generation.apply(delay_resources(config))
    })
    .await
}

#[sqlx::test]
async fn a_teleport_without_enough_ag_is_refused(pool: PgPool) {
    let mut pair = wizards_paying_ag(&pool, "teleport-short-ag", 20).await;

    assert_refused(&mut pair, TARGET, OPEN_CELL).await;
}

#[sqlx::test]
async fn a_teleport_with_the_exact_ag_leaves_none(pool: PgPool) {
    let mut pair = wizards_paying_ag(&pool, "teleport-exact-ag", 19).await;

    pair.caster.client.send(teleport(TARGET)).await;

    assert_eq!(
        pair.caster.client.receive().await.as_bytes(),
        [0xc1, 8, 0x27, 0xff, 0, 70, 0, 0]
    );
    assert_stands(&pair.caster.client.receive().await, TARGET);
}

#[sqlx::test]
async fn a_teleport_without_enough_mana_is_refused(pool: PgPool) {
    let mut pair = wizards(&pool, "teleport-mana", OPEN_CELL, 29.0).await;

    assert_refused(&mut pair, TARGET, OPEN_CELL).await;
}

#[sqlx::test]
async fn a_teleport_with_the_exact_mana_leaves_none(pool: PgPool) {
    let mut pair = wizards(&pool, "teleport-exact", OPEN_CELL, 30.0).await;

    pair.caster.client.send(teleport(TARGET)).await;

    assert_eq!(
        pair.caster.client.receive().await.as_bytes(),
        [0xc1, 8, 0x27, 0xff, 0, 0, 0, 19]
    );
    assert_stands(&pair.caster.client.receive().await, TARGET);
}

#[sqlx::test]
async fn a_teleport_nine_cells_away_is_refused(pool: PgPool) {
    let mut pair = wizards(&pool, "teleport-reach", OPEN_CELL, 100.0).await;

    assert_refused(&mut pair, [OPEN_CELL[0] + 9, OPEN_CELL[1]], OPEN_CELL).await;
}

#[sqlx::test]
async fn a_teleport_into_a_wall_is_refused(pool: PgPool) {
    let mut pair = wizards(&pool, "teleport-wall", NEXT_TO_WALL, 100.0).await;

    assert_refused(&mut pair, [NEXT_TO_WALL[0] + 1, NEXT_TO_WALL[1]], NEXT_TO_WALL).await;
}

#[sqlx::test]
async fn a_teleport_out_of_a_safe_zone_is_refused(pool: PgPool) {
    seed_wizard(&pool, SAFE_CELL, 100.0).await;
    seed(&pool, "Second", "Watcher", [134, 127]).await;
    let running = start(&pool, "teleport-safe", "", delay_resources).await;
    let mut caster = Player::login(&running, "Player", false).await;
    caster.enter_listing("Knight", SAFE_CELL, &WIZARD_LIST).await;
    caster.expect_lumen().await;

    caster.client.send(teleport([SAFE_CELL[0] + 2, SAFE_CELL[1]])).await;

    assert_stands(&caster.client.receive().await, SAFE_CELL);
    caster.client.expect_silence(QUIET).await;
}

#[sqlx::test]
async fn a_teleport_while_trading_is_refused(pool: PgPool) {
    let mut pair = wizards(&pool, "teleport-trade", OPEN_CELL, 100.0).await;
    let invite = Packet::encrypted_short(0x36, &pair.watcher.key).unwrap();
    pair.caster.client.send(invite).await;
    assert_eq!(pair.watcher.client.receive().await.code(), 0x36);
    pair.watcher.client.send(Packet::short(0x37, &[1]).unwrap()).await;
    assert_eq!(pair.caster.client.receive().await.code(), 0x37);
    assert_eq!(pair.watcher.client.receive().await.code(), 0x37);

    assert_refused(&mut pair, TARGET, OPEN_CELL).await;
}

#[sqlx::test]
async fn a_walk_sent_before_a_teleport_is_cancelled_by_it(pool: PgPool) {
    let mut pair = wizards(&pool, "teleport-walk", OPEN_CELL, 100.0).await;

    pair.caster.step_east(OPEN_CELL, false).await;
    pair.caster.client.send(teleport([OPEN_CELL[0], 110])).await;

    pair.caster.sees_move(pair.caster.key, [179, 116], 0x70).await;
    assert_eq!(pair.caster.client.receive().await.code(), 0x27);
    let moved = pair.caster.client.receive().await;
    // It keeps the direction the walk gave it.
    assert_stands_facing(&moved, [OPEN_CELL[0], 110], 8);
    pair.caster.client.expect_silence(Duration::from_millis(700)).await;
}

#[sqlx::test]
async fn a_gate_request_moves_nobody(pool: PgPool) {
    let mut pair = wizards(&pool, "teleport-gate", OPEN_CELL, 100.0).await;

    let gate = Packet::encrypted_short(0x1c, &[17, 0, 0]).unwrap();
    pair.caster.client.send(gate).await;

    tokio::join!(
        pair.caster.client.expect_silence(QUIET),
        pair.watcher.client.expect_silence(QUIET)
    );
    assert_refused(&mut pair, [OPEN_CELL[0] + 9, OPEN_CELL[1]], OPEN_CELL).await;
}

#[sqlx::test]
async fn a_refused_teleport_stops_the_walk_for_both_players(pool: PgPool) {
    let mut pair = wizards(&pool, "teleport-refused-walk", OPEN_CELL, 100.0).await;
    let key = pair.caster.key;

    pair.caster.step_east(OPEN_CELL, false).await;
    pair.caster
        .client
        .send(teleport([OPEN_CELL[0] + 9, OPEN_CELL[1]]))
        .await;

    pair.caster.sees_move(key, [179, 116], 0x70).await;
    pair.watcher.sees_move(key, [179, 116], 0x70).await;
    pair.watcher.sees_move(key, OPEN_CELL, 0x70).await;
    assert_stands_facing(&pair.caster.client.receive().await, OPEN_CELL, 8);
    tokio::join!(
        pair.caster.client.expect_silence(Duration::from_millis(700)),
        pair.watcher.client.expect_silence(Duration::from_millis(700))
    );
}

#[sqlx::test]
async fn a_turn_sent_after_a_teleport_is_seen_from_the_new_cell(pool: PgPool) {
    let mut pair = wizards(&pool, "teleport-turn", OPEN_CELL, 100.0).await;
    let [high, low] = pair.caster.key;

    pair.caster.client.send(teleport(TARGET)).await;
    let turn = Packet::short(0x18, &[3, 0x7a]).unwrap();
    pair.caster.client.send(turn).await;

    assert_eq!(pair.caster.client.receive().await.code(), 0x27);
    assert_stands(&pair.caster.client.receive().await, TARGET);
    pair.watcher.sees_leave(pair.caster.key, QUIET).await;
    assert_eq!(pair.watcher.client.receive().await.code(), 0x12);
    assert_eq!(
        pair.watcher.client.receive().await.as_bytes(),
        [0xc1, 7, 0x18, high, low, 3, 0x7a]
    );
}
