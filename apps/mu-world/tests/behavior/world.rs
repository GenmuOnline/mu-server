use std::time::{Duration, Instant};

use protocol::Packet;
use sqlx::PgPool;
use storage::{Creation, NewCharacter};

use crate::characters::Generation;
use crate::experience::rule_that_in_play;
use crate::login::{VERSION, greet, start};
use crate::program::Running;
use crate::support::{Client, PASSWORD, WAIT, account, database_of, wait_for_listed};

pub(super) const OPEN_CELL: [u8; 2] = [0xb2, 0x74];
const NEXT_CELL: [u8; 2] = [0xb3, 0x74];
const SAFE_CELL: [u8; 2] = [133, 127];
const NEAR_CELL: [u8; 2] = [0xb2, 0x75];
const FAR_CELL: [u8; 2] = [220, 110];
const NEXT_TO_WALL: [u8; 2] = [173, 116];

pub(super) async fn seed(pool: &PgPool, account_name: &str, name: &str, [x, y]: [u8; 2]) {
    let player = account(pool, account_name).await;
    let character = NewCharacter {
        name: name.to_owned(),
        class: "dark_knight".to_owned(),
        strength: 28,
        agility: 20,
        vitality: 25,
        energy: 10,
        command: 0,
        current_health: 110.0,
        current_mana: 20.0,
        map_number: 0,
        position_x: x,
        position_y: y,
    };
    let database = database_of(pool).await;
    crate::monsters::quiet_population(&database).await;
    let result = database.create_character(player, &character, 5).await.unwrap();
    assert!(matches!(result, Creation::Created(_)), "{result:?}");
}

pub(super) struct Player {
    pub(super) client: Client,
    pub(super) key: [u8; 2],
}

impl Player {
    pub(super) async fn login(running: &Running, name: &str, obfuscated: bool) -> Self {
        let mut client = Client::connect(running.address, obfuscated).await;
        let hello = client.receive().await;
        assert_eq!(&hello.as_bytes()[..5], &[0xc1, 12, 0xf1, 0, 1]);
        let key = hello.as_bytes()[5..7].try_into().unwrap();
        client.login(name, PASSWORD, VERSION, true).await;
        client.expect_login_result(1).await;
        Self { client, key }
    }

    pub(super) async fn select(&mut self, name: &str) {
        let mut body = [0; 11];
        body[0] = 3;
        body[1..1 + name.len()].copy_from_slice(name.as_bytes());
        self.client.send(Packet::short(0xf3, &body).unwrap()).await;
    }

    pub(super) async fn enter(&mut self, name: &str, cell: [u8; 2]) {
        self.enter_listing(name, cell, &[0xc1, 5, 0xf3, 0x11, 0]).await;
    }

    /// For a character whose entry ends with skills.
    pub(super) async fn enter_listing(&mut self, name: &str, cell: [u8; 2], skills: &[u8]) {
        self.select(name).await;
        let entry = self.client.receive().await;
        assert_eq!(&entry.as_bytes()[..4], &[0xc3, 0x34, 0xf3, 3]);
        assert_eq!(entry.as_bytes()[4..6], cell);
        assert_eq!(entry.as_bytes()[6], 0);
        assert_eq!(self.client.receive().await.as_bytes(), [0xc4, 0, 6, 0xf3, 0x10, 0]);
        assert_eq!(self.client.receive().await.as_bytes(), skills);
    }

    pub(super) async fn expect_lumen(&mut self) {
        let lumen = self.client.receive().await;
        assert_eq!(
            lumen.as_bytes(),
            [
                0xc2, 0, 21, 0x13, 1, 0, 7, 0, 255, 0, 0, 0, 0, 123, 133, 123, 133, 0x10, 0, 0, 0
            ]
        );
    }

    pub(super) async fn step_east(&mut self, [x, y]: [u8; 2], obfuscated: bool) {
        let opcode = if obfuscated { 0xa3 } else { 0xd3 };
        self.client
            .send(Packet::short(opcode, &[x, y, 0x71, 0x30]).unwrap())
            .await;
    }

    async fn sees(&mut self, key: [u8; 2], name: &str, cell: [u8; 2]) {
        let packet = self.client.receive().await;
        let bytes = packet.as_bytes();
        assert_eq!(bytes[..5], [0xc2, 0, 49, 0x12, 1]);
        assert_eq!([bytes[5] & 0x7f, bytes[6]], key);
        assert_eq!(bytes[7..9], cell);
        assert_eq!(bytes[9] & 0xf0, 0x20);
        let mut padded = [0; 10];
        padded[..name.len()].copy_from_slice(name.as_bytes());
        assert_eq!(bytes[33..43], padded);
    }

    pub(super) async fn sees_leave(&mut self, [key_high, key_low]: [u8; 2], limit: Duration) {
        let packet = self.client.receive_within(limit).await;
        assert_eq!(packet.as_bytes(), [0xc1, 6, 0x14, 1, key_high, key_low]);
    }

    pub(super) async fn sees_move(&mut self, [key_high, key_low]: [u8; 2], [x, y]: [u8; 2], facing: u8) {
        let packet = self.client.receive().await;
        assert_eq!(packet.as_bytes(), [0xc1, 8, 0xd3, key_high, key_low, x, y, facing]);
    }
}

async fn one_player(pool: &PgPool, name: &str, cell: [u8; 2], obfuscated: bool) -> (Running, Player) {
    seed(pool, "Player", "Knight", cell).await;
    let running = start(pool, name, "", |config| {
        let config = crate::support::delay_resources(config);
        if obfuscated {
            config.replace("obfuscation = false", "obfuscation = true")
        } else {
            config
        }
    })
    .await;
    let player = Player::login(&running, "Player", obfuscated).await;
    (running, player)
}

pub(super) async fn neighbors(pool: &PgPool, name: &str, first_cell: [u8; 2]) -> (Running, Player, Player) {
    neighbors_with_mode(pool, name, first_cell, false).await
}

pub(super) async fn neighbors_with_mode(
    pool: &PgPool,
    name: &str,
    first_cell: [u8; 2],
    obfuscated: bool,
) -> (Running, Player, Player) {
    let watcher_cell = if first_cell == SAFE_CELL { [134, 127] } else { NEAR_CELL };
    seed(pool, "Second", "Watcher", watcher_cell).await;
    let (running, mut first) = one_player(pool, name, first_cell, obfuscated).await;
    let mut second = Player::login(&running, "Second", obfuscated).await;
    first.enter("Knight", first_cell).await;
    second.enter("Watcher", watcher_cell).await;
    expect_neighbors(&mut first, &mut second, first_cell, watcher_cell).await;
    (running, first, second)
}

async fn expect_neighbors(first: &mut Player, second: &mut Player, first_cell: [u8; 2], watcher_cell: [u8; 2]) {
    if first_cell == SAFE_CELL {
        first.expect_lumen().await;
        second.expect_lumen().await;
    }
    first.sees(second.key, "Watcher", watcher_cell).await;
    second.sees(first.key, "Knight", first_cell).await;
}

#[sqlx::test]
async fn entering_gives_the_character_and_an_empty_inventory(pool: PgPool) {
    let (_running, mut player) = one_player(&pool, "enter-world", OPEN_CELL, false).await;
    player.enter("Knight", OPEN_CELL).await;
    player.client.send(Packet::encrypted_short(0xa0, &[]).unwrap()).await;
    assert_eq!(player.client.receive().await.as_bytes(), [0xc1, 4, 0xa0, 0]);
}

#[sqlx::test]
async fn an_area_skill_the_character_does_not_hold_leaves_the_connection_open(pool: PgPool) {
    let (_running, mut player) = one_player(&pool, "area-skill-unheld", OPEN_CELL, false).await;
    player.enter("Knight", OPEN_CELL).await;
    let announcement = [41, 178, 117, 0, 0, 0, 0xff, 0xff, 0];
    player
        .client
        .send(Packet::encrypted_short(0x1e, &announcement).unwrap())
        .await;
    let list = [9, 178, 117, 1, 0];
    player.client.send(Packet::encrypted_short(0x10, &list).unwrap()).await;

    player.client.send(Packet::encrypted_short(0xa0, &[]).unwrap()).await;

    assert_eq!(player.client.receive().await.as_bytes(), [0xc1, 4, 0xa0, 0]);
    // Triple Shot lists, of as many targets as the client puts in one.
    for targets in 1..=5 {
        let mut list = vec![24, 178, 117, 1, targets];
        list.extend((1..=targets).flat_map(|key| [0, key, 0]));
        player.client.send(Packet::encrypted_short(0x10, &list).unwrap()).await;

        player.client.send(Packet::encrypted_short(0xa0, &[]).unwrap()).await;

        assert_eq!(player.client.receive().await.as_bytes(), [0xc1, 4, 0xa0, 0]);
    }
}

#[sqlx::test]
async fn another_accounts_character_cannot_be_entered(pool: PgPool) {
    seed(&pool, "Other", "Forbidden", OPEN_CELL).await;
    let (_running, mut player) = one_player(&pool, "enter-other-character", OPEN_CELL, false).await;
    player.select("Forbidden").await;
    player.client.expect_closed(WAIT).await;
}

#[sqlx::test]
async fn disconnecting_during_selection_never_shows_a_player_to_neighbors(pool: PgPool) {
    seed(&pool, "Second", "Watcher", NEAR_CELL).await;
    let (running, mut player) = one_player(&pool, "disconnect-during-selection", OPEN_CELL, false).await;
    let mut watcher = Player::login(&running, "Second", false).await;
    watcher.enter("Watcher", NEAR_CELL).await;

    let mut lock = pool.begin().await.expect("start the row lock transaction");
    sqlx::query(
        "SELECT account_sessions.account_id FROM account_sessions
         JOIN accounts ON accounts.id = account_sessions.account_id
         WHERE accounts.login_name = 'Player' FOR UPDATE OF account_sessions",
    )
    .fetch_one(&mut *lock)
    .await
    .expect("lock the entering player's session");

    player.select("Knight").await;
    wait_for_lock(&pool, "%FOR NO KEY UPDATE OF accounts, account_sessions%").await;
    drop(player);
    wait_for_lock(&pool, "DELETE FROM account_sessions WHERE token = $1").await;
    lock.commit().await.expect("release the session row");

    watcher.client.expect_silence(Duration::from_millis(500)).await;
}

async fn wait_for_lock(pool: &PgPool, query_pattern: &str) {
    tokio::time::timeout(WAIT, async {
        loop {
            let blocked: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM pg_stat_activity
                 WHERE datname = current_database() AND wait_event_type = 'Lock' AND query LIKE $1)",
            )
            .bind(query_pattern)
            .fetch_one(pool)
            .await
            .expect("check that the world is waiting for the row lock");
            if blocked {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("query did not wait for the session row: {query_pattern}"));
}

#[sqlx::test]
async fn two_players_near_each_other_see_each_other(pool: PgPool) {
    let _neighbors = neighbors(&pool, "nearby-players", OPEN_CELL).await;
}

#[sqlx::test]
async fn a_walk_is_echoed_and_seen(pool: PgPool) {
    let (_running, mut first, mut second) = neighbors(&pool, "walk-echo", OPEN_CELL).await;
    first.step_east(OPEN_CELL, false).await;
    first.sees_move(first.key, NEXT_CELL, 0x70).await;
    second.sees_move(first.key, NEXT_CELL, 0x70).await;
}

#[sqlx::test]
async fn a_player_far_away_sees_neither(pool: PgPool) {
    seed(&pool, "Second", "Watcher", FAR_CELL).await;
    let (running, mut first) = one_player(&pool, "distant-players", OPEN_CELL, false).await;
    first.enter("Knight", OPEN_CELL).await;
    let mut second = Player::login(&running, "Second", false).await;
    second.enter("Watcher", FAR_CELL).await;
    tokio::join!(
        first.client.expect_silence(Duration::from_millis(500)),
        second.client.expect_silence(Duration::from_millis(500))
    );
}

#[sqlx::test]
async fn a_path_from_somewhere_else_moves_nobody(pool: PgPool) {
    let (_running, mut first, mut second) = neighbors(&pool, "wrong-walk-origin", OPEN_CELL).await;
    first.step_east([0xb8, 0x74], false).await;
    first.sees_move(first.key, OPEN_CELL, 0).await;
    second.client.expect_silence(Duration::from_millis(350)).await;
}

#[sqlx::test]
async fn a_path_through_a_wall_moves_nobody(pool: PgPool) {
    let (_running, mut first, mut second) = neighbors(&pool, "walk-through-wall", NEXT_TO_WALL).await;
    first.step_east(NEXT_TO_WALL, false).await;
    first.sees_move(first.key, NEXT_TO_WALL, 0).await;
    second.client.expect_silence(Duration::from_millis(350)).await;
}

#[sqlx::test]
async fn a_walk_request_inside_the_receive_interval_is_ignored(pool: PgPool) {
    let (_running, mut player) = one_player(&pool, "receive-interval", OPEN_CELL, false).await;
    player.enter("Knight", OPEN_CELL).await;
    let request = Packet::short(0xd3, &[OPEN_CELL[0], OPEN_CELL[1], 0x71, 0x30]).unwrap();
    player.client.repeat_clear(request, 2).await;
    player.sees_move(player.key, NEXT_CELL, 0x70).await;
    player.client.expect_silence(Duration::from_millis(350)).await;
}

#[sqlx::test]
async fn a_reconnected_player_keeps_the_walk_receive_interval(pool: PgPool) {
    let generation = Generation::copy("retain-walk-interval");
    let maps = include_str!("../../../../generations/season-1/content/maps.toml");
    generation.write(
        "content/maps.toml",
        &maps.replace("walk_receive_milliseconds = 100", "walk_receive_milliseconds = 60000"),
    );
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    let running = start(&pool, "retain-walk-interval", "", |config| generation.apply(config)).await;
    let mut first = Player::login(&running, "Player", false).await;
    first.enter("Knight", OPEN_CELL).await;
    let turn = Packet::short(0xd3, &[OPEN_CELL[0], OPEN_CELL[1], 0x30]).unwrap();
    first.client.send(turn).await;
    first.sees_move(first.key, OPEN_CELL, 0x30).await;
    drop(first);

    let mut returned = Player::login(&running, "Player", false).await;
    returned.enter("Knight", OPEN_CELL).await;
    returned.step_east(OPEN_CELL, false).await;
    returned.client.expect_silence(Duration::from_millis(400)).await;
}

#[sqlx::test]
async fn a_thousand_walks_in_a_second_close_only_that_client(pool: PgPool) {
    seed(&pool, "Second", "Watcher", FAR_CELL).await;
    let (running, mut first) = one_player(&pool, "walk-flood", OPEN_CELL, false).await;
    first.enter("Knight", OPEN_CELL).await;
    let mut second = Player::login(&running, "Second", false).await;
    second.enter("Watcher", FAR_CELL).await;
    let request = Packet::short(0xd3, &[OPEN_CELL[0], OPEN_CELL[1], 0]).unwrap();
    first.client.repeat_clear(request, 1000).await;
    first.client.expect_closed_after_traffic(WAIT).await;
    second.step_east(FAR_CELL, false).await;
    second.sees_move(second.key, [FAR_CELL[0] + 1, FAR_CELL[1]], 0x70).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn with_obfuscation_a3_is_a_walk_and_every_byte_leaves_xored(pool: PgPool) {
    let (_running, mut player) = one_player(&pool, "walk-with-obfuscation", OPEN_CELL, true).await;
    player.enter("Knight", OPEN_CELL).await;
    player.step_east(OPEN_CELL, true).await;
    player.sees_move(player.key, NEXT_CELL, 0x70).await;
}

#[sqlx::test]
async fn the_one_who_leaves_is_seen_to_disappear(pool: PgPool) {
    let cell = [178, 127];
    let watcher_cell = [163, 127];
    seed(&pool, "Second", "Watcher", watcher_cell).await;
    let (running, mut first) = one_player(&pool, "player-disappears", cell, false).await;
    first.enter("Knight", cell).await;
    let mut second = Player::login(&running, "Second", false).await;
    second.enter("Watcher", watcher_cell).await;
    first.sees(second.key, "Watcher", watcher_cell).await;
    second.sees(first.key, "Knight", cell).await;

    first.step_east(cell, false).await;
    second.sees_move(first.key, [cell[0] + 1, cell[1]], 0x70).await;
    second.sees_leave(first.key, WAIT).await;
}

#[sqlx::test]
async fn someone_who_comes_back_in_time_is_where_it_walked_to(pool: PgPool) {
    let (running, mut first, mut watcher) = neighbors(&pool, "rejoin-at-current-cell", OPEN_CELL).await;
    first.step_east(OPEN_CELL, false).await;
    watcher.sees_move(first.key, NEXT_CELL, 0x70).await;

    // The walk acknowledgement announces the destination before the step completes.
    watcher.client.expect_silence(Duration::from_millis(500)).await;
    drop(first);
    let mut returned = Player::login(&running, "Player", false).await;
    returned.enter("Knight", NEXT_CELL).await;
    watcher.client.expect_no_opcode(0x14, Duration::from_millis(500)).await;
}

#[sqlx::test]
async fn a_second_cut_after_the_entry_packet_keeps_the_character_visible_to_neighbors(pool: PgPool) {
    let (running, first, mut watcher) = neighbors(&pool, "cut-during-reentry", OPEN_CELL).await;
    let original = first.key;
    drop(first);

    let mut returning = Player::login(&running, "Player", false).await;
    returning.select("Knight").await;
    assert_eq!(
        &returning.client.receive().await.as_bytes()[..4],
        &[0xc3, 0x34, 0xf3, 3]
    );
    drop(returning);

    let mut resumed = Player::login(&running, "Player", false).await;
    resumed.enter("Knight", OPEN_CELL).await;
    resumed.sees(watcher.key, "Watcher", NEAR_CELL).await;
    resumed.step_east(OPEN_CELL, false).await;
    watcher.sees_move(original, NEXT_CELL, 0x70).await;
}

#[sqlx::test]
async fn only_the_retained_account_can_rejoin_a_full_world(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    account(&pool, "Second").await;
    let running = start(&pool, "reserved-place", "", |config| {
        config.replace("max_players = 100", "max_players = 1")
    })
    .await;
    let mut first = Player::login(&running, "Player", false).await;
    first.enter("Knight", OPEN_CELL).await;
    drop(first);

    let mut other = greet(&running).await;
    other.login("Second", PASSWORD, VERSION, true).await;
    other.expect_login_result(4).await;
    wait_for_listed(&database_of(&pool).await, |world| world.player_count == 1).await;
    let mut returned = Player::login(&running, "Player", false).await;
    returned.enter("Knight", OPEN_CELL).await;
}

#[sqlx::test]
async fn a_retained_place_becomes_available_when_grace_expires(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    account(&pool, "Second").await;
    let running = start(&pool, "expired-place", "[presence]\nreconnect_seconds = 1", |config| {
        config.replace("max_players = 100", "max_players = 1")
    })
    .await;
    let database = database_of(&pool).await;
    let mut first = Player::login(&running, "Player", false).await;
    first.enter("Knight", OPEN_CELL).await;
    wait_for_listed(&database, |world| world.player_count == 1).await;
    let departed = Instant::now();
    drop(first);

    wait_for_listed(&database, |world| world.player_count == 0).await;
    assert!(departed.elapsed() >= Duration::from_secs(1));
    let _admitted = Player::login(&running, "Second", false).await;
}

#[sqlx::test]
async fn someone_who_does_not_come_back_is_seen_to_leave_after_60_seconds(pool: PgPool) {
    let (running, first, mut watcher) = neighbors(&pool, "expire-outside-town", OPEN_CELL).await;
    let departed = Instant::now();
    let key = first.key;
    drop(first);

    for tick in [20_000, 40_000] {
        watcher.client.expect_silence(Duration::from_secs(20)).await;
        watcher.client.keepalive(tick).await;
    }
    watcher.sees_leave(key, Duration::from_secs(25)).await;
    assert!(
        departed.elapsed() >= Duration::from_secs(60),
        "{:?}",
        departed.elapsed()
    );
    let _signed_in_again = Player::login(&running, "Player", false).await;
}

#[sqlx::test]
async fn in_a_safe_zone_it_leaves_after_10_seconds(pool: PgPool) {
    let (running, first, mut watcher) = neighbors(&pool, "expire-in-town", SAFE_CELL).await;
    let departed = Instant::now();
    let key = first.key;
    drop(first);

    watcher.sees_leave(key, Duration::from_secs(14)).await;
    assert!(
        departed.elapsed() >= Duration::from_secs(10),
        "{:?}",
        departed.elapsed()
    );
    let _signed_in_again = Player::login(&running, "Player", false).await;
}

#[sqlx::test]
async fn empty_mana_enters_as_one_point(pool: PgPool) {
    let (_running, mut player) = one_player(&pool, "empty-mana", OPEN_CELL, false).await;
    sqlx::query("UPDATE characters SET current_mana = 0 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    player.select("Knight").await;
    let entry = player.client.receive().await;
    // gObjSetCharacter raises empty mana to one on entry (user.cpp:1348–1351).
    assert_eq!(&entry.as_bytes()[30..34], &[1, 0, 20, 0]);
}

// Points for a class the generation does not declare stop the load.
fn keep_only_the_knights_points(file: &mut toml::Table) {
    let points = file["progression"]["stat_points"].as_table_mut().unwrap();
    points.retain(|class, _| class == "dark_knight");
}

#[sqlx::test]
async fn entry_uses_the_generations_growth_and_bp_weights(pool: PgPool) {
    let generation = Generation::copy("resource-growth");
    generation.write(
        "content/classes.toml",
        r#"[[class]]
key = "dark_knight"
strength = 28
agility = 20
vitality = 25
energy = 10
command = 0
health = 110.0
mana = 20.0
start_map = 0
start_cell = { x = 133, y = 127 }
health_per_level = 5.0
mana_per_level = 3.0
health_per_vitality = 4.0
mana_per_energy = 5.0
bp_weights = [0, 100, 0, 0, 0]
[class.combat]
damage_uses_agility = false
damage_divisors = [7, 4]
defense_agility_divisor = 3
dodge_agility_divisor = 3
attack_speed_agility_divisor = 15
magic_speed_agility_divisor = 20
dual_wield_percent = 55
"#,
    );
    generation.write(
        "content/items.toml",
        "[durability]\nnormal_bonus = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]\nexcellent_bonus = 0\n",
    );
    // The copied experience formula asks for classes this generation no longer declares.
    generation.write("scripts/monster_experience.luau", &rule_that_in_play(""));
    // The copied skills name classes this generation no longer declares.
    generation.write("content/skills.toml", "places = 0\n");
    // An empty item catalog has no keys for the profile's potion rules.
    let profile = include_str!("../../../../generations/season-1/profiles/repack-1.02i.toml");
    let mut rules = profile.parse::<toml::Table>().unwrap();
    rules["recovery"].as_table_mut().unwrap().remove("potions");
    keep_only_the_knights_points(&mut rules);
    generation.write("profiles/repack-1.02i.toml", &toml::to_string(&rules).unwrap());
    let shipped = include_str!("../../../../generations/season-1/generation.toml");
    let mut shared = shipped.parse::<toml::Table>().unwrap();
    keep_only_the_knights_points(&mut shared);
    generation.write("generation.toml", &toml::to_string(&shared).unwrap());
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET level = 3, vitality = 29, energy = 12 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let running = start(&pool, "resource-growth", "", |config| generation.apply(config)).await;
    let mut player = Player::login(&running, "Player", false).await;
    player.select("Knight").await;
    let entry = player.client.receive().await;
    assert_eq!(&entry.as_bytes()[26..38], &[110, 0, 136, 0, 20, 0, 36, 0, 10, 0, 20, 0]);
}

#[sqlx::test]
async fn a_replaced_session_cannot_resume_a_retained_player(pool: PgPool) {
    let (running, mut player) = one_player(&pool, "replaced-while-selecting", OPEN_CELL, false).await;
    player.enter("Knight", OPEN_CELL).await;
    drop(player);

    let mut returned = Player::login(&running, "Player", false).await;
    let replaced = sqlx::query("UPDATE account_sessions SET token = gen_random_uuid()")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(replaced.rows_affected(), 1);
    returned.select("Knight").await;
    returned.client.expect_closed(WAIT).await;
}

#[sqlx::test]
async fn a_refused_hide_writes_one_staff_audit_line(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    let mut running = start(&pool, "hide-audit", "[log]\ndirectory = 'logs'", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;

    let request = Packet::short(0, b"Knight\0\0\0\0/hide\0").unwrap();
    player.client.send(request).await;
    let notice = player.client.receive().await;
    assert_eq!(notice.code(), 0x0d);
    let notice = protocol::profiles::custom_1_02_09::game::Notice::read(&notice, protocol::TextEncoding::Ascii)
        .unwrap()
        .expect("staff command refusal");
    assert_eq!(notice.text, "Only game masters and administrators can hide.");

    drop(player);
    crate::program::type_into(&mut running, "quit\n");
    assert!(crate::program::wait_for_exit(&mut running).success());
    let log = crate::login::log_text(&running);
    let entries: Vec<_> = log
        .lines()
        .filter(|line| line.contains(r#""message":"staff chat command""#))
        .collect();
    assert_eq!(entries.len(), 1);
    assert!(entries[0].contains(r#""character":"Knight""#), "{}", entries[0]);
    assert!(entries[0].contains(r#""command":"/hide""#), "{}", entries[0]);
    assert!(
        entries[0].contains(r#""outcome":"Only game masters and administrators can hide.""#),
        "{}",
        entries[0]
    );
}

#[sqlx::test]
async fn warn_level_audits_a_malformed_staff_move_with_the_actor_name(pool: PgPool) {
    let log = staff_command_log(&pool, "", &[b"Knight\0\0\0\0/move Alice lorencia 1 2 extra\0"]).await;
    let lines: Vec<_> = log
        .lines()
        .filter(|line| line.contains("staff move command") && line.contains("Use /move"))
        .collect();
    assert_eq!(lines.len(), 1, "{log}");
    assert!(lines[0].contains(r#""character":"Knight""#), "{log}");
    let event: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(event["fields"]["arguments"], r#""Alice lorencia 1 2 extra""#);
}

#[sqlx::test]
async fn warn_level_keeps_staff_chat_and_move_audits(pool: PgPool) {
    let log = staff_command_log(&pool, "", &[]).await;
    assert_eq!(log.matches("staff chat command").count(), 4, "{log}");
    assert_eq!(log.matches("staff move command").count(), 1, "{log}");
    assert!(log.contains("Only game masters and administrators can hide."), "{log}");
}

#[sqlx::test]
async fn a_three_argument_staff_move_typo_is_audited(pool: PgPool) {
    let log = staff_command_log(&pool, "", &[b"Knight\0\0\0\0/move Alice lorencia 1\0"]).await;
    assert_eq!(log.matches("staff move command").count(), 2, "{log}");
    assert!(log.contains("Use /move"), "{log}");
}

#[sqlx::test]
async fn a_five_argument_move_typo_without_staff_level_is_not_audited(pool: PgPool) {
    let ordinary = &[&b"Knight\0\0\0\0/move Alice lorencia 1 2 extra\0"[..]];
    let log = staff_command_log_with_ordinary_input(&pool, "", &[], ordinary).await;
    assert_eq!(log.matches("staff move command").count(), 1, "{log}");
}

#[sqlx::test]
async fn a_failed_staff_role_read_warns_and_returns_the_move_syntax_notice(pool: PgPool) {
    let mut running = start_staff_audit_world(&pool, "").await;
    sqlx::query("UPDATE characters SET staff_role = 'game_master'")
        .execute(&pool)
        .await
        .unwrap();
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE characters IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    send_staff_commands(&mut player, &[b"Knight\0\0\0\0/move Alice lorencia 1\0"]).await;
    lock.rollback().await.unwrap();
    drop(player);
    crate::program::type_into(&mut running, "quit\n");
    assert!(crate::program::wait_for_exit(&mut running).success());
    let log = crate::login::log_text(&running);
    assert_eq!(
        log.matches("cannot read the staff level for movement syntax audit")
            .count(),
        1,
        "{log}"
    );
    assert_eq!(log.matches("staff move command").count(), 0, "{log}");
}

#[sqlx::test]
async fn the_audit_target_can_be_turned_off(pool: PgPool) {
    let log = staff_command_log(&pool, "targets = { audit = 'off' }\n", &[]).await;
    assert!(!log.contains("staff chat command"), "{log}");
    assert!(!log.contains("staff move command"), "{log}");
}

#[sqlx::test]
async fn malformed_ordinary_travel_does_not_get_a_staff_audit(pool: PgPool) {
    let log = staff_command_log_with_ordinary_input(&pool, "", &[], &[b"Knight\0\0\0\0/move lorencia extra\0"]).await;
    assert_eq!(log.matches("staff move command").count(), 1, "{log}");
}

async fn staff_command_log(pool: &PgPool, targets: &str, extra: &[&[u8]]) -> String {
    staff_command_log_with_ordinary_input(pool, targets, extra, &[]).await
}

async fn staff_command_log_with_ordinary_input(
    pool: &PgPool,
    targets: &str,
    extra: &[&[u8]],
    ordinary: &[&[u8]],
) -> String {
    let mut running = start_staff_audit_world(pool, targets).await;
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;
    send_staff_commands(
        &mut player,
        &[
            &b"Knight\0\0\0\0/hide\0"[..],
            &b"Knight\0\0\0\0/move Knight lorencia 133 127\0"[..],
        ],
    )
    .await;
    send_staff_commands(&mut player, ordinary).await;
    sqlx::query("UPDATE characters SET staff_role = 'game_master'")
        .execute(pool)
        .await
        .unwrap();
    send_staff_commands(
        &mut player,
        &[
            &b"Knight\0\0\0\0/hide\0"[..],
            &b"Knight\0\0\0\0/unhide\0"[..],
            &b"Knight\0\0\0\0/gm\0"[..],
        ],
    )
    .await;
    send_staff_commands(&mut player, extra).await;
    drop(player);
    crate::program::type_into(&mut running, "quit\n");
    assert!(crate::program::wait_for_exit(&mut running).success());
    crate::login::log_text(&running)
}

async fn start_staff_audit_world(pool: &PgPool, targets: &str) -> crate::program::Running {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    let settings = concat!(
        "[log]\nlevel = 'warn'\ndirectory = 'logs'\n",
        "[commands.move]\nmodule = '",
        env!("CARGO_MANIFEST_DIR"),
        "/../../generations/season-1/scripts/move.luau'\n",
        "memory_bytes = 1048576\nexecution_milliseconds = 1000\n",
        "[commands.move.travel.arrivals]\nlorencia = { x = 133, y = 127 }\n",
        "[commands.move.staff]\nenabled = true\nroles = '",
        env!("CARGO_MANIFEST_DIR"),
        "/../../config/roles.example.toml'\n",
    );
    let settings = settings.replace("[log]\n", &format!("[log]\n{targets}"));
    start(pool, "staff-audit-warn", &settings, |config| config).await
}

async fn send_staff_commands(player: &mut Player, requests: &[&[u8]]) {
    for request in requests {
        player.client.send(Packet::short(0, request).unwrap()).await;
        assert_eq!(player.client.receive().await.code(), 0x0d);
    }
}

#[sqlx::test]
async fn a_visible_player_without_a_role_can_unhide_and_writes_one_audit_line(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    let mut running = start(
        &pool,
        "unhide-audit",
        "[log]\ndirectory = 'logs'",
        crate::support::delay_resources,
    )
    .await;
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;
    let mut observer = Player::login(&running, "Second", false).await;
    observer.enter("Watcher", [178, 117]).await;
    assert_eq!(observer.client.receive().await.code(), 0x12);
    assert_eq!(player.client.receive().await.code(), 0x12);

    player
        .client
        .send(Packet::short(0, b"Knight\0\0\0\0/unhide\0").unwrap())
        .await;
    let notice = player.client.receive().await;
    let decoded = protocol::profiles::custom_1_02_09::game::Notice::read(&notice, protocol::TextEncoding::Ascii)
        .unwrap()
        .expect("notice");
    assert_eq!(decoded.text, "You are visible.");
    observer
        .client
        .expect_none_of(&[0x12, 0x14], Duration::from_millis(200))
        .await;

    drop((player, observer));
    crate::program::type_into(&mut running, "quit\n");
    assert!(crate::program::wait_for_exit(&mut running).success());
    assert_eq!(
        crate::login::log_text(&running)
            .lines()
            .filter(|line| line.contains(r#""command":"/unhide""#))
            .count(),
        1
    );
}

#[sqlx::test]
async fn a_role_check_outage_preserves_hidden_state_and_warns_once_until_recovery(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    sqlx::query("UPDATE characters SET staff_role = 'game_master' WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let mut running = start(
        &pool,
        "role-check-outage",
        "[log]\ndirectory = 'logs'\nlevel = 'warn'",
        |config| {
            crate::support::delay_resources(
                config.replace("staff_role_check_seconds = 10", "staff_role_check_seconds = 1"),
            )
        },
    )
    .await;
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;
    let mut observer = Player::login(&running, "Second", false).await;
    observer.enter("Watcher", [178, 117]).await;
    assert_eq!(observer.client.receive().await.code(), 0x12);
    assert_eq!(player.client.receive().await.code(), 0x12);
    player
        .client
        .send(Packet::short(0, b"Knight\0\0\0\0/hide\0").unwrap())
        .await;
    assert_eq!(player.client.receive().await.code(), 0x0d);
    assert_eq!(observer.client.receive().await.code(), 0x14);

    sqlx::query("ALTER TABLE characters RENAME TO unavailable_characters")
        .execute(&pool)
        .await
        .unwrap();
    tokio::time::timeout(crate::support::WAIT, async {
        while !crate::login::log_text(&running).contains("cannot refresh character staff roles") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("a refresh notices the outage");
    observer.client.expect_none_of(&[0x12], Duration::from_secs(2)).await;
    sqlx::query("UPDATE unavailable_characters SET staff_role = NULL WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("ALTER TABLE unavailable_characters RENAME TO characters")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(observer.client.receive().await.code(), 0x12);

    drop((player, observer));
    crate::program::type_into(&mut running, "quit\n");
    assert!(crate::program::wait_for_exit(&mut running).success());
    let log = crate::login::log_text(&running);
    assert_eq!(log.matches("cannot refresh character staff roles").count(), 1, "{log}");
    assert_eq!(
        log.matches("staff role revoked; character revealed").count(),
        1,
        "{log}"
    );
}

#[sqlx::test]
async fn a_second_process_taking_the_world_stops_refresh_by_the_previous_run(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    sqlx::query("UPDATE characters SET staff_role = 'game_master' WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let first = start(
        &pool,
        "before-staff-takeover",
        "[registry]\nrenew_seconds = 60\nclose_after_seconds = 120\ntakeover_seconds = 120",
        |config| {
            crate::support::delay_resources(
                config.replace("staff_role_check_seconds = 10", "staff_role_check_seconds = 1"),
            )
        },
    )
    .await;
    let mut knight = Player::login(&first, "Player", false).await;
    knight.enter("Knight", OPEN_CELL).await;
    let mut watcher = Player::login(&first, "Second", false).await;
    watcher.enter("Watcher", [178, 117]).await;
    assert_eq!(&watcher.client.receive().await.as_bytes()[29..33], &[0, 0, 0, 1]);

    let _replacement = start(
        &pool,
        "after-staff-takeover",
        "[registry]\nrenew_seconds = 1\nclose_after_seconds = 2\ntakeover_seconds = 2",
        crate::support::delay_resources,
    )
    .await;
    sqlx::query("UPDATE characters SET staff_role = NULL WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();

    watcher
        .client
        .expect_none_of(&[0x12, 0x14], Duration::from_secs(3))
        .await;
}

#[sqlx::test]
async fn the_audit_records_a_return_revealed_by_revocation(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    sqlx::query("UPDATE characters SET staff_role = 'game_master' WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let mut running = start(
        &pool,
        "return-revocation-audit",
        "[log]\nlevel = 'warn'\ndirectory = 'logs'",
        |config| {
            crate::support::delay_resources(
                config.replace("staff_role_check_seconds = 10", "staff_role_check_seconds = 60"),
            )
        },
    )
    .await;
    let mut knight = Player::login(&running, "Player", false).await;
    let mut observer = Player::login(&running, "Second", false).await;
    knight.enter("Knight", OPEN_CELL).await;
    observer.enter("Watcher", [178, 117]).await;
    assert_eq!(observer.client.receive().await.code(), 0x12);
    assert_eq!(knight.client.receive().await.code(), 0x12);
    send_staff_commands(&mut knight, &[b"Knight\0\0\0\0/hide\0"]).await;
    assert_eq!(observer.client.receive().await.code(), 0x14);
    drop(knight);
    sqlx::query("UPDATE characters SET staff_role = NULL WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let mut knight = Player::login(&running, "Player", false).await;
    knight.enter("Knight", OPEN_CELL).await;
    assert_eq!(&observer.client.receive().await.as_bytes()[29..33], &[0; 4]);
    drop((knight, observer));
    crate::program::type_into(&mut running, "quit\n");
    assert!(crate::program::wait_for_exit(&mut running).success());
    let log = crate::login::log_text(&running);
    assert_eq!(
        log.matches("staff role revoked; character revealed").count(),
        1,
        "{log}"
    );
}
