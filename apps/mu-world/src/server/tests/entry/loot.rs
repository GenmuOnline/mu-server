//! What a monster leaves, picked up over TCP and PostgreSQL.

use std::net::SocketAddr;
use std::num::{NonZeroU16, NonZeroU32, NonZeroU64};
use std::time::Duration;

use content::LootAccess;
use game::items::{ItemInstance, ItemKey, OptionKind};
use game::{Attribute, Cell, MapNumber, PlacedLoot, PlayerId, Spawn, SpawnFacing};
use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::{
    GroundItemsAppear, PartyAnswer, PartyInvitation, PartyLeave, PartyRequest,
};
use sqlx::PgPool;
use tokio::sync::{oneshot, watch};

use super::super::Config;
use super::death::GenerationCopy;
use super::reentry::select_knight;
use super::scrolls::{hold_advisory_lock_seven, wait_for_a_second_waiter};
use super::wire::Wire;
use super::{
    Server, Simulation, WAIT, example, login, receive, receive_code, send, start_arranged, start_with_admission,
};
use crate::registry::Presence;
use crate::world_thread::{LootDrop, LootGoods, ToWorld};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const PILE: Cell = Cell { x: 147, y: 145 };
const PICK_UP: u8 = 0x22;
const GONE: u8 = 0x21;
/// Far past anything the server's own clock reaches during a test, so time stands where it is put.
const APPEARS: u64 = 1_000_000;
const REFUSED: [u8; 11] = [0xc3, 11, 0x22, 0xff, 0, 0, 0, 0, 0, 0, 0];
/// A kris with luck and 20 of durability, as the backpack shows it.
const KRIS: [u8; 7] = [0, 4, 20, 0, 0, 0, 0];
const DEN: Cell = Cell { x: 179, y: 116 };
/// Base experience 24 at the repack Zen rate of 2500 is 60,000, and the ordinary pile adds 7.
const ORDINARY_PILE: [u8; 7] = [0x0f, 0x00, 0xea, 0x00, 0x67, 0xe0, 0x00];
// Every contributor is owed the same base, so the pile does not depend on the experience draw.
const FIXED_BASE: &str = r#"
MUna.on_monster_experience(function(kill)
    local party = kill.mode == "party"
    local shares = {}
    for index, entry in ipairs(if party then kill.party_members else kill.contributions) do
        shares[index] = { recipient = entry.recipient, base_experience = 24 }
    end
    if party then
        return { shares = shares, party_total = 24 }
    end
    return { shares = shares }
end)
"#;

#[sqlx::test]
async fn the_ordinary_zen_of_a_killed_monster_is_picked_up_and_credited(pool: PgPool) -> TestResult {
    let generation = GenerationCopy::of_the_packaged("zen-kill")?;
    std::fs::write(generation.0.join("scripts/monster_experience.luau"), FIXED_BASE)?;
    let mut config = example()?;
    config.world.generation.clone_from(&generation.0);
    // The real worker answers from another thread, which a loaded test machine delays past the example wait.
    config.limits.monster_experience.proposal_milliseconds = NonZeroU64::new(2_000).ok_or("a positive wait")?;
    let (server, simulation, address) = start_with_a_still_bull_fighter(&pool, config).await?;
    let mut knight = enter_beside_the_den(&pool, address, 1_000).await?;

    kill_the_monster(&mut knight).await?;
    let pile = ordinary_pile(&mut knight).await?;
    assert_eq!(zen(&pool, "Knight").await?, 1_000);
    let reply = pick_up_once_free(&mut knight, pile).await?;

    assert_eq!(reply, [0xc3, 9, 0x22, 0xfe, 0, 0, 0xee, 0x4f, 0]);
    assert_eq!(zen(&pool, "Knight").await?, 61_007);
    send(&mut knight, Packet::encrypted_short(PICK_UP, &pile.to_be_bytes())?).await;
    assert_eq!(receive_code(&mut knight, PICK_UP).await.as_bytes(), REFUSED);
    assert_eq!(zen(&pool, "Knight").await?, 61_007);
    drop(knight);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_trace_follows_an_attack_through_death_drop_and_pickup(pool: PgPool) -> TestResult {
    use crate::command::TraceCommand;

    let generation = GenerationCopy::of_the_packaged("protocol-trace")?;
    std::fs::write(generation.0.join("scripts/monster_experience.luau"), FIXED_BASE)?;
    let traces = generation.0.join("traces");
    let mut config = example()?;
    config.world.generation.clone_from(&generation.0);
    config.limits.monster_experience.proposal_milliseconds = 2_000.try_into()?;
    config.protocol_trace = Some(crate::protocol_trace::Settings {
        directory: traces.clone(),
        seconds: 30.try_into()?,
        max_bytes: 64_000.try_into()?,
        waiting_lines: 256.try_into()?,
    });
    let (mut server, simulation, address) = start_with_a_still_bull_fighter(&pool, config).await?;
    let mut knight = enter_beside_the_den(&pool, address, 1_000).await?;
    let start = server.trace(TraceCommand::Start("Knight".into())).await;
    assert!(start.contains("recording"), "{start}");

    kill_the_monster(&mut knight).await?;
    let pile = ordinary_pile(&mut knight).await?;
    let reply = pick_up_once_free(&mut knight, pile).await?;
    assert_eq!(reply, [0xc3, 9, 0x22, 0xfe, 0, 0, 0xee, 0x4f, 0]);

    let _ = server.trace(TraceCommand::Stop).await;
    drop(knight);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    let path = std::fs::read_dir(traces)?.next().ok_or("trace file missing")??.path();
    let log = std::fs::read_to_string(path)?;
    assert_follows_one_kill(&log, pile)
}

#[sqlx::test]
async fn a_session_trace_names_a_player_blow_by_object_number(pool: PgPool) -> TestResult {
    use crate::command::TraceCommand;

    let generation = GenerationCopy::of_the_packaged("pvp-trace")?;
    let traces = generation.0.join("traces");
    let mut config = example()?;
    config.world.pvp = true;
    config.protocol_trace = Some(crate::protocol_trace::Settings {
        directory: traces.clone(),
        seconds: 30.try_into()?,
        max_bytes: 64_000.try_into()?,
        waiting_lines: 256.try_into()?,
    });
    let registry = watch::channel(Presence {
        player_count: 0,
        is_accepting_players: true,
    })
    .0;
    let (mut server, simulation, address, _) = start_arranged(pool.clone(), 65_536, config, registry, |world| {
        world.spawns.clear();
    })
    .await?;
    let mut knight = login(address, "Player", 1).await;
    let mut squire = login(address, "Other", 1).await;
    create(&mut knight, &pool, "Knight", 1000).await?;
    create(&mut squire, &pool, "Squire", 1000).await?;
    sqlx::query("UPDATE characters SET level = 6, agility = 0, current_health = 1, position_x = 178, position_y = 116")
        .execute(&pool)
        .await?;
    select_knight(&mut knight).await?;
    send(&mut squire, Packet::short(0xf3, b"\x03Squire\0\0\0\0")?).await;
    assert_eq!(&receive(&mut squire).await.as_bytes()[2..4], &[0xf3, 3]);
    let player = tokio::time::timeout(WAIT, receive_code(&mut knight, 0x12)).await?;
    let target = [player.as_bytes()[5] & 0x7f, player.as_bytes()[6]];
    let start = server.trace(TraceCommand::Start("Knight".into())).await;
    assert!(start.contains("recording"), "{start}");

    send(&mut knight, Packet::short(0xd7, &[target[0], target[1], 0x78, 3])?).await;
    let death = tokio::time::timeout(WAIT, receive_code(&mut knight, 0x17)).await?;
    assert_eq!(&death.as_bytes()[3..], &target);

    let _ = server.trace(TraceCommand::Stop).await;
    drop((knight, squire));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    let path = std::fs::read_dir(traces)?.next().ok_or("trace file missing")??.path();
    let log = std::fs::read_to_string(path)?;
    let target = u16::from_be_bytes(target);
    assert!(log.contains(&format!("Attack\ttarget={target}")), "{log}");
    assert!(log.contains(&format!("AttackResult\tobject={target} damage=")), "{log}");
    assert!(log.contains(&format!("ObjectDied\tobject={target}")), "{log}");
    assert!(!log.contains("ExperienceGained") && !log.contains("monster="), "{log}");
    Ok(())
}

fn assert_follows_one_kill(log: &str, pile: u16) -> TestResult {
    let attack_line = "\trx\treceived\tC1\tD7\t7\tAttack\ttarget=";
    let attack = log.find(attack_line).ok_or("the attack is missing")?;
    let target = log[attack + attack_line.len()..]
        .split_whitespace()
        .next()
        .ok_or("the target is missing")?;
    let later = [
        format!("\tC1\t17\t5\tObjectDied\tobject={target}\n"),
        format!("\tGroundItemsAppear\tground_key={pile} new=true cell=179,116 zen=60007"),
        format!("\tPickUpItem\tground_key={pile}\n"),
        "\tZenBalance\tbalance=61007\n".to_owned(),
    ];
    let [Some(death), Some(ground), Some(picked_up), Some(balance)] = later.map(|entry| log.find(&entry)) else {
        return Err(format!("a death or loot event is missing:\n{log}").into());
    };
    assert!(
        attack < death && death < ground && ground < picked_up && picked_up < balance,
        "{log}"
    );
    assert!(!log.contains("Knight") && !log.contains("Player"), "{log}");
    Ok(())
}

/// One Bull Fighter that neither moves nor strikes; its money divisor of 1 always leaves the ordinary pile.
async fn start_with_a_still_bull_fighter(
    pool: &PgPool,
    config: Config,
) -> TestResult<(Server, Simulation, SocketAddr)> {
    let registry = watch::channel(Presence {
        player_count: 0,
        is_accepting_players: true,
    })
    .0;
    let (server, simulation, address, _) = start_arranged(pool.clone(), 65_536, config, registry, |generation| {
        let mut monster = crate::test_monsters::bull_fighter();
        monster.attribute = Attribute(0);
        monster.respawn = Duration::from_secs(3_600);
        generation.monsters = vec![monster];
        generation.spawns = vec![Spawn {
            id: None,
            monster: "bull_fighter".into(),
            map: MapNumber(0),
            start: DEN,
            end: DEN,
            distance: 0,
            facing: SpawnFacing::from(0),
            count: NonZeroU16::MIN,
            life: None,
            respawn: None,
        }];
    })
    .await?;
    Ok((server, simulation, address))
}

/// A knight strong enough to fell the monster, one cell west of it.
async fn enter_beside_the_den(pool: &PgPool, address: SocketAddr, balance: i64) -> TestResult<Wire> {
    let mut knight = login(address, "Player", 1).await;
    create(&mut knight, pool, "Knight", balance).await?;
    sqlx::query(
        "UPDATE characters SET position_x = 178, position_y = 116, strength = 2000, agility = 2000
         WHERE name = 'Knight'",
    )
    .execute(pool)
    .await?;
    select_knight(&mut knight).await?;
    Ok(knight)
}

async fn kill_the_monster(knight: &mut Wire) -> TestResult {
    let seen = tokio::time::timeout(WAIT, receive_code(knight, 0x13)).await?;
    let number = [seen.as_bytes()[5] & 0x7f, seen.as_bytes()[6]];
    let swing = Packet::short(0xd7, &[number[0], number[1], 0x78, 3])?;
    for _ in 0..5 {
        send(knight, swing.clone()).await;
    }
    Ok(())
}

/// The key of the pile with the ordinary amount; extra piles, if drawn, hold 7 less.
async fn ordinary_pile(knight: &mut Wire) -> TestResult<u16> {
    let mut experience_paid = false;
    let mut death_announced = false;
    let found = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let packet = receive(knight).await;
            experience_paid |= packet.code() == 0x16;
            death_announced |= packet.code() == 0x17;
            let Some(appeared) = GroundItemsAppear::read(&packet)? else {
                continue;
            };
            if let Some(pile) = appeared.items.iter().find(|entry| entry.item == ORDINARY_PILE) {
                assert!(death_announced, "the death must reach this observer before the Zen");
                assert_eq!((pile.x, pile.y), (179, 116));
                return Ok::<_, Box<dyn std::error::Error>>(pile.key & 0x7fff);
            }
        }
    })
    .await;
    match found {
        Ok(key) => key,
        Err(_) => Err(format!("no pile of 60,007 Zen appeared; experience paid: {experience_paid}").into()),
    }
}

/// The level that the kill brings may still be saving, and a busy character is refused at once.
async fn pick_up_once_free(knight: &mut Wire, key: u16) -> TestResult<Vec<u8>> {
    let request = Packet::encrypted_short(PICK_UP, &key.to_be_bytes())?;
    Ok(tokio::time::timeout(WAIT, async {
        loop {
            send(knight, request.clone()).await;
            let reply = receive_code(knight, PICK_UP).await;
            if reply.as_bytes() != REFUSED {
                return reply.as_bytes().to_vec();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await?)
}

#[sqlx::test]
async fn picked_up_zen_is_added_once(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 1_000).await?;
    let pile = world.zen(60_007, 0, 30).await?;

    let balance = world.pick_up(pile).await?;
    assert_eq!(balance, [0xc3, 9, 0x22, 0xfe, 0, 0, 0xee, 0x4f, 0]);
    assert_eq!(zen(&pool, "Knight").await?, 61_007);

    assert_eq!(world.pick_up(pile).await?, REFUSED);
    assert_eq!(zen(&pool, "Knight").await?, 61_007);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_pile_lasts_thirty_seconds_on_the_floor(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 0).await?;
    let first = world.zen(10, 0, 30).await?;
    let second = world.zen(20, 0, 30).await?;

    world.clock(APPEARS * 1_000 + 29_999)?;
    world.pick_up(first).await?;
    assert_eq!(zen(&pool, "Knight").await?, 10);

    world.clock(APPEARS * 1_000 + 30_000)?;
    let gone = receive_code(&mut world.knight, GONE).await;
    assert_eq!(
        gone.as_bytes()[4..],
        [1, second.key.to_be_bytes()[0], second.key.to_be_bytes()[1]]
    );
    assert_eq!(world.pick_up(second).await?, REFUSED);
    assert_eq!(zen(&pool, "Knight").await?, 10);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn the_zen_cap_refuses_the_whole_pile_and_keeps_it(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 1_999_999_999).await?;
    let mut other = world.second_player(&pool, 1_999_999_990).await?;
    let pile = world.zen(10, 0, 30).await?;

    assert_eq!(world.pick_up(pile).await?, REFUSED);
    assert_eq!(zen(&pool, "Knight").await?, 1_999_999_999);

    pick_up(&mut other, pile).await?;
    assert_eq!(zen(&pool, "Squire").await?, 2_000_000_000);
    drop(other);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_pile_refused_by_the_cap_still_expires_on_time(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 1_999_999_999).await?;
    let pile = world.zen(10, 0, 30).await?;

    world.clock(APPEARS * 1_000 + 29_999)?;
    assert_eq!(world.pick_up(pile).await?, REFUSED);
    world.expires_exactly_at(pile, APPEARS * 1_000 + 30_000).await?;
    assert_eq!(zen(&pool, "Knight").await?, 1_999_999_999);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn large_piles_show_the_client_maximum(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 0).await?;
    world.zen(60_007, 0, 30).await?;
    assert_eq!(world.drawn(), [0x0f, 0x00, 0xea, 0x00, 0x67, 0xe0, 0x00]);

    let pile = world.zen(16_777_216, 0, 30).await?;
    assert_eq!(world.drawn(), [0x0f, 0xff, 0xff, 0x00, 0xff, 0xe0, 0x00]);
    world.pick_up(pile).await?;
    assert_eq!(zen(&pool, "Knight").await?, 16_777_216);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_player_who_arrives_later_sees_the_zen_already_on_the_floor(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 0).await?;
    let pile = world.zen(60_007, 0, 30).await?;

    let mut late = world.second_player(&pool, 0).await?;
    let seen = receive_code(&mut late, 0x20).await;

    let [key_high, key_low] = pile.key.to_be_bytes();
    let header = [0xc2, 0, 16, 0x20, 1, key_high, key_low, PILE.x, PILE.y];
    assert_eq!(seen.as_bytes()[..9], header);
    assert_eq!(seen.as_bytes()[9..], [0x0f, 0x00, 0xea, 0x00, 0x67, 0xe0, 0x00]);
    assert_eq!(key_high & 0x80, 0);
    drop(late);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_picked_up_item_is_saved_with_its_options(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 0).await?;
    let loot = world.kris(None).await?;

    let reply = world.pick_up(loot).await?;
    assert_eq!(reply[..4], [0xc3, 11, 0x22, 12]);
    assert_eq!(reply[4..], KRIS);
    let saved: (String, i16, i64) = sqlx::query_as(
        "SELECT definition, slot, (SELECT count(*) FROM item_options WHERE item_id = items.id) FROM items WHERE definition = 'kris'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(saved, ("kris".to_owned(), 0, 1));
    assert_eq!(world.pick_up(loot).await?, REFUSED);
    assert_eq!(krises(&pool).await?, 1);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_full_backpack_leaves_the_item_on_the_floor(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start_carrying(&pool, 64).await?;
    let mut other = world.second_player(&pool, 0).await?;
    let loot = world.kris(None).await?;

    assert_eq!(world.pick_up(loot).await?, REFUSED);
    assert_eq!(krises(&pool).await?, 0);

    assert_eq!(pick_up(&mut other, loot).await?[3], 12);
    drop(other);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn an_item_refused_by_a_full_backpack_still_expires_on_time(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start_carrying(&pool, 64).await?;
    let loot = world.kris(None).await?;

    world.clock(APPEARS * 1_000 + 59_999)?;
    assert_eq!(world.pick_up(loot).await?, REFUSED);
    world.expires_exactly_at(loot, APPEARS * 1_000 + 60_000).await?;
    assert_eq!(krises(&pool).await?, 0);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn two_players_asking_at_once_get_one_item(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 0).await?;
    let mut other = world.second_player(&pool, 0).await?;
    for round in 1..=4 {
        let loot = world.kris(None).await?;
        let (first, second) = (request(loot)?, request(loot)?);
        tokio::join!(send(&mut world.knight, first), send(&mut other, second));
        let knight = receive_code(&mut world.knight, PICK_UP).await.as_bytes()[3];
        let squire = receive_code(&mut other, PICK_UP).await.as_bytes()[3];

        assert!((knight == 0xff) != (squire == 0xff), "{knight} and {squire}");
        assert_eq!(krises(&pool).await?, round);
    }
    drop(other);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_reserved_drop_outlives_its_deadline_and_goes_once(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 0).await?;
    let mut other = world.second_player(&pool, 0).await?;
    slow_insert(&pool).await?;
    let loot = world.kris(None).await?;
    receive_code(&mut other, 0x20).await;

    world.clock(APPEARS * 1_000 + 59_999)?;
    send(&mut world.knight, request(loot)?).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    world.clock(APPEARS * 1_000 + 61_000)?;
    let reserved = removals(&mut other, loot, Duration::from_secs(3)).await;
    let asked = pick_up(&mut other, loot).await?;
    let committed = removals(&mut other, loot, Duration::from_secs(10)).await;
    world.clock(APPEARS * 1_000 + 62_000)?;
    let later = removals(&mut other, loot, Duration::from_secs(1)).await;

    assert_eq!((reserved, committed, later), (0, 1, 0));
    assert_eq!(asked, REFUSED);
    assert_eq!(krises(&pool).await?, 1);
    drop(other);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn zen_picked_up_while_dying_is_added_before_the_death_is_charged(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 10_000).await?;
    slow_balance(&pool).await?;
    let pile = world.zen(500, 0, 30).await?;
    let death = world.server.presence.active_death_for_test().await;

    send(&mut world.knight, request(pile)?).await;
    wait_until_a_commit_sleeps(&pool).await?;
    death.die_for_test();

    assert_eq!(next_balance(&pool, 10_000).await?, 10_500);
    assert_eq!(next_balance(&pool, 10_500).await?, 10_395);
    let picked_up = receive_code(&mut world.knight, PICK_UP).await;
    assert_eq!(picked_up.as_bytes(), [0xc3, 9, 0x22, 0xfe, 0, 0, 0x29, 0x04, 0]);
    let charged = receive_code(&mut world.knight, PICK_UP).await;
    assert_eq!(charged.as_bytes(), [0xc3, 9, 0x22, 0xfe, 0, 0, 0x28, 0x9b, 0]);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn only_the_owner_takes_it_during_the_priority_even_after_reconnecting(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 0).await?;
    let mut other = world.second_player(&pool, 0).await?;
    let owner = world.player("Knight").await?;
    let loot = world.kris(Some(owner)).await?;

    world.clock(APPEARS * 1_000 + 25_000)?;
    assert_eq!(pick_up(&mut other, loot).await?, REFUSED);
    world.reconnect().await?;
    assert_eq!(world.pick_up(loot).await?[3], 12);
    drop(other);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn party_loot_checks_membership_and_the_priority_at_pickup(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 0).await?;
    let mut squire = world.second_player(&pool, 0).await?;
    let owner = world.player("Knight").await?;
    let (_, squire_index, _) = world
        .server
        .presence
        .trade_connection_for_test("Squire")
        .await
        .ok_or("expected Squire in the world")?;
    let first = world.kris_with_access(Some(owner), LootAccess::Group).await?;
    let second = world.kris_with_access(Some(owner), LootAccess::Group).await?;

    world.clock(APPEARS * 1_000 + 29_999)?;
    assert_eq!(pick_up(&mut squire, first).await?, REFUSED);
    send(&mut world.knight, PartyRequest { target: squire_index }.write()?).await;
    let invite = receive_code(&mut squire, 0x40).await;
    let PartyInvitation { inviter } = PartyInvitation::read(&invite)?.ok_or("expected the invitation")?;
    send(&mut squire, PartyAnswer { answer: 1, inviter }.write()?).await;
    receive_code(&mut squire, 0x42).await;

    assert_eq!(pick_up(&mut squire, first).await?[4..], KRIS);
    send(&mut squire, PartyLeave { slot: 1 }.write()?).await;
    receive_code(&mut squire, 0x43).await;
    assert_eq!(pick_up(&mut squire, second).await?, REFUSED);
    world.clock(APPEARS * 1_000 + 30_000)?;
    assert_eq!(pick_up(&mut squire, second).await?[4..], KRIS);
    assert_eq!(krises(&pool).await?, 2);
    drop(squire);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_write_that_fails_before_committing_leaves_no_item_and_the_drop_on_the_floor(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 0).await?;
    sqlx::raw_sql(
        "CREATE FUNCTION refuse_item() RETURNS trigger LANGUAGE plpgsql AS
           $$ BEGIN RAISE EXCEPTION 'no new items'; END $$;
         CREATE TRIGGER refuse_item BEFORE INSERT ON items FOR EACH ROW EXECUTE FUNCTION refuse_item();",
    )
    .execute(&pool)
    .await?;
    let loot = world.kris(None).await?;

    assert_eq!(world.pick_up(loot).await?, REFUSED);
    assert_eq!(krises(&pool).await?, 0);

    sqlx::query("DROP TRIGGER refuse_item ON items").execute(&pool).await?;
    assert_eq!(world.pick_up(loot).await?[3], 12);
    assert_eq!(krises(&pool).await?, 1);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_late_commit_keeps_the_drop_reserved_and_saves_one_item(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.database.acquire_seconds = 2.try_into()?;
    config.registry.renew_seconds = 1.try_into()?;
    let mut world = TestWorld::start_with(&pool, config, 0).await?;
    let mut other = world.second_player(&pool, 0).await?;
    slow_insert(&pool).await?;
    let loot = world.kris(None).await?;

    send(&mut world.knight, request(loot)?).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(pick_up(&mut other, loot).await?, REFUSED);
    tokio::time::timeout(Duration::from_secs(40), receive_code(&mut other, GONE)).await?;

    assert_eq!(krises(&pool).await?, 1);
    drop(other);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn zen_spent_meanwhile_refuses_the_pickup_and_keeps_the_pile(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 100).await?;
    let mut other = world.second_player(&pool, 0).await?;
    let pile = world.zen(10, 0, 30).await?;
    sqlx::query("UPDATE characters SET zen = 40 WHERE name = 'Knight'")
        .execute(&pool)
        .await?;

    send(&mut world.knight, request(pile)?).await;
    while tokio::time::timeout(WAIT, world.knight.next()).await??.is_some() {}
    assert_eq!(zen(&pool, "Knight").await?, 40);

    pick_up(&mut other, pile).await?;
    assert_eq!(zen(&pool, "Squire").await?, 10);
    drop(other);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_disconnect_during_a_pickup_saves_the_item_once_and_removes_the_drop(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 0).await?;
    let mut other = world.second_player(&pool, 0).await?;
    slow_insert(&pool).await?;
    let loot = world.kris(None).await?;
    receive_code(&mut other, 0x20).await;

    send(&mut world.knight, request(loot)?).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    drop(std::mem::replace(
        &mut world.knight,
        Wire::connect(world.address, true, None).await?,
    ));
    tokio::time::timeout(Duration::from_secs(40), receive_code(&mut other, GONE)).await?;

    assert_eq!(krises(&pool).await?, 1);
    drop(other);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_delayed_pickup_never_takes_what_later_uses_its_key(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.limits.ground_items_per_map = 1;
    let mut world = TestWorld::start_with(&pool, config, 0).await?;
    let asked = world.zen(10, 0, 30).await?;

    // Hold up the first write of the request, the save of pending wear.
    world.server.presence.wear_weapon_for_test().await;
    let mut lock = pool.begin().await?;
    let blocker: i32 = sqlx::query_scalar("SELECT pg_backend_pid() FROM characters WHERE name = 'Knight' FOR UPDATE")
        .fetch_one(&mut *lock)
        .await?;
    send(&mut world.knight, request(asked)?).await;
    super::reconcile::wait_for_session_lock(&pool, blocker).await;

    world.clock(APPEARS * 1_000 + 30_000)?;
    let later = LootDrop {
        map: MapNumber(0),
        cell: PILE,
        owner: None,
        access: LootAccess::Public,
        priority: Duration::ZERO,
        lifetime: Duration::from_secs(30),
        goods: LootGoods::Zen(NonZeroU32::new(100).ok_or("a pile holds something")?),
    };
    let replacement = world
        .simulation
        .handle
        .place_loot(later)
        .await
        .ok_or("the world stopped")?;
    lock.commit().await?;
    receive_code(&mut world.knight, PICK_UP).await;

    // The asked pile keeps the only key, so nothing else can appear under it.
    assert_eq!((zen(&pool, "Knight").await?, replacement.is_err()), (10, true));
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_pickup_is_refused_at_once_while_the_character_is_busy(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 0).await?;
    let pile = world.zen(10, 0, 30).await?;
    let (ready, held) = oneshot::channel();
    let (release, released) = oneshot::channel();
    let presence = world.server.presence.clone();
    let busy = tokio::spawn(async move { presence.pause_active_character_for_test(ready, released).await });
    held.await?;

    // A request left waiting would name a key that another pile may hold by the time it goes on.
    assert_eq!(world.pick_up(pile).await?, REFUSED);

    release.send(()).map_err(|()| "the character was let go early")?;
    busy.await?;
    world.pick_up(pile).await?;
    assert_eq!(zen(&pool, "Knight").await?, 10);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_late_pickup_is_shown_before_a_death_takes_the_item(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.database.acquire_seconds = std::num::NonZeroU64::MIN;
    let mut world = TestWorld::start_with(&pool, config, 0).await?;
    let loot = world.kris(None).await?;
    delay_inventory_commits(&pool).await?;
    let (lock, blocker) = hold_advisory_lock_seven(&pool).await?;
    send(&mut world.knight, request(loot)?).await;
    wait_for_a_second_waiter(&pool, blocker).await?;

    // Whatever still has to go through the session waits until the character is let go.
    let (ready, held) = oneshot::channel();
    let (release, released) = oneshot::channel();
    let presence = world.server.presence.clone();
    let busy = tokio::spawn(async move { presence.pause_active_character_for_test(ready, released).await });
    held.await?;
    lock.commit().await?;
    let shown = receive_code(&mut world.knight, PICK_UP).await;
    assert_eq!(shown.as_bytes()[..4], [0xc3, 11, 0x22, 12]);
    assert_eq!(shown.as_bytes()[4..], KRIS);
    release.send(()).map_err(|()| "the character was let go early")?;
    busy.await?;

    // The pickup may still be freeing the inventory, and a death asks again until it does.
    tokio::time::timeout(WAIT, async {
        while !world.server.presence.drop_death_item_for_test(MapNumber(0), PILE).await {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    let lost = receive_code(&mut world.knight, 0x28).await;
    assert_eq!(lost.as_bytes(), [0xc1, 5, 0x28, 12, 1]);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_pile_credited_without_a_receipt_is_not_paid_again(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.database.acquire_seconds = std::num::NonZeroU64::MIN;
    let mut world = TestWorld::start_with(&pool, config, 0).await?;
    let mut other = world.second_player(&pool, 0).await?;
    let pile = world.zen(10, 0, 30).await?;
    purge_the_zen_receipt_at_commit(&pool).await?;
    let (lock, blocker) = hold_advisory_lock_seven(&pool).await?;

    send(&mut world.knight, request(pile)?).await;
    wait_for_a_second_waiter(&pool, blocker).await?;
    lock.commit().await?;
    answered_or_closed(&mut world.knight).await?;
    let credited = zen(&pool, "Knight").await?;
    let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM applied_operations WHERE kind = 'inventory'")
        .fetch_one(&pool)
        .await?;
    sqlx::query("DROP TRIGGER purge_zen_receipt ON applied_operations")
        .execute(&pool)
        .await?;

    let second = pick_up(&mut other, pile).await?;
    let total = zen(&pool, "Knight").await? + zen(&pool, "Squire").await?;

    assert_eq!((credited, receipts, total, second), (10, 0, 10, REFUSED.to_vec()));
    drop(other);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_confirmed_credit_is_answered_though_its_receipt_is_gone(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 0).await?;
    let pile = world.zen(10, 0, 30).await?;
    purge_the_zen_receipt_at_commit(&pool).await?;

    let balance = world.pick_up(pile).await?;

    assert_eq!(balance, [0xc3, 9, 0x22, 0xfe, 0, 0, 0, 10, 0]);
    assert_eq!(world.pick_up(pile).await?, REFUSED);
    assert_eq!(zen(&pool, "Knight").await?, 10);
    world.stop().await;
    Ok(())
}

#[sqlx::test]
async fn a_pickup_by_a_deleted_character_leaves_the_pile_for_others(pool: PgPool) -> TestResult {
    let mut world = TestWorld::start(&pool, 0).await?;
    let mut other = world.second_player(&pool, 0).await?;
    let pile = world.zen(10, 0, 30).await?;
    sqlx::query("UPDATE characters SET deleted_at = now(), slot = NULL WHERE name = 'Knight'")
        .execute(&pool)
        .await?;

    send(&mut world.knight, request(pile)?).await;
    answered_or_closed(&mut world.knight).await?;

    assert_eq!(pick_up(&mut other, pile).await?[3], 0xfe);
    assert_eq!(zen(&pool, "Squire").await?, 10);
    drop(other);
    world.stop().await;
    Ok(())
}

/// The pickup commits once advisory lock 7 is free, with its receipt already gone.
async fn purge_the_zen_receipt_at_commit(pool: &PgPool) -> Result<(), sqlx::Error> {
    delay_inventory_commits(pool).await?;
    sqlx::raw_sql(
        "CREATE FUNCTION purge_zen_receipt() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN DELETE FROM applied_operations WHERE id = NEW.id; RETURN NEW; END $$;
         CREATE CONSTRAINT TRIGGER purge_zen_receipt AFTER INSERT ON applied_operations
             DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN (NEW.kind = 'inventory')
             EXECUTE FUNCTION purge_zen_receipt();",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Inventory writes commit only once advisory lock 7 is free.
async fn delay_inventory_commits(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(
        "CREATE FUNCTION delay_commit() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN PERFORM set_config('lock_timeout', '0', true); PERFORM pg_advisory_xact_lock(7);
                RETURN NEW; END $$;
         CREATE CONSTRAINT TRIGGER delay_commit AFTER INSERT ON applied_operations
             DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN (NEW.kind = 'inventory')
             EXECUTE FUNCTION delay_commit();",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// The first request is over once its player has an answer or has been cut off.
async fn answered_or_closed(client: &mut Wire) -> TestResult {
    tokio::time::timeout(WAIT, async {
        while let Ok(Some(packet)) = client.next().await {
            if packet.code() == PICK_UP {
                break;
            }
        }
    })
    .await?;
    Ok(())
}

// The item is written, but its commit answers long after the request.
async fn slow_insert(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(
        "CREATE FUNCTION slow_item() RETURNS trigger LANGUAGE plpgsql AS
           $$ BEGIN PERFORM pg_sleep(8); RETURN NULL; END $$;
         CREATE CONSTRAINT TRIGGER slow_item AFTER INSERT ON items DEFERRABLE INITIALLY DEFERRED
           FOR EACH ROW EXECUTE FUNCTION slow_item();",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Returns once a write is inside the commit that one of these triggers delays.
async fn wait_until_a_commit_sleeps(pool: &PgPool) -> TestResult {
    let sleeping = "SELECT EXISTS (
                        SELECT FROM pg_stat_activity WHERE datname = current_database() AND wait_event = 'PgSleep')";
    tokio::time::timeout(WAIT, async {
        while !sqlx::query_scalar::<_, bool>(sleeping).fetch_one(pool).await? {
            tokio::task::yield_now().await;
        }
        Ok::<(), sqlx::Error>(())
    })
    .await??;
    Ok(())
}

// The balance is written, but its commit answers long after the request.
async fn slow_balance(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(
        "CREATE FUNCTION slow_zen() RETURNS trigger LANGUAGE plpgsql AS
           $$ BEGIN PERFORM pg_sleep(8); RETURN NULL; END $$;
         CREATE CONSTRAINT TRIGGER slow_zen AFTER UPDATE OF zen ON characters DEFERRABLE INITIALLY DEFERRED
           FOR EACH ROW EXECUTE FUNCTION slow_zen();",
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// The knight's next balance after `from`.
async fn next_balance(pool: &PgPool, from: i64) -> TestResult<i64> {
    let changed = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let balance = zen(pool, "Knight").await?;
            if balance != from {
                return Ok::<_, sqlx::Error>(balance);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    });
    Ok(changed.await??)
}

/// How many times the removal of this drop is told during `span`.
async fn removals(client: &mut Wire, loot: PlacedLoot, span: Duration) -> usize {
    let end = tokio::time::Instant::now() + span;
    let key = loot.key.to_be_bytes();
    let mut told = 0;
    while let Ok(Ok(Some(packet))) = tokio::time::timeout_at(end, client.next()).await {
        if packet.code() == GONE {
            told += packet.as_bytes()[5..].chunks(2).filter(|pair| *pair == key).count();
        }
    }
    told
}

async fn zen(pool: &PgPool, name: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT zen FROM characters WHERE name = $1")
        .bind(name)
        .fetch_one(pool)
        .await
}

// Characters are born carrying other things; only the drops here are krises.
async fn krises(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM items WHERE definition = 'kris'")
        .fetch_one(pool)
        .await
}

fn request(loot: PlacedLoot) -> Result<Packet, protocol::PacketError> {
    Packet::encrypted_short(PICK_UP, &loot.key.to_be_bytes())
}

async fn pick_up(client: &mut Wire, loot: PlacedLoot) -> TestResult<Vec<u8>> {
    send(client, request(loot)?).await;
    Ok(receive_code(client, PICK_UP).await.as_bytes().to_vec())
}

/// A running world whose knight stands on the cell where the loot falls.
struct TestWorld {
    server: Server,
    simulation: Simulation,
    address: SocketAddr,
    knight: Wire,
    /// The last appearance the knight was told.
    appearance: Vec<u8>,
}

impl TestWorld {
    async fn start(pool: &PgPool, balance: i64) -> TestResult<Self> {
        Self::start_with(pool, example()?, balance).await
    }

    async fn start_carrying(pool: &PgPool, potions: i16) -> TestResult<Self> {
        Self::arrange(pool, example()?, 0, potions).await
    }

    async fn start_with(pool: &PgPool, config: Config, balance: i64) -> TestResult<Self> {
        Self::arrange(pool, config, balance, 0).await
    }

    async fn arrange(pool: &PgPool, mut config: Config, balance: i64, potions: i16) -> TestResult<Self> {
        config.world.max_players = 2.try_into()?;
        let registry = watch::channel(Presence {
            player_count: 0,
            is_accepting_players: true,
        })
        .0;
        let (server, simulation, address, _) = start_with_admission(pool.clone(), 65_536, config, registry).await?;
        let mut knight = login(address, "Player", 1).await;
        create(&mut knight, pool, "Knight", balance).await?;
        sqlx::query(
            "INSERT INTO items (character_id, location, slot, definition, level, durability)
             SELECT id, 'inventory', cell, 'small_healing_potion', 0, 1
             FROM characters, generate_series(0, $1::int - 1) AS cell WHERE name = 'Knight'",
        )
        .bind(potions)
        .execute(pool)
        .await?;
        select_knight(&mut knight).await?;
        Ok(Self {
            server,
            simulation,
            address,
            knight,
            appearance: Vec::new(),
        })
    }

    async fn second_player(&mut self, pool: &PgPool, balance: i64) -> TestResult<Wire> {
        let mut squire = login(self.address, "Other", 1).await;
        create(&mut squire, pool, "Squire", balance).await?;
        send(&mut squire, Packet::short(0xf3, b"\x03Squire\0\0\0\0")?).await;
        assert_eq!(&receive(&mut squire).await.as_bytes()[2..4], &[0xf3, 3]);
        Ok(squire)
    }

    async fn reconnect(&mut self) -> TestResult {
        let replacement = Wire::connect(self.address, true, None).await?;
        drop(std::mem::replace(&mut self.knight, replacement));
        self.knight = login(self.address, "Player", 1).await;
        select_knight(&mut self.knight).await?;
        Ok(())
    }

    async fn player(&self, name: &str) -> TestResult<PlayerId> {
        let found = self.server.presence.trade_connection_for_test(name).await;
        Ok(found.ok_or("expected the character in the world")?.0)
    }

    fn clock(&self, milliseconds: u64) -> TestResult {
        let now = Duration::from_millis(milliseconds);
        self.simulation.handle.send(ToWorld::Time(now))?;
        Ok(())
    }

    async fn zen(&mut self, amount: u32, priority: u64, lifetime: u64) -> TestResult<PlacedLoot> {
        let goods = LootGoods::Zen(NonZeroU32::new(amount).ok_or("a pile holds something")?);
        self.place(None, goods, LootAccess::Public, (priority, lifetime)).await
    }

    async fn kris(&mut self, owner: Option<PlayerId>) -> TestResult<PlacedLoot> {
        self.kris_with_access(owner, LootAccess::Individual).await
    }

    async fn kris_with_access(&mut self, owner: Option<PlayerId>, access: LootAccess) -> TestResult<PlacedLoot> {
        let item = ItemInstance {
            definition: ItemKey("kris".to_owned()),
            level: 0,
            durability: 20,
            options: [(OptionKind::Luck, 1)].into(),
        };
        let goods = LootGoods::Item {
            instance: item,
            bytes: KRIS,
        };
        self.place(owner, goods, access, (30, 60)).await
    }

    /// Puts the clock at the instant of appearance and waits until the knight sees the drop.
    async fn place(
        &mut self,
        owner: Option<PlayerId>,
        goods: LootGoods,
        access: LootAccess,
        (priority, lifetime): (u64, u64),
    ) -> TestResult<PlacedLoot> {
        self.clock(APPEARS * 1_000)?;
        let drop = LootDrop {
            map: MapNumber(0),
            cell: PILE,
            owner,
            access,
            priority: Duration::from_secs(priority),
            lifetime: Duration::from_secs(lifetime),
            goods,
        };
        let placed = self
            .simulation
            .handle
            .place_loot(drop)
            .await
            .ok_or("the world stopped")??;
        self.appearance = receive_code(&mut self.knight, 0x20).await.as_bytes().to_vec();
        Ok(placed)
    }

    /// The seven bytes of the last drop the knight saw appear.
    fn drawn(&self) -> &[u8] {
        &self.appearance[self.appearance.len() - 7..]
    }

    /// Nothing is told before `deadline`, and one removal at it.
    async fn expires_exactly_at(&mut self, loot: PlacedLoot, deadline: u64) -> TestResult {
        let before = removals(&mut self.knight, loot, Duration::from_millis(500)).await;
        self.clock(deadline)?;
        let after = removals(&mut self.knight, loot, Duration::from_secs(1)).await;
        assert_eq!((before, after), (0, 1));
        assert_eq!(self.pick_up(loot).await?, REFUSED);
        Ok(())
    }

    async fn pick_up(&mut self, loot: PlacedLoot) -> TestResult<Vec<u8>> {
        pick_up(&mut self.knight, loot).await
    }

    async fn stop(self) {
        drop(self.knight);
        self.server.stop(WAIT).await;
        assert!(self.simulation.stop().await);
    }
}

async fn create(client: &mut Wire, pool: &PgPool, name: &str, balance: i64) -> TestResult {
    let mut request = vec![1];
    request.extend_from_slice(name.as_bytes());
    request.resize(11, 0);
    request.push(0x10);
    send(client, Packet::short(0xf3, &request)?).await;
    assert_eq!(&receive(client).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET position_x = 147, position_y = 145, zen = $2 WHERE name = $1")
        .bind(name)
        .bind(balance)
        .execute(pool)
        .await?;
    Ok(())
}

#[sqlx::test]
async fn a_pvp_kill_saves_reputation_for_the_killer_observer_and_next_entry(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.world.pvp = true;
    let (server, simulation, address) = reputation_world(pool.clone(), config).await?;
    let (mut knight, mut squire, target) = reputation_pair(address, &pool, 110, 1).await?;
    let ledger = server.presence.reputation_for_test("Knight").await;
    let mut held = pool.begin().await?;
    sqlx::query("SELECT id FROM characters WHERE name = 'Knight' FOR UPDATE")
        .execute(&mut *held)
        .await?;
    send(&mut knight, Packet::short(0xd7, &[target[0], target[1], 0x78, 3])?).await;
    assert_eq!(&receive_code(&mut knight, 0x17).await.as_bytes()[3..], &target);
    super::death_receipts::wait_for_blocked_query(&pool, "UPDATE characters%SET reputation%").await?;
    reputation_world_barrier(&simulation.handle).await?;
    assert_eq!(count_rank_notices(&server, &mut knight, "Knight").await?, 0);
    assert_eq!(count_rank_notices(&server, &mut squire, "Squire").await?, 0);
    assert_eq!(stored_reputation(&pool, "Knight").await?, ("commoner".into(), 0, 0));
    held.commit().await?;
    let notice = reputation_notice(&mut knight).await?;
    assert_eq!(notice.rank, 4);
    assert_eq!(reputation_notice(&mut squire).await?, notice);
    drop(ledger.writing.lock().await);
    reputation_world_barrier(&simulation.handle).await?;
    assert_eq!(count_rank_notices(&server, &mut knight, "Knight").await?, 0);
    assert_eq!(count_rank_notices(&server, &mut squire, "Squire").await?, 0);
    assert_eq!(stored_reputation(&pool, "Knight").await?, ("warned".into(), 1, 0));

    super::reentry::back_to_the_selection(&mut squire).await?;
    sqlx::query("UPDATE characters SET position_x = 178, position_y = 116 WHERE name = 'Squire'")
        .execute(&pool)
        .await?;
    send(&mut squire, Packet::short(0xf3, b"\x03Squire\0\0\0\0")?).await;
    let appearance = receive_code(&mut squire, 0x12).await;
    assert_eq!(appearance.as_bytes()[45] & 0xf, 4);
    super::reentry::back_to_the_selection(&mut knight).await?;
    assert_eq!(select_knight(&mut knight).await?[0].as_bytes()[44], 4);

    drop((knight, squire));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn reputation_world(pool: PgPool, config: Config) -> TestResult<(Server, Simulation, SocketAddr)> {
    let registry = watch::channel(Presence {
        player_count: 0,
        is_accepting_players: true,
    })
    .0;
    let (server, simulation, address, _) = start_arranged(pool, 65_536, config, registry, |world| {
        world.spawns.clear();
    })
    .await?;
    Ok((server, simulation, address))
}

async fn reputation_pair(
    address: SocketAddr,
    pool: &PgPool,
    knight_life: i32,
    squire_life: i32,
) -> TestResult<(Wire, Wire, [u8; 2])> {
    let (mut knight, mut squire) = prepare_reputation_pair(address, pool, knight_life, squire_life).await?;
    let target = enter_reputation_pair(&mut knight, &mut squire).await?;
    Ok((knight, squire, target))
}

async fn prepare_reputation_pair(
    address: SocketAddr,
    pool: &PgPool,
    knight_life: i32,
    squire_life: i32,
) -> TestResult<(Wire, Wire)> {
    let mut knight = login(address, "Player", 1).await;
    let mut squire = login(address, "Other", 1).await;
    create(&mut knight, pool, "Knight", 1000).await?;
    create(&mut squire, pool, "Squire", 1000).await?;
    sqlx::query("UPDATE characters SET level = 6, agility = 0, current_health = CASE WHEN name = 'Knight' THEN $1 ELSE $2 END, position_x = 178, position_y = 116")
        .bind(knight_life).bind(squire_life).execute(pool).await?;
    Ok((knight, squire))
}

async fn enter_reputation_pair(knight: &mut Wire, squire: &mut Wire) -> TestResult<[u8; 2]> {
    select_knight(knight).await?;
    send(squire, Packet::short(0xf3, b"\x03Squire\0\0\0\0")?).await;
    assert_eq!(&receive(squire).await.as_bytes()[2..4], &[0xf3, 3]);
    let player = receive_code(knight, 0x12).await;
    Ok([player.as_bytes()[5] & 0x7f, player.as_bytes()[6]])
}

async fn reputation_notice(
    client: &mut Wire,
) -> TestResult<protocol::profiles::custom_1_02_09::game::ReputationChanged> {
    use protocol::profiles::custom_1_02_09::game::ReputationChanged;
    Ok(tokio::time::timeout(WAIT, async {
        loop {
            let packet = receive_code(client, 0xf3).await;
            if let Some(notice) = ReputationChanged::read(&packet)? {
                return Ok::<_, protocol::profiles::ReadError>(notice);
            }
        }
    })
    .await??)
}

async fn stored_reputation(pool: &PgPool, character: &str) -> TestResult<(String, i32, i32)> {
    Ok(
        sqlx::query_as("SELECT reputation, murder_count, reputation_progress FROM characters WHERE name = $1")
            .bind(character)
            .fetch_one(pool)
            .await?,
    )
}

#[sqlx::test]
async fn retaliation_does_not_count_in_the_bundled_profile(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.world.pvp = true;
    test_reputation_after_returned_blow(pool, config, "commoner", 0).await
}

#[sqlx::test]
async fn a_profile_without_self_defense_counts_the_same_returned_blow(pool: PgPool) -> TestResult {
    let generation = GenerationCopy::of_the_packaged("reputation-without-self-defense")?;
    let profile = generation.0.join("profiles/repack-1.02i.toml");
    let raw = std::fs::read_to_string(&profile)?;
    let (before, remainder) = raw.split_once("[versus.self_defense]").ok_or("self-defense profile")?;
    let (_, after) = remainder.split_once("\n[").ok_or("next profile section")?;
    std::fs::write(profile, format!("{before}[{after}"))?;
    let mut config = example()?;
    config.world.pvp = true;
    config.world.generation = generation.0.clone();
    test_reputation_after_returned_blow(pool, config, "warned", 1).await
}

async fn test_reputation_after_returned_blow(pool: PgPool, config: Config, rank: &str, count: i32) -> TestResult {
    let (server, simulation, address) = reputation_world(pool.clone(), config).await?;
    let (mut knight, mut squire, target) = reputation_pair(address, &pool, 1, 110).await?;
    exchange_reputation_blows(&mut knight, &mut squire, target).await?;
    super::reentry::back_to_the_selection(&mut squire).await?;
    assert_eq!(stored_reputation(&pool, "Squire").await?, (rank.into(), count, 0));
    drop((knight, squire));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn exchange_reputation_blows(knight: &mut Wire, squire: &mut Wire, target: [u8; 2]) -> TestResult {
    let view = receive_code(squire, 0x12).await;
    let knight_key = [view.as_bytes()[5] & 0x7f, view.as_bytes()[6]];
    send(knight, Packet::short(0xd7, &[target[0], target[1], 0x78, 3])?).await;
    let damage = receive_code(knight, 0xd7).await;
    assert_ne!(&damage.as_bytes()[5..7], &[0, 0]);
    send(squire, Packet::short(0xd7, &[knight_key[0], knight_key[1], 0x78, 3])?).await;
    assert_eq!(&receive_code(squire, 0x17).await.as_bytes()[3..], &knight_key);
    Ok(())
}

async fn reputation_world_barrier(world: &crate::world_thread::WorldHandle) -> TestResult {
    let (reached, waiting) = oneshot::channel();
    let (resume, paused) = std::sync::mpsc::channel();
    world.send(ToWorld::Pause {
        reached,
        resume: paused,
    })?;
    tokio::time::timeout(WAIT, waiting).await??;
    resume.send(())?;
    Ok(())
}

async fn count_rank_notices(server: &Server, wire: &mut Wire, name: &str) -> TestResult<usize> {
    use protocol::profiles::custom_1_02_09::game::ReputationChanged;
    let (_, _, outbox) = server
        .presence
        .trade_connection_for_test(name)
        .await
        .ok_or("player still attached")?;
    outbox.push(Packet::short(0xfb, &[0x61])?)?;
    let mut count = 0;
    loop {
        let packet = receive(wire).await;
        if packet.code() == 0xfb && packet.body() == [0x61] {
            return Ok(count);
        }
        count += usize::from(ReputationChanged::read(&packet)?.is_some());
    }
}

#[sqlx::test]
async fn reputation_saves_a_murder_within_the_same_rank_without_a_notice(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.world.pvp = true;
    let (server, simulation, address) = reputation_world(pool.clone(), config).await?;
    let (mut knight, mut squire) = prepare_reputation_pair(address, &pool, 110, 1).await?;
    sqlx::query("UPDATE characters SET reputation = 'murderer', murder_count = 3 WHERE name = 'Knight'")
        .execute(&pool)
        .await?;
    let target = enter_reputation_pair(&mut knight, &mut squire).await?;
    let ledger = server.presence.reputation_for_test("Knight").await;
    kill_reputation_target(&mut knight, target).await?;
    wait_for_murder_count(&pool, 4).await?;
    drop(ledger.writing.lock().await);
    reputation_world_barrier(&simulation.handle).await?;
    assert_eq!(count_rank_notices(&server, &mut knight, "Knight").await?, 0);
    assert_eq!(count_rank_notices(&server, &mut squire, "Squire").await?, 0);
    drop((knight, squire));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn kill_reputation_target(knight: &mut Wire, target: [u8; 2]) -> TestResult {
    send(knight, Packet::short(0xd7, &[target[0], target[1], 0x78, 3])?).await;
    assert_eq!(&receive_code(knight, 0x17).await.as_bytes()[3..], &target);
    Ok(())
}

async fn wait_for_murder_count(pool: &PgPool, count: i32) -> TestResult {
    tokio::time::timeout(WAIT, async {
        while stored_reputation(pool, "Knight").await?.1 != count {
            tokio::task::yield_now().await;
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })
    .await??;
    Ok(())
}

#[sqlx::test]
async fn reputation_pending_under_a_revoked_token_does_not_hold_world_exit(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.world.pvp = true;
    let (server, simulation, address) = reputation_world(pool.clone(), config).await?;
    let (mut knight, mut squire, target) = reputation_pair(address, &pool, 110, 1).await?;
    let mut held = pool.begin().await?;
    sqlx::query("SELECT token FROM account_sessions WHERE character_id = (SELECT id FROM characters WHERE name = 'Knight') FOR UPDATE")
        .execute(&mut *held).await?;
    kill_reputation_target(&mut knight, target).await?;
    sqlx::query("UPDATE account_sessions SET token = gen_random_uuid() WHERE character_id = (SELECT id FROM characters WHERE name = 'Knight')")
        .execute(&mut *held).await?;
    held.commit().await?;
    send(&mut knight, Packet::encrypted_short(0xf1, &[2, 1])?).await;
    wait_for_knight_to_leave(&simulation).await?;
    assert_eq!(count_rank_notices(&server, &mut squire, "Squire").await?, 0);
    assert_eq!(stored_reputation(&pool, "Knight").await?, ("commoner".into(), 0, 0));

    drop((knight, squire));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn wait_for_knight_to_leave(simulation: &Simulation) -> TestResult {
    tokio::time::timeout(WAIT, async {
        while simulation.handle.players().iter().any(|name| name == "Knight") {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    Ok(())
}

#[sqlx::test]
async fn reputation_checkpoint_conflict_preserves_storage_and_allows_selection(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.world.pvp = true;
    let (server, simulation, address) = reputation_world(pool.clone(), config).await?;
    let (mut knight, mut squire, target) = reputation_pair(address, &pool, 110, 1).await?;
    let ledger = server.presence.reputation_for_test("Knight").await;
    let mut held = pool.begin().await?;
    sqlx::query(
        "UPDATE characters SET reputation = 'outlaw', murder_count = 2, reputation_progress = 42 WHERE name = 'Knight'",
    )
    .execute(&mut *held)
    .await?;
    kill_reputation_target(&mut knight, target).await?;
    super::death_receipts::wait_for_blocked_query(&pool, "UPDATE characters%SET reputation%").await?;
    held.commit().await?;
    drop(ledger.writing.lock().await);
    ledger.killed(game::Reputation::Commoner, 50);
    assert_eq!(ledger.next(), None);
    assert_eq!(ledger.confirmed().rank, game::Reputation::Hero);
    assert_eq!(stored_reputation(&pool, "Knight").await?, ("outlaw".into(), 2, 42));
    super::reentry::back_to_the_selection(&mut knight).await?;
    assert_eq!(stored_reputation(&pool, "Knight").await?, ("outlaw".into(), 2, 42));
    assert_eq!(count_rank_notices(&server, &mut squire, "Squire").await?, 0);
    assert_eq!(select_knight(&mut knight).await?[0].as_bytes()[44], 5);
    let fresh = server.presence.reputation_for_test("Knight").await;
    fresh.killed(game::Reputation::Commoner, 50);
    assert_eq!(reputation_notice(&mut knight).await?.rank, 6);
    assert_eq!(stored_reputation(&pool, "Knight").await?, ("murderer".into(), 3, 0));
    drop((knight, squire));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn reputation_stale_exit_waits_for_the_in_flight_write_and_stops_the_next(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.world.pvp = true;
    let (server, simulation, address) = reputation_world(pool.clone(), config).await?;
    let (mut knight, squire, target) = reputation_pair(address, &pool, 110, 1).await?;
    let ledger = server.presence.reputation_for_test("Knight").await;
    let mut held = pool.begin().await?;
    sqlx::query("SELECT id FROM characters WHERE name = 'Knight' FOR UPDATE")
        .execute(&mut *held)
        .await?;
    kill_reputation_target(&mut knight, target).await?;
    super::death_receipts::wait_for_blocked_query(&pool, "UPDATE characters%SET reputation%").await?;
    ledger.killed(game::Reputation::Commoner, 50);
    server.presence.stale_reputation_stay_for_test("Knight").await;
    drop(knight);
    tokio::time::timeout(WAIT, ledger.retiring.notified()).await?;
    reputation_world_barrier(&simulation.handle).await?;
    assert!(simulation.handle.players().iter().any(|name| name == "Knight"));
    let selected: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM account_sessions JOIN characters ON characters.id = character_id WHERE name = 'Knight')",
    ).fetch_one(&pool).await?;
    assert!(selected);
    held.commit().await?;
    wait_for_knight_to_leave(&simulation).await?;
    assert_eq!(stored_reputation(&pool, "Knight").await?, ("warned".into(), 1, 0));
    drop(squire);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn reputation_reentry_precedes_two_queued_confirmations(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.world.pvp = true;
    let (server, simulation, address) = reputation_world(pool.clone(), config).await?;
    let (knight, mut squire, _) = reputation_pair(address, &pool, 110, 110).await?;
    let retained = server.presence.trade_connection_for_test("Knight").await.unwrap();
    let ledger = server.presence.reputation_for_test("Knight").await;
    let mut returned = login(address, "Player", 1).await;
    let world = &simulation.handle;
    let (reached, waiting) = tokio::sync::oneshot::channel();
    let (resume, paused) = std::sync::mpsc::channel();
    world.send(ToWorld::Pause {
        reached,
        resume: paused,
    })?;
    tokio::time::timeout(WAIT, waiting).await??;
    let before = world.enqueued_returns();
    send(&mut returned, Packet::short(0xf3, b"\x03Knight\0\0\0\0")?).await;
    tokio::time::timeout(WAIT, async {
        while world.enqueued_returns() == before {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    let (player, _, _) = retained;
    for (rank, murders) in [(game::Reputation::Warned, 1), (game::Reputation::Outlaw, 2)] {
        ledger.killed(game::Reputation::Commoner, 50);
        ledger.confirm(
            storage::StoredReputation {
                rank: rank.stored_name().into(),
                murders,
                progress: 0,
            },
            game::ReputationState {
                rank,
                murders,
                progress: 0,
            },
        );
        world.send(ToWorld::ReputationConfirmed { player, rank })?;
    }
    resume.send(())?;
    assert_eq!(receive_code(&mut returned, 0xf3).await.as_bytes()[44], 2);
    let (_, connection_key, _) = server.presence.trade_connection_for_test("Knight").await.unwrap();
    assert_ne!(connection_key, retained.1);
    for rank in [4, 5] {
        let own = reputation_notice(&mut returned).await?;
        let observed = reputation_notice(&mut squire).await?;
        assert_eq!((own.key, own.rank), (connection_key, rank));
        assert_eq!((observed.key, observed.rank), (retained.1, rank));
    }
    reputation_world_barrier(world).await?;
    assert_eq!(count_rank_notices(&server, &mut returned, "Knight").await?, 0);
    assert_eq!(count_rank_notices(&server, &mut squire, "Squire").await?, 0);
    drop((knight, returned, squire));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn reputation_periodic_retirement_waits_and_publishes_before_disappearance(pool: PgPool) -> TestResult {
    let (server, simulation, address) = reputation_test_world(&pool).await?;
    let (mut knight, mut squire, target) = reputation_pair(address, &pool, 110, 1).await?;
    let ledger = server.presence.reputation_for_test("Knight").await;
    let mut held = pool.begin().await?;
    sqlx::query("SELECT id FROM characters WHERE name = 'Knight' FOR UPDATE")
        .execute(&mut *held)
        .await?;
    kill_reputation_target(&mut knight, target).await?;
    super::death_receipts::wait_for_blocked_query(&pool, "UPDATE characters%SET reputation%").await?;
    ledger.killed(game::Reputation::Commoner, 50);
    let presence = server.presence.clone();
    let retiring = tokio::spawn(async move { presence.periodic_reputation_for_test("Knight").await });
    tokio::time::timeout(WAIT, ledger.retiring.notified()).await?;
    reputation_world_barrier(&simulation.handle).await?;
    assert!(simulation.handle.players().iter().any(|name| name == "Knight"));
    assert!(!retiring.is_finished());
    held.commit().await?;
    assert!(retiring.await??);
    assert_eq!(ranks_before_disappearance(&mut squire).await?, vec![4]);
    assert_eq!(stored_reputation(&pool, "Knight").await?, ("warned".into(), 1, 0));
    stop_reputation_world(server, simulation, (knight, squire)).await;
    Ok(())
}

#[sqlx::test]
async fn reputation_retirement_publishes_an_uncertain_commit_once(pool: PgPool) -> TestResult {
    check_uncertain_retirement(pool, UncertainCheckpoint::Committed, &[4]).await
}

#[sqlx::test]
async fn reputation_retirement_preserves_a_different_checkpoint_without_a_notice(pool: PgPool) -> TestResult {
    check_uncertain_retirement(pool, UncertainCheckpoint::Different, &[]).await
}

#[sqlx::test]
async fn reputation_retirement_with_a_replaced_token_sends_no_notice(pool: PgPool) -> TestResult {
    check_uncertain_retirement(pool, UncertainCheckpoint::Replaced, &[]).await
}

#[derive(Clone, Copy)]
enum UncertainCheckpoint {
    Committed,
    Different,
    Replaced,
}

async fn check_uncertain_retirement(pool: PgPool, case: UncertainCheckpoint, expected: &[u8]) -> TestResult {
    let (server, simulation, address) = reputation_test_world(&pool).await?;
    let (knight, mut squire, _) = reputation_pair(address, &pool, 110, 110).await?;
    let checkpoint = retire_uncertain_checkpoint(&pool, &server, case).await?;
    assert_retirement_packets(&server, &simulation.handle, &mut squire, expected).await?;
    assert_eq!(stored_reputation(&pool, "Knight").await?, checkpoint);
    stop_reputation_world(server, simulation, (knight, squire)).await;
    Ok(())
}

async fn assert_retirement_packets(
    server: &Server,
    world: &crate::world_thread::WorldHandle,
    observer: &mut Wire,
    expected: &[u8],
) -> TestResult {
    assert_eq!(ranks_before_disappearance(observer).await?, expected);
    reputation_world_barrier(world).await?;
    assert_eq!(count_rank_notices(server, observer, "Squire").await?, 0);
    Ok(())
}

async fn retire_uncertain_checkpoint(
    pool: &PgPool,
    server: &Server,
    case: UncertainCheckpoint,
) -> TestResult<(String, i32, i32)> {
    let ledger = server.presence.reputation_for_test("Knight").await;
    let mut writing = ledger.writing.lock().await;
    ledger.killed(game::Reputation::Commoner, 50);
    writing.uncertain = Some(storage::StoredReputation {
        rank: "warned".into(),
        murders: 1,
        progress: 0,
    });
    let checkpoint = store_uncertain_reputation(pool, case).await?;
    let retiring = start_reputation_reconciliation(server).await;
    tokio::time::timeout(WAIT, ledger.retiring.notified()).await?;
    drop(writing);
    retiring.await??;
    Ok(checkpoint)
}

async fn store_uncertain_reputation(pool: &PgPool, case: UncertainCheckpoint) -> TestResult<(String, i32, i32)> {
    let (rank, murders) = match case {
        UncertainCheckpoint::Committed | UncertainCheckpoint::Replaced => ("warned", 1),
        UncertainCheckpoint::Different => ("outlaw", 2),
    };
    sqlx::query(
        "UPDATE characters SET reputation = $1, murder_count = $2, reputation_progress = 0 WHERE name = 'Knight'",
    )
    .bind(rank)
    .bind(murders)
    .execute(pool)
    .await?;
    if matches!(case, UncertainCheckpoint::Replaced) {
        sqlx::query("UPDATE account_sessions SET token = gen_random_uuid() WHERE character_id = (SELECT id FROM characters WHERE name = 'Knight')")
            .execute(pool).await?;
    }
    Ok((rank.into(), murders, 0))
}

async fn start_reputation_reconciliation(
    server: &Server,
) -> tokio::task::JoinHandle<Result<(), tokio::time::error::Elapsed>> {
    server.presence.stale_reputation_stay_for_test("Knight").await;
    let presence = server.presence.clone();
    tokio::spawn(async move {
        tokio::time::timeout(WAIT, async {
            while !presence.reconcile_positions().await {
                tokio::task::yield_now().await;
            }
        })
        .await
    })
}

async fn ranks_before_disappearance(wire: &mut Wire) -> TestResult<Vec<u8>> {
    use protocol::profiles::custom_1_02_09::game::ReputationChanged;
    let mut ranks = Vec::new();
    loop {
        let packet = receive(wire).await;
        if packet.code() == 0x14 {
            return Ok(ranks);
        }
        if let Some(notice) = ReputationChanged::read(&packet)? {
            ranks.push(notice.rank);
        }
    }
}

async fn reputation_test_world(pool: &PgPool) -> TestResult<(Server, Simulation, SocketAddr)> {
    let mut config = example()?;
    config.world.pvp = true;
    config.presence.save_interval_seconds = NonZeroU32::MAX;
    reputation_world(pool.clone(), config).await
}

async fn stop_reputation_world(server: Server, simulation: Simulation, wires: (Wire, Wire)) {
    drop(wires);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn reputation_retirement_recovers_a_commit_after_the_old_token_refuses_the_retry(pool: PgPool) -> TestResult {
    check_late_reputation_rejection(
        pool,
        Some(storage::StoredReputation {
            rank: "warned".into(),
            murders: 1,
            progress: 0,
        }),
        &[4],
    )
    .await
}

#[sqlx::test]
async fn reputation_retirement_does_not_recover_a_first_definitive_rejection(pool: PgPool) -> TestResult {
    check_late_reputation_rejection(pool, None, &[]).await
}

async fn check_late_reputation_rejection(
    pool: PgPool,
    uncertain: Option<storage::StoredReputation>,
    expected: &[u8],
) -> TestResult {
    let (server, simulation, address) = reputation_test_world(&pool).await?;
    let (knight, mut squire, _) = reputation_pair(address, &pool, 110, 110).await?;
    let returned = replace_reputation_token(&pool, &server, address, uncertain).await?;
    assert_retirement_packets(&server, &simulation.handle, &mut squire, expected).await?;
    assert_eq!(stored_reputation(&pool, "Knight").await?, ("warned".into(), 1, 0));
    drop(returned);
    stop_reputation_world(server, simulation, (knight, squire)).await;
    Ok(())
}

async fn replace_reputation_token(
    pool: &PgPool,
    server: &Server,
    address: SocketAddr,
    uncertain: Option<storage::StoredReputation>,
) -> TestResult<Wire> {
    let overdue = server.presence.delayed_reputation_save_for_test("Knight").await;
    let ledger = server.presence.reputation_for_test("Knight").await;
    assert!(ledger.queue_kill_for_test(game::Reputation::Commoner, 50));
    ledger.writing.lock().await.uncertain = uncertain;
    store_uncertain_reputation(pool, UncertainCheckpoint::Committed).await?;
    let returned = login(address, "Player", 1).await;
    assert!(std::sync::Arc::ptr_eq(
        &ledger,
        &server.presence.reputation_for_test("Knight").await
    ));
    retire_after_old_token_refusal(server, &ledger, overdue).await?;
    Ok(returned)
}

async fn retire_after_old_token_refusal(
    server: &Server,
    ledger: &crate::reputation::ReputationLedger,
    overdue: impl Future<Output = Result<bool, storage::StorageError>>,
) -> TestResult {
    assert!(!overdue.await?);
    assert_eq!(ledger.confirmed().rank, game::Reputation::Hero);
    start_reputation_reconciliation(server).await.await??;
    Ok(())
}

#[sqlx::test]
async fn reputation_stale_final_exit_accounts_for_pending_death_without_charging(pool: PgPool) -> TestResult {
    let (server, simulation, address) = reputation_test_world(&pool).await?;
    let (knight, squire, _) = reputation_pair(address, &pool, 110, 110).await?;
    exit_with_stale_reputation_and_debt(&server).await?;
    assert_eq!(stored_reputation(&pool, "Knight").await?, ("commoner".into(), 0, 0));
    let selected: i64 = sqlx::query_scalar(
        "SELECT zen FROM characters JOIN account_sessions AS sessions ON sessions.character_id = characters.id WHERE name = 'Knight'",
    ).fetch_one(&pool).await?;
    assert_eq!(selected, 1000);
    stop_reputation_world(server, simulation, (knight, squire)).await;
    Ok(())
}

async fn exit_with_stale_reputation_and_debt(server: &Server) -> TestResult {
    let ledger = server.presence.reputation_for_test("Knight").await;
    let (stopped, debt) = server.presence.reputation_exit_debt_for_test("Knight").await;
    let writing = ledger.writing.lock().await;
    assert!(ledger.queue_kill_for_test(game::Reputation::Commoner, 50));
    let saved = tokio::spawn(server.presence.final_reputation_save_for_test("Knight").await);
    mark_stale_and_queue_exit_death(server, &stopped, &debt).await?;
    drop(writing);
    let saved = saved.await??;
    assert!(!saved);
    assert!(debt.zen_abandoned());
    Ok(())
}

async fn mark_stale_and_queue_exit_death(
    server: &Server,
    stopped: &tokio_util::sync::CancellationToken,
    debt: &crate::death::DeathInbox,
) -> TestResult {
    tokio::time::timeout(WAIT, stopped.cancelled()).await?;
    server.presence.stale_reputation_stay_for_test("Knight").await;
    debt.push(crate::death::DeathFacts {
        serial: u64::MAX,
        cause: crate::death::DeathCause::Monster,
        rank_at_death: Some(game::Reputation::Hero),
        map: MapNumber(0),
        cell: Cell { x: 178, y: 116 },
        save: None,
        level: 10,
        item: None,
    });
    assert!(debt.owes_zen());
    Ok(())
}

#[sqlx::test]
async fn reputation_explicit_exit_defers_confirmation_after_the_token_rotates(pool: PgPool) -> TestResult {
    check_explicit_exit_during_takeover(pool, RetirementOrder::RotationFirst).await
}

#[sqlx::test]
async fn reputation_explicit_exit_confirms_once_before_the_token_rotates(pool: PgPool) -> TestResult {
    check_explicit_exit_during_takeover(pool, RetirementOrder::RetirementFirst).await
}

#[derive(Clone, Copy)]
enum RetirementOrder {
    RotationFirst,
    RetirementFirst,
}

async fn check_explicit_exit_during_takeover(pool: PgPool, order: RetirementOrder) -> TestResult {
    let (server, simulation, address) = reputation_test_world(&pool).await?;
    let (knight, mut squire, _) = reputation_pair(address, &pool, 110, 110).await?;
    let returned = overlap_reputation_exit(&pool, &server, address, order).await?;
    assert_retirement_packets(&server, &simulation.handle, &mut squire, &[4]).await?;
    assert_eq!(stored_reputation(&pool, "Knight").await?, ("warned".into(), 1, 0));
    drop(returned);
    stop_reputation_world(server, simulation, (knight, squire)).await;
    Ok(())
}

async fn overlap_reputation_exit(
    pool: &PgPool,
    server: &Server,
    address: SocketAddr,
    order: RetirementOrder,
) -> TestResult<Wire> {
    let ledger = server.presence.reputation_for_test("Knight").await;
    stage_exit_reputation(pool, &ledger).await?;
    let exit = server.presence.explicit_reputation_exit_for_test("Knight").await;
    server.presence.stale_reputation_stay_for_test("Knight").await;
    let (original, login, release) = pause_reputation_takeover(pool, server, address).await?;
    let writing = ledger.writing.lock().await;
    let leaving = start_overlapping_exit(exit, &ledger).await?;
    finish_exit_overlap(pool, original, order, (writing, leaving), release).await?;
    Ok(login.await?)
}

async fn start_overlapping_exit(
    exit: crate::presence::PresenceSession,
    ledger: &crate::reputation::ReputationLedger,
) -> TestResult<tokio::task::JoinHandle<Result<bool, storage::StorageError>>> {
    let response = Packet::short(0xf1, &[2, 1])?;
    let leaving = tokio::spawn(async move { exit.leave_world(response, true).await });
    tokio::time::timeout(WAIT, ledger.retiring.notified()).await?;
    Ok(leaving)
}

async fn pause_reputation_takeover(
    pool: &PgPool,
    server: &Server,
    address: SocketAddr,
) -> TestResult<(sqlx::types::Uuid, tokio::task::JoinHandle<Wire>, oneshot::Sender<()>)> {
    let original = knight_token(pool).await?;
    let (reached, release) = server.presence.pause_takeover_for_test().await;
    let login = tokio::spawn(login(address, "Player", 1));
    tokio::time::timeout(WAIT, reached).await??;
    Ok((original, login, release))
}

async fn finish_exit_overlap(
    pool: &PgPool,
    original: sqlx::types::Uuid,
    order: RetirementOrder,
    (writing, leaving): (
        tokio::sync::MutexGuard<'_, crate::reputation::ReputationWrite>,
        tokio::task::JoinHandle<Result<bool, storage::StorageError>>,
    ),
    release: oneshot::Sender<()>,
) -> TestResult {
    match order {
        RetirementOrder::RotationFirst => {
            release.send(()).map_err(|()| "takeover gate closed")?;
            wait_for_token_rotation(pool, original).await?;
            assert!(!leaving.is_finished());
            drop(writing);
            assert!(!leaving.await??);
        }
        RetirementOrder::RetirementFirst => {
            drop(writing);
            assert!(!leaving.await??);
            assert_eq!(knight_token(pool).await?, original);
            release.send(()).map_err(|()| "takeover gate closed")?;
        }
    }
    Ok(())
}

async fn stage_exit_reputation(pool: &PgPool, ledger: &crate::reputation::ReputationLedger) -> TestResult {
    assert!(ledger.queue_kill_for_test(game::Reputation::Commoner, 50));
    ledger.writing.lock().await.uncertain = Some(storage::StoredReputation {
        rank: "warned".into(),
        murders: 1,
        progress: 0,
    });
    store_uncertain_reputation(pool, UncertainCheckpoint::Committed).await?;
    Ok(())
}

async fn knight_token(pool: &PgPool) -> Result<sqlx::types::Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT token FROM account_sessions JOIN characters ON character_id = characters.id WHERE name = 'Knight'",
    )
    .fetch_one(pool)
    .await
}

async fn wait_for_token_rotation(pool: &PgPool, old: sqlx::types::Uuid) -> TestResult {
    tokio::time::timeout(WAIT, async {
        while knight_token(pool).await? == old {
            tokio::task::yield_now().await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    Ok(())
}

#[sqlx::test]
async fn a_rewarded_pve_kill_spends_recovery_and_keeps_the_balance_on_return(pool: PgPool) -> TestResult {
    let (_generation, server, simulation, address) = reputation_recovery_fixture(&pool).await?;
    let world = &simulation.handle;
    tick_reputation_at(world, 0).await?;
    let mut knight = enter_for_reputation_recovery(&pool, address).await?;
    earn_timed_recovery(world, &pool).await?;
    kill_the_monster(&mut knight).await?;
    assert_eq!(reputation_notice(&mut knight).await?.rank, 4);
    let returned = return_with_recovered_reputation(&pool, world, address).await?;
    stop_reputation_world(server, simulation, (knight, returned)).await;
    Ok(())
}

async fn reputation_recovery_fixture(pool: &PgPool) -> TestResult<(GenerationCopy, Server, Simulation, SocketAddr)> {
    let (generation, config) = reputation_recovery_config(2)?;
    let (server, simulation, address) = start_with_a_still_bull_fighter(pool, config).await?;
    Ok((generation, server, simulation, address))
}

fn reputation_recovery_config(points_per_second: u32) -> TestResult<(GenerationCopy, Config)> {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_COPY: AtomicUsize = AtomicUsize::new(0);
    let copy = NEXT_COPY.fetch_add(1, Ordering::Relaxed);
    let generation = GenerationCopy::of_the_packaged(&format!("reputation-recovery-{copy}"))?;
    let mut config = example()?;
    config.world.generation.clone_from(&generation.0);
    let profile = generation.0.join("profiles/repack-1.02i.toml");
    let text = std::fs::read_to_string(&profile)?;
    std::fs::write(
        &profile,
        format!(
            "{text}\n[versus.reputation_recovery]\npoints_per_second = {points_per_second}\npoints_per_pve_kill = 7\nstep_cost = 11\n"
        ),
    )?;
    Ok((generation, config))
}

async fn enter_for_reputation_recovery(pool: &PgPool, address: SocketAddr) -> TestResult<Wire> {
    let mut knight = login(address, "Player", 1).await;
    create(&mut knight, pool, "Knight", 1000).await?;
    sqlx::query("UPDATE characters SET position_x = 178, position_y = 116, strength = 2000, agility = 2000, reputation = 'outlaw', murder_count = 2, reputation_progress = 4 WHERE name = 'Knight'")
        .execute(pool).await?;
    assert_eq!(select_knight(&mut knight).await?[0].as_bytes()[44], 5);
    Ok(knight)
}

async fn tick_reputation_at(world: &crate::world_thread::WorldHandle, milliseconds: u64) -> TestResult {
    world.send(ToWorld::Time(Duration::from_millis(APPEARS + milliseconds)))?;
    reputation_world_barrier(world).await
}

async fn earn_timed_recovery(world: &crate::world_thread::WorldHandle, pool: &PgPool) -> TestResult {
    tick_reputation_at(world, 0).await?;
    tick_reputation_at(world, 999).await?;
    assert_eq!(stored_reputation(pool, "Knight").await?, ("outlaw".into(), 2, 4));
    tick_reputation_at(world, 2_000).await?;
    tokio::time::timeout(WAIT, async {
        while stored_reputation(pool, "Knight").await?.2 != 8 {
            tokio::task::yield_now().await;
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })
    .await??;
    Ok(())
}

async fn return_with_recovered_reputation(
    pool: &PgPool,
    world: &crate::world_thread::WorldHandle,
    address: SocketAddr,
) -> TestResult<Wire> {
    assert_eq!(stored_reputation(pool, "Knight").await?, ("warned".into(), 1, 4));
    let mut returned = login(address, "Player", 1).await;
    tick_reputation_at(world, 20_000).await?;
    assert_eq!(select_knight(&mut returned).await?[0].as_bytes()[44], 4);
    tick_reputation_at(world, 20_000).await?;
    assert_eq!(stored_reputation(pool, "Knight").await?, ("warned".into(), 1, 4));
    Ok(returned)
}

#[sqlx::test]
async fn reputation_time_anchors_at_pvp_and_reentry_and_stops_at_leaving(pool: PgPool) -> TestResult {
    let (_fixture, server, simulation, address) = pvp_recovery_fixture(&pool).await?;
    let world = &simulation.handle;
    tick_reputation_at(world, 0).await?;
    let (mut knight, squire, target) = reputation_pair(address, &pool, 110, 1).await?;
    tick_reputation_at(world, 10_000).await?;
    kill_reputation_target(&mut knight, target).await?;
    assert_eq!(reputation_notice(&mut knight).await?.rank, 4);
    let returned = check_recovery_clock_boundaries(&pool, &server, world, address).await?;
    drop(returned);
    stop_reputation_world(server, simulation, (knight, squire)).await;
    Ok(())
}

async fn check_recovery_clock_boundaries(
    pool: &PgPool,
    server: &Server,
    world: &crate::world_thread::WorldHandle,
    address: SocketAddr,
) -> TestResult<Wire> {
    check_recovery_second(pool, server, world, 10_000, 0).await?;
    tick_reputation_at(world, 11_900).await?;
    let mut returned = login(address, "Player", 1).await;
    tick_reputation_at(world, 20_000).await?;
    assert_eq!(select_knight(&mut returned).await?[0].as_bytes()[44], 4);
    check_recovery_second(pool, server, world, 20_000, 2).await?;
    check_leaving_stops_recovery(pool, server, world).await?;
    Ok(returned)
}

async fn check_recovery_second(
    pool: &PgPool,
    server: &Server,
    world: &crate::world_thread::WorldHandle,
    start: u64,
    prior: i32,
) -> TestResult {
    tick_reputation_at(world, start + 999).await?;
    let ledger = server.presence.reputation_for_test("Knight").await;
    drop(ledger.writing.lock().await);
    assert!(ledger.next().is_none());
    assert_eq!(stored_reputation(pool, "Knight").await?.2, prior);
    tick_reputation_at(world, start + 1_000).await?;
    wait_reputation_balance(pool, prior + 2).await
}

async fn check_leaving_stops_recovery(
    pool: &PgPool,
    server: &Server,
    world: &crate::world_thread::WorldHandle,
) -> TestResult {
    let (player, _, _) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("Knight is online")?;
    assert!(world.stop_for_exit(player).await.is_some());
    tick_reputation_at(world, 30_000).await?;
    let ledger = server.presence.reputation_for_test("Knight").await;
    drop(ledger.writing.lock().await);
    assert!(ledger.next().is_none());
    assert_eq!(stored_reputation(pool, "Knight").await?.2, 4);
    Ok(())
}

async fn wait_reputation_balance(pool: &PgPool, balance: i32) -> TestResult {
    tokio::time::timeout(WAIT, async {
        while stored_reputation(pool, "Knight").await?.2 != balance {
            tokio::task::yield_now().await;
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })
    .await??;
    Ok(())
}

async fn pvp_recovery_fixture(pool: &PgPool) -> TestResult<(GenerationCopy, Server, Simulation, SocketAddr)> {
    let (fixture, mut config) = reputation_recovery_config(2)?;
    config.world.pvp = true;
    let (server, simulation, address) = reputation_world(pool.clone(), config).await?;
    Ok((fixture, server, simulation, address))
}

#[sqlx::test]
async fn reputation_notices_follow_recovery_then_pvp_when_the_head_was_held(pool: PgPool) -> TestResult {
    check_queued_recovery_and_pvp(pool, false).await
}

#[sqlx::test]
async fn reputation_rotation_replays_uncertain_recovery_before_the_pending_pvp_kill(pool: PgPool) -> TestResult {
    check_queued_recovery_and_pvp(pool, true).await
}

async fn check_queued_recovery_and_pvp(pool: PgPool, rotate: bool) -> TestResult {
    let (_fixture, server, simulation, address) = pvp_recovery_fixture(&pool).await?;
    tick_reputation_at(&simulation.handle, 0).await?;
    let (mut knight, mut squire, target) = enter_recovering_duel(&pool, address).await?;
    let returned =
        hold_recovery_then_kill(&pool, &server, &simulation, (&mut knight, target), (address, rotate)).await?;
    check_duel_recovery_notices(&pool, &server, &simulation, &mut squire).await?;
    drop(returned);
    stop_reputation_world(server, simulation, (knight, squire)).await;
    Ok(())
}

async fn enter_recovering_duel(pool: &PgPool, address: SocketAddr) -> TestResult<(Wire, Wire, [u8; 2])> {
    let (mut knight, mut squire) = prepare_reputation_pair(address, pool, 110, 1).await?;
    sqlx::query(
        "UPDATE characters SET reputation = 'outlaw', murder_count = 2, reputation_progress = 9 WHERE name = 'Knight'",
    )
    .execute(pool)
    .await?;
    let target = enter_reputation_pair(&mut knight, &mut squire).await?;
    Ok((knight, squire, target))
}

async fn hold_recovery_then_kill(
    pool: &PgPool,
    server: &Server,
    simulation: &Simulation,
    (knight, target): (&mut Wire, [u8; 2]),
    (address, rotate): (SocketAddr, bool),
) -> TestResult<Option<Wire>> {
    let ledger = server.presence.reputation_for_test("Knight").await;
    let mut writing = ledger.writing.lock().await;
    tick_reputation_at(&simulation.handle, 1_000).await?;
    kill_reputation_target(knight, target).await?;
    let head = ledger.next().ok_or("recovery head")?.1;
    assert_eq!((head.rank.grade(), head.progress), (4, 0));
    assert_eq!(count_rank_notices(server, knight, "Knight").await?, 0);
    if !rotate {
        return Ok(None);
    }
    store_uncertain_reputation(pool, UncertainCheckpoint::Committed).await?;
    writing.uncertain = Some(storage::StoredReputation {
        rank: "warned".into(),
        murders: 1,
        progress: 0,
    });
    Ok(Some(login(address, "Player", 1).await))
}

async fn check_duel_recovery_notices(
    pool: &PgPool,
    server: &Server,
    simulation: &Simulation,
    squire: &mut Wire,
) -> TestResult {
    assert_eq!(reputation_notice(squire).await?.rank, 4);
    assert_eq!(reputation_notice(squire).await?.rank, 5);
    reputation_world_barrier(&simulation.handle).await?;
    assert_eq!(count_rank_notices(server, squire, "Squire").await?, 0);
    assert_eq!(stored_reputation(pool, "Knight").await?, ("outlaw".into(), 2, 0));
    Ok(())
}

#[sqlx::test]
async fn reputation_fresh_entry_keeps_commoner_and_great_hero_with_recovery(pool: PgPool) -> TestResult {
    let (_fixture, config) = reputation_recovery_config(2)?;
    check_fresh_reputation_entry(pool, config, [3, 1]).await
}

#[sqlx::test]
async fn reputation_fresh_entry_keeps_legacy_grades_without_recovery(pool: PgPool) -> TestResult {
    check_fresh_reputation_entry(pool, example()?, [2, 2]).await
}

async fn check_fresh_reputation_entry(pool: PgPool, config: Config, expected: [u8; 2]) -> TestResult {
    let (server, simulation, address) = reputation_world(pool.clone(), config).await?;
    let (knight, squire) = enter_saved_reputation_grades(&pool, address, expected).await?;
    stop_reputation_world(server, simulation, (knight, squire)).await;
    Ok(())
}

async fn enter_saved_reputation_grades(
    pool: &PgPool,
    address: SocketAddr,
    expected: [u8; 2],
) -> TestResult<(Wire, Wire)> {
    let (mut knight, mut squire) = prepare_reputation_pair(address, pool, 110, 110).await?;
    sqlx::query("UPDATE characters SET reputation = 'great_hero', murder_count = -3 WHERE name = 'Squire'")
        .execute(pool)
        .await?;
    assert_eq!(select_knight(&mut knight).await?[0].as_bytes()[44], expected[0]);
    send(&mut squire, Packet::short(0xf3, b"\x03Squire\0\0\0\0")?).await;
    assert_eq!(receive_code(&mut squire, 0xf3).await.as_bytes()[44], expected[1]);
    Ok((knight, squire))
}

#[sqlx::test]
async fn reputation_final_exit_respects_the_failed_background_write_deadline(pool: PgPool) -> TestResult {
    let (_fixture, mut config) = reputation_recovery_config(0)?;
    config.registry.renew_seconds = NonZeroU64::MIN;
    let (server, simulation, address) = reputation_world(pool.clone(), config).await?;
    let knight = enter_for_reputation_recovery(&pool, address).await?;
    record_reputation_writes(&pool).await?;
    let exit = server.presence.explicit_reputation_exit_for_test("Knight").await;
    let ledger = server.presence.reputation_for_test("Knight").await;
    tokio::time::pause();
    let clock = keep_reputation_test_clock_paused();
    let result = tokio::time::timeout(WAIT, check_reputation_exit_deadline(&pool, exit, &ledger)).await;
    clock.abort();
    tokio::time::resume();
    result.map_err(|_| "reputation exit did not reach the retry deadline and drain")??;
    drop(knight);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

fn keep_reputation_test_clock_paused() -> tokio::task::JoinHandle<()> {
    let expires = std::time::Instant::now() + WAIT;
    tokio::spawn(std::future::poll_fn(move |context| {
        // Keep Tokio from auto-advancing while PostgreSQL replies.
        if std::time::Instant::now() >= expires {
            return std::task::Poll::Ready(());
        }
        context.waker().wake_by_ref();
        std::task::Poll::Pending
    }))
}

async fn record_reputation_writes(pool: &PgPool) -> TestResult {
    sqlx::raw_sql(
        "CREATE SEQUENCE reputation_attempt;
         CREATE TABLE reputation_trace (attempt bigint, rank text, murders integer, balance integer);
         CREATE FUNCTION trace_reputation() RETURNS trigger LANGUAGE plpgsql AS $$
         DECLARE attempt bigint;
         BEGIN
           attempt := nextval('reputation_attempt');
           IF attempt = 1 THEN RAISE EXCEPTION 'test reputation write failure' USING ERRCODE = '57P03'; END IF;
           INSERT INTO reputation_trace VALUES (attempt, NEW.reputation, NEW.murder_count, NEW.reputation_progress);
           RETURN NEW;
         END $$;
         CREATE TRIGGER trace_reputation BEFORE UPDATE OF reputation ON characters
         FOR EACH ROW EXECUTE FUNCTION trace_reputation();",
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn check_reputation_exit_deadline(
    pool: &PgPool,
    exit: crate::presence::PresenceSession,
    ledger: &crate::reputation::ReputationLedger,
) -> TestResult {
    fail_first_reputation_attempt(pool, ledger).await?;
    ledger.killed(game::Reputation::Commoner, 50);
    add_recovery_during_retry(pool, ledger).await?;
    let response = Packet::short(0xf1, &[2, 1])?;
    let exiting = tokio::spawn(async move { exit.leave_world(response, true).await });
    ledger.final_write.notified().await;
    confirm_reputation_exit_waited(pool, ledger).await?;
    // Tokio may round the deadline up to the next timer tick.
    tokio::time::advance(Duration::from_millis(2)).await;
    assert!(exiting.await??);
    check_reputation_drain(pool).await
}

async fn fail_first_reputation_attempt(pool: &PgPool, ledger: &crate::reputation::ReputationLedger) -> TestResult {
    ledger.earn_recovery(7, NonZeroU32::new(11).ok_or("cost")?);
    let deadline = std::time::Instant::now() + WAIT;
    while reputation_attempts(pool).await? == 0 {
        assert!(std::time::Instant::now() < deadline, "writer reaches PostgreSQL");
        tokio::task::yield_now().await;
    }
    let writer = ledger.writing.lock().await;
    assert_eq!(
        writer.uncertain.as_ref().map(|entry| entry.rank.as_str()),
        Some("warned")
    );
    Ok(())
}

async fn add_recovery_during_retry(pool: &PgPool, ledger: &crate::reputation::ReputationLedger) -> TestResult {
    let cost = NonZeroU32::new(11).ok_or("cost")?;
    for _ in 0..4 {
        ledger.earn_recovery(1, cost);
        tokio::time::advance(Duration::from_millis(200)).await;
        assert_eq!(reputation_attempts(pool).await?, 1);
    }
    Ok(())
}

async fn confirm_reputation_exit_waited(pool: &PgPool, ledger: &crate::reputation::ReputationLedger) -> TestResult {
    tokio::time::advance(Duration::from_millis(199)).await;
    let retry_at = ledger.writing.lock().await.retry_at;
    assert_eq!(retry_at, Some(tokio::time::Instant::now() + Duration::from_millis(1)));
    assert_eq!(reputation_attempts(pool).await?, 1);
    assert!(knight_token(pool).await.is_ok());
    Ok(())
}

async fn reputation_attempts(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT CASE WHEN is_called THEN last_value ELSE 0 END FROM reputation_attempt")
        .fetch_one(pool)
        .await
}

async fn check_reputation_drain(pool: &PgPool) -> TestResult {
    let trace: Vec<(i64, String, i32, i32)> =
        sqlx::query_as("SELECT attempt, rank, murders, balance FROM reputation_trace ORDER BY attempt")
            .fetch_all(pool)
            .await?;
    assert_eq!(
        trace,
        [
            (2, "warned".into(), 1, 0),
            (3, "outlaw".into(), 2, 0),
            (4, "outlaw".into(), 2, 4)
        ]
    );
    assert!(matches!(knight_token(pool).await, Err(sqlx::Error::RowNotFound)));
    assert_eq!(stored_reputation(pool, "Knight").await?, ("outlaw".into(), 2, 4));
    Ok(())
}
