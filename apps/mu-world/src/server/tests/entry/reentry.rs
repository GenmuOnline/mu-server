use std::net::SocketAddr;
use std::num::NonZeroU32;

use protocol::Packet;
use storage::AccountId;
use tokio::sync::oneshot;
use tokio::time::{Instant, timeout};

use super::reconcile::wait_for_session_lock;
use super::wire::Wire;
use super::{Server, Simulation, WAIT, login, receive, send, start};
use crate::presence::{Candidate, OpenPresence, PresenceSession};

const SPAWN: [u8; 4] = [133, 127, 0, 0];
const WALKED: [u8; 4] = [134, 127, 0, 7];
// Lumen, key 7 and class 255 at (123, 133): the only NPC in view around the default spawn.
const LUMEN_VIEW: [u8; 21] = [
    0xc2, 0, 21, 0x13, 1, 0, 7, 0, 255, 0, 0, 0, 0, 123, 133, 123, 133, 0x10, 0, 0, 0,
];

#[sqlx::test]
async fn a_second_cut_renews_the_reservation_even_if_the_return_reply_is_lost(pool: sqlx::PgPool) {
    let (server, simulation, address, account) = start(pool, 65_536).await.unwrap();
    let (first, packets) = enter(address).await.unwrap();
    drop(first);
    let (original, first_deadline) = reservation(&server, account).await;

    let (mut client, session) = returning_session(&server, address, account).await.unwrap();
    interrupt_return(&mut client, &session, packets, Interrupt::AfterEntry)
        .await
        .unwrap();
    drop(client);
    drop(session);
    let (retained, next_deadline) = reservation(&server, account).await;
    assert_eq!(original, retained);
    assert!(
        next_deadline > first_deadline,
        "the first deadline survived a confirmed return"
    );
    assert_eq!(server.presence.counts().reconnected, 1);
    drop(login(address, "Other", 4).await);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

/// Every entry ends with the skill list; a Dark Knight starts with none.
pub(super) async fn expect_no_skills(client: &mut Wire) {
    assert_eq!(receive(client).await.as_bytes(), [0xc1, 5, 0xf3, 0x11, 0]);
}

pub(super) async fn expect_inventory(client: &mut Wire) {
    assert_eq!(&receive(client).await.as_bytes()[3..5], &[0xf3, 0x10]);
    expect_no_skills(client).await;
}

pub(super) async fn expect_lumen(client: &mut Wire) {
    assert_eq!(receive(client).await.as_bytes(), LUMEN_VIEW);
}

pub(super) async fn enter(address: SocketAddr) -> Result<(Wire, Vec<Packet>), Box<dyn std::error::Error>> {
    let (mut client, packets) = create_and_select(address).await?;
    expect_lumen(&mut client).await;
    Ok((client, packets))
}

async fn create_and_select(address: SocketAddr) -> Result<(Wire, Vec<Packet>), Box<dyn std::error::Error>> {
    let mut client = login(address, "Player", 1).await;
    send(&mut client, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut client).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    let packets = select_knight(&mut client).await?;
    Ok((client, packets))
}

pub(crate) async fn select_knight(client: &mut Wire) -> Result<Vec<Packet>, protocol::PacketError> {
    send(client, Packet::short(0xf3, b"\x03Knight\0\0\0\0")?).await;
    let packets = vec![receive(client).await, receive(client).await];
    assert_eq!(&packets[0].as_bytes()[2..4], &[0xf3, 3]);
    assert_eq!(&packets[1].as_bytes()[3..5], &[0xf3, 0x10]);
    expect_no_skills(client).await;
    Ok(packets)
}

pub(super) async fn reservation(server: &Server, account: AccountId) -> (game::PlayerId, Instant) {
    timeout(WAIT, async {
        loop {
            if server.clients.outboxes().is_empty()
                && let Some(retained) = server.presence.reservation(account).await
            {
                return retained;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("a disconnected player must retain the last place"))
}

pub(super) async fn returning_session(
    server: &Server,
    address: SocketAddr,
    account: AccountId,
) -> Result<(Wire, PresenceSession), Box<dyn std::error::Error>> {
    let mut client = Wire::connect(address, true, None).await?;
    let hello = receive(&mut client).await;
    let player_index = u16::from_be_bytes(hello.as_bytes()[5..7].try_into()?);
    let candidate = Candidate {
        player_index,
        outbox: server.clients.outboxes().pop().ok_or("missing returning connection")?,
        notice: Packet::short(0x0d, &[0])?,
        admit: Box::new(|| None),
    };
    let OpenPresence::Opened(session) = server.presence.open(account, candidate).await? else {
        return Err("the returning account must take its own reservation".into());
    };
    Ok((client, session))
}

#[sqlx::test]
async fn a_stalled_return_cannot_keep_the_database_drain_waiting_for_the_entry_packets(pool: sqlx::PgPool) {
    let (server, simulation, address, account) = start(pool, 65_536).await.unwrap();
    let (first, _) = enter(address).await.unwrap();
    drop(first);
    reservation(&server, account).await;
    let (mut client, session) = returning_session(&server, address, account).await.unwrap();
    let (started, ready) = oneshot::channel();
    let (release, paused) = std::sync::mpsc::channel();
    let mut request = Box::pin(session.resume("Knight", move |_, _, _, _, _| {
        started.send(()).ok()?;
        paused.recv_timeout(WAIT * 2).ok()?;
        None
    }));
    tokio::select! {
        result = timeout(WAIT, ready) => result.unwrap().unwrap(),
        _ = &mut request => panic!("return ended before preparing the entry"),
    }
    drop(request);
    drop(session);
    tokio::task::yield_now().await;

    server.presence.stop_reading_simulation();
    timeout(WAIT, server.stop(WAIT))
        .await
        .expect("the database must drain even when the world still holds the entry");
    assert!(client.next().await.unwrap().is_none());
    release.send(()).unwrap();
    assert!(simulation.stop().await);
}

enum Interrupt {
    BeforeEntry,
    AfterEntry,
}

#[sqlx::test]
async fn a_second_cut_before_the_return_entry_preserves_the_completed_walk(pool: sqlx::PgPool) {
    let (server, simulation, address, account) = start(pool.clone(), 65_536).await.unwrap();
    let (mut first, packets) = enter(address).await.unwrap();
    assert_eq!(packets[0].as_bytes()[4..8], SPAWN);
    walk_east(&mut first).await.unwrap();
    drop(first);
    let before = reservation(&server, account).await;
    let (mut client, session) = returning_session(&server, address, account).await.unwrap();
    interrupt_return(&mut client, &session, packets, Interrupt::BeforeEntry)
        .await
        .unwrap();
    wait_for_turn(&simulation.handle).await;
    // An entry already queued for this connection would arrive before the ping.
    let outbox = server.clients.outboxes().pop().unwrap();
    outbox.push(Packet::short(0x71, &[]).unwrap()).unwrap();
    assert_eq!(receive(&mut client).await.as_bytes(), [0xc1, 3, 0x71]);
    assert_eq!(server.presence.counts().reconnected, 0);
    drop(client);
    drop(session);
    assert_eq!(reservation(&server, account).await, before);

    let mut returned = login(address, "Player", 1).await;
    let packets = select_knight(&mut returned).await.unwrap();
    assert_eq!(packets[0].as_bytes()[4..8], WALKED);
    drop(returned);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    assert_eq!(saved_position(&pool).await.unwrap(), (0, 134, 127, 7));
}

pub(super) async fn walk_east(client: &mut Wire) -> Result<(), protocol::PacketError> {
    let [x, y, ..] = SPAWN;
    send(client, Packet::short(0xa3, &[x, y, 0x71, 0x30])?).await;
    let packet = receive(client).await;
    assert_eq!(packet.code(), 0xd3);
    assert_eq!(packet.as_bytes()[5..8], [134, 127, 0x70]);
    Ok(())
}

async fn saved_position(pool: &sqlx::PgPool) -> Result<(i16, i16, i16, i16), sqlx::Error> {
    sqlx::query_as("SELECT map_number, position_x, position_y, facing_direction FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
}

async fn wait_for_turn(world: &super::WorldHandle) {
    let turn = world.turns();
    timeout(WAIT, async {
        while world.turns() == turn {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("simulation did not finish the return"));
}

async fn interrupt_return(
    client: &mut Wire,
    session: &PresenceSession,
    packets: Vec<Packet>,
    when: Interrupt,
) -> Result<(), Box<dyn std::error::Error>> {
    let (started, ready) = oneshot::channel();
    let (release, paused) = std::sync::mpsc::channel();
    let mut request = Box::pin(session.resume("Knight", move |_, _, _, _, _| {
        started.send(()).ok()?;
        paused.recv_timeout(WAIT).ok()?;
        Some(packets)
    }));
    tokio::select! {
        result = timeout(WAIT, ready) => result??,
        _ = &mut request => panic!("return ended before preparing the entry"),
    }
    if matches!(when, Interrupt::BeforeEntry) {
        drop(request);
        release.send(())?;
        return Ok(());
    }
    // Poll only the client so the handler never consumes the world's reply.
    release.send(())?;
    assert_eq!(&receive(client).await.as_bytes()[2..4], &[0xf3, 3]);
    drop(request);
    Ok(())
}

#[sqlx::test]
async fn a_rejected_return_keeps_the_original_deadline_and_sends_no_partial_entry(pool: sqlx::PgPool) {
    // Entry, inventory and skill list take 71 bytes, which the saved options' 19 more would overflow.
    let (server, simulation, address, account) = start_without_npcs(pool.clone(), 71).await.unwrap();
    let (mut first, _) = create_and_select(address).await.unwrap();
    save_options(&mut first, &pool).await.unwrap();
    drop(first);
    let before = reservation(&server, account).await;
    let mut client = login(address, "Player", 1).await;
    send(&mut client, Packet::short(0xf3, b"\x03Knight\0\0\0\0").unwrap()).await;
    assert!(timeout(WAIT, client.next()).await.unwrap().unwrap().is_none());
    assert_eq!(reservation(&server, account).await, before);
    assert_eq!(server.presence.counts().reconnected, 0);
    drop(login(address, "Other", 4).await);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

async fn start_without_npcs(
    pool: sqlx::PgPool,
    outbox_bytes: usize,
) -> Result<(Server, Simulation, SocketAddr, AccountId), Box<dyn std::error::Error>> {
    let mut config = super::example()?;
    config.world.max_players = NonZeroU32::MIN;
    let registry = tokio::sync::watch::channel(crate::registry::Presence {
        player_count: 0,
        is_accepting_players: true,
    })
    .0;
    super::start_arranged(pool, outbox_bytes, config, registry, |generation| {
        generation.npcs.clear()
    })
    .await
}

async fn save_options(first: &mut Wire, pool: &sqlx::PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let mut body = [0; 25];
    body[0] = 0x30;
    send(first, Packet::short(0xf3, &body)?).await;
    timeout(WAIT, async {
        while !sqlx::query_scalar::<_, bool>("SELECT client_settings IS NOT NULL FROM characters WHERE name = 'Knight'")
            .fetch_one(pool)
            .await?
        {
            tokio::task::yield_now().await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    Ok(())
}

#[sqlx::test]
async fn queued_return_introduces_the_inventory_installed_before_world_publication(pool: sqlx::PgPool) {
    use crate::world_thread::ToWorld;

    let mut config = super::example().unwrap();
    config.world.max_players = 2.try_into().unwrap();
    let registry = tokio::sync::watch::channel(crate::registry::Presence {
        player_count: 0,
        is_accepting_players: true,
    })
    .0;
    let (server, simulation, address, account) = super::start_with_admission(pool.clone(), 65_536, config, registry)
        .await
        .unwrap();
    let mut first = login(address, "Player", 1).await;
    send(&mut first, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10").unwrap()).await;
    assert_eq!(&receive(&mut first).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight'")
        .execute(&pool).await.unwrap();
    select_knight(&mut first).await.unwrap();
    let inventory = server.presence.active_inventory_for_test().await;
    drop(first);
    reservation(&server, account).await;

    let mut other = login(address, "Other", 1).await;
    send(&mut other, Packet::short(0xf3, b"\x01Squire\0\0\0\0\x10").unwrap()).await;
    assert_eq!(&receive(&mut other).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    send(&mut other, Packet::short(0xf3, b"\x03Squire\0\0\0\0").unwrap()).await;
    assert_eq!(&receive(&mut other).await.as_bytes()[2..4], &[0xf3, 3]);
    assert_eq!(&receive(&mut other).await.as_bytes()[3..5], &[0xf3, 0x10]);
    expect_no_skills(&mut other).await;
    let (other_player, _, _) = server.presence.trade_connection_for_test("Squire").await.unwrap();
    let mut returned = login(address, "Player", 1).await;
    let count = simulation.handle.subscribe_player_count();
    let count_guard = count.borrow();
    simulation.handle.send(ToWorld::Leave { player: other_player }).unwrap();
    timeout(WAIT, async {
        while simulation.handle.last_message() != "leave" {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("world is paused while publishing the departure");
    let before = simulation.handle.enqueued_returns();
    send(&mut returned, Packet::short(0xf3, b"\x03Knight\0\0\0\0").unwrap()).await;
    timeout(WAIT, async {
        while simulation.handle.enqueued_returns() == before {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("return is queued behind the world barrier");
    {
        let mut state = inventory.state.lock().unwrap();
        state.zen = 10;
        state.slots.get_mut(&12).unwrap().instance.durability = 19;
    }
    drop(count_guard);
    let entry = receive(&mut returned).await;
    assert_eq!(&entry.as_bytes()[40..44], &10_u32.to_le_bytes());
    assert_eq!(
        receive(&mut returned).await.as_bytes(),
        [
            0xc4, 0, 22, 0xf3, 0x10, 2, 0, 0, 0, 18, 0, 0, 16, 0, 12, 0, 0, 19, 0, 0, 0, 0
        ]
    );
    drop(returned);
    drop(other);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

/// Which request is releasing the retained character when its connection is cut.
#[derive(Clone, Copy)]
enum Choice {
    AnotherCharacter,
    AfterTheGrace,
}

#[sqlx::test]
async fn a_cut_while_choosing_another_character_still_releases_the_retained_one(pool: sqlx::PgPool) {
    cut_during_a_release(&pool, Choice::AnotherCharacter).await.unwrap();
}

#[sqlx::test]
async fn a_cut_while_releasing_an_expired_character_still_releases_it(pool: sqlx::PgPool) {
    cut_during_a_release(&pool, Choice::AfterTheGrace).await.unwrap();
}

async fn cut_during_a_release(pool: &sqlx::PgPool, choice: Choice) -> Result<(), Box<dyn std::error::Error>> {
    let mut config = super::example()?;
    // Longer than the test, so only the request can release the character.
    config.presence.safe_zone_seconds = 60.try_into()?;
    let (server, simulation, address, account) = super::start_with_config(pool.clone(), 65_536, config).await?;
    let (client, session) = resume_reserved(&server, address, account).await?;
    if matches!(choice, Choice::AfterTheGrace) {
        server.presence.end_grace_for_test().await;
    }

    interrupt_locked_release(pool, &session, choice).await?;
    drop((client, session));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn resume_reserved(
    server: &Server,
    address: SocketAddr,
    account: AccountId,
) -> Result<(Wire, PresenceSession), Box<dyn std::error::Error>> {
    let (first, _) = enter(address).await?;
    drop(first);
    reservation(server, account).await;
    returning_session(server, address, account).await
}

async fn interrupt_locked_release(
    pool: &sqlx::PgPool,
    session: &PresenceSession,
    choice: Choice,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut lock = pool.begin().await?;
    let blocker = sqlx::query_scalar("SELECT pg_backend_pid() FROM characters WHERE name = 'Knight' FOR UPDATE")
        .fetch_one(&mut *lock)
        .await?;
    let mut request = Box::pin(release(session, choice));
    tokio::select! {
        () = &mut request => panic!("the release passed the locked character"),
        () = wait_for_session_lock(pool, blocker) => {}
    }
    drop(request);
    lock.commit().await?;
    wait_until_unselected(pool).await
}

async fn release(session: &PresenceSession, choice: Choice) {
    match choice {
        Choice::AnotherCharacter => {
            session.release_retained().await;
        }
        Choice::AfterTheGrace => {
            session.release_expired().await;
        }
    }
}

async fn wait_until_unselected(pool: &sqlx::PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let selected = "SELECT EXISTS (SELECT FROM account_sessions WHERE character_id IS NOT NULL)";
    timeout(WAIT, async {
        while sqlx::query_scalar::<_, bool>(selected).fetch_one(pool).await? {
            tokio::task::yield_now().await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    Ok(())
}

/// What happens to the retained character after the list was sent.
#[derive(Clone, Copy)]
enum Meanwhile {
    LevelsUp,
    LevelsUpAndFalls,
}

#[sqlx::test]
async fn a_level_reached_after_the_list_is_told_once_without_refilling(pool: sqlx::PgPool) {
    let (entry, told) = return_after_listing(&pool, Meanwhile::LevelsUp).await.unwrap();
    assert_eq!(told[0].as_bytes()[..8], [0xc1, 18, 0xf3, 0x05, 2, 0, 5, 0]);
    assert_eq!(told[0].as_bytes()[8..10], entry.as_bytes()[28..30]);
    assert_eq!(told[0].as_bytes()[10..12], entry.as_bytes()[32..34]);
    assert_eq!(told[0].as_bytes()[12..14], entry.as_bytes()[36..38]);
    assert_eq!(told[1].as_bytes(), [0xc1, 7, 0x26, 0xff, 0, 50, 0]);
    let word = |at: usize| [entry.as_bytes()[at + 1], entry.as_bytes()[at]];
    assert_eq!(told[2].as_bytes()[..4], [0xc1, 8, 0x27, 0xff]);
    assert_eq!(told[2].as_bytes()[4..6], word(30));
    assert_eq!(told[2].as_bytes()[6..8], word(34));
}

#[sqlx::test]
async fn a_fallen_character_who_levelled_up_stays_down_on_return(pool: sqlx::PgPool) {
    let (_, told) = return_after_listing(&pool, Meanwhile::LevelsUpAndFalls).await.unwrap();
    assert_eq!(&told[0].as_bytes()[2..4], &[0xf3, 0x05]);
    assert_eq!(told[1].as_bytes(), [0xc1, 7, 0x26, 0xff, 0, 0, 0]);
}

/// Returns the entry and the three packets that follow it.
async fn return_after_listing(
    pool: &sqlx::PgPool,
    meanwhile: Meanwhile,
) -> Result<(Packet, Vec<Packet>), Box<dyn std::error::Error>> {
    let (server, simulation, mut returned) = list_while_away(pool, meanwhile).await?;
    let entry = select_knight(&mut returned).await?.swap_remove(0);
    let told = vec![
        receive(&mut returned).await,
        receive(&mut returned).await,
        receive(&mut returned).await,
    ];
    drop(returned);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok((entry, told))
}

/// A new connection that listed the retained Knight before `meanwhile` happened to it.
async fn list_while_away(
    pool: &sqlx::PgPool,
    meanwhile: Meanwhile,
) -> Result<(Server, Simulation, Wire), Box<dyn std::error::Error>> {
    let (server, simulation, address, account) = start_without_npcs(pool.clone(), 65_536).await?;
    let inventory = leave_wounded(pool, &server, address).await?;
    let (player, _) = reservation(&server, account).await;
    let mut returned = login(address, "Player", 1).await;
    list_characters(&mut returned).await?;
    happen(meanwhile, &inventory, (&simulation, player)).await?;
    Ok((server, simulation, returned))
}

/// Enters with a new Knight at 50 life and cuts the connection, returning what it carries.
async fn leave_wounded(
    pool: &sqlx::PgPool,
    server: &Server,
    address: SocketAddr,
) -> Result<crate::character_inventory::SharedInventory, Box<dyn std::error::Error>> {
    let mut first = login(address, "Player", 1).await;
    send(&mut first, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    receive(&mut first).await;
    sqlx::query("UPDATE characters SET current_health = 50 WHERE name = 'Knight'")
        .execute(pool)
        .await?;
    select_knight(&mut first).await?;
    Ok(server.presence.active_inventory_for_test().await)
}

async fn happen(
    meanwhile: Meanwhile,
    inventory: &crate::character_inventory::SharedInventory,
    (simulation, player): (&Simulation, game::PlayerId),
) -> Result<(), Box<dyn std::error::Error>> {
    inventory.live.reach(storage::StatPoints {
        level: 2,
        strength: 28,
        agility: 20,
        vitality: 25,
        energy: 10,
        command: 0,
        unspent_stat_points: 5,
    });
    match meanwhile {
        Meanwhile::LevelsUp => Ok(()),
        Meanwhile::LevelsUpAndFalls => fell(simulation, player).await,
    }
}

async fn fell(simulation: &Simulation, player: game::PlayerId) -> Result<(), Box<dyn std::error::Error>> {
    let (outcome, hit) = oneshot::channel();
    let damage = crate::world_thread::ToWorld::Damage {
        player,
        amount: u32::MAX,
        cause: crate::world_thread::DeathCause::Monster,
        outcome,
    };
    simulation.handle.send(damage).map_err(|_| "the world stopped")?;
    timeout(WAIT, hit).await??;
    Ok(())
}

async fn list_characters(client: &mut Wire) -> Result<(), protocol::PacketError> {
    send(client, Packet::short(0xf3, &[0])?).await;
    assert_eq!(receive(client).await.as_bytes()[2..4], [0xf3, 0]);
    Ok(())
}

#[sqlx::test]
async fn a_level_saved_after_the_list_is_told_when_the_character_loads_again(pool: sqlx::PgPool) {
    let (server, simulation, address, _) = start_without_npcs(pool.clone(), 65_536).await.unwrap();
    let mut client = login(address, "Player", 1).await;
    send(&mut client, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10").unwrap()).await;
    receive(&mut client).await;
    list_characters(&mut client).await.unwrap();
    sqlx::query("UPDATE characters SET level = 2 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    select_knight(&mut client).await.unwrap();
    assert_eq!(receive(&mut client).await.as_bytes()[2..6], [0xf3, 0x05, 2, 0]);
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn a_level_already_listed_is_not_told_again(pool: sqlx::PgPool) {
    let (server, simulation, address, _) = start_without_npcs(pool.clone(), 65_536).await.unwrap();
    let mut client = login(address, "Player", 1).await;
    send(&mut client, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10").unwrap()).await;
    receive(&mut client).await;
    list_characters(&mut client).await.unwrap();
    select_knight(&mut client).await.unwrap();
    // The next packet is the ping, so nothing followed the entry.
    let outbox = server.clients.outboxes().pop().unwrap();
    outbox.push(Packet::short(0x71, &[]).unwrap()).unwrap();
    assert_eq!(receive(&mut client).await.as_bytes(), [0xc1, 3, 0x71]);
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn a_late_level_is_not_told_again_after_returning_to_the_selection(pool: sqlx::PgPool) {
    let (server, simulation, mut client) = listed_pair(&pool).await.unwrap();
    raise_both(&pool).await.unwrap();
    select_knight(&mut client).await.unwrap();
    for code in [0xf3, 0x26, 0x27] {
        assert_eq!(receive(&mut client).await.code(), code);
    }
    expect_lumen(&mut client).await;
    back_to_the_selection(&mut client).await.unwrap();

    select_knight(&mut client).await.unwrap();
    expect_lumen(&mut client).await;
    back_to_the_selection(&mut client).await.unwrap();

    // The other character still shows the level that was listed.
    send(&mut client, Packet::short(0xf3, b"\x03Squire\0\0\0\0").unwrap()).await;
    assert_eq!(&receive(&mut client).await.as_bytes()[2..4], &[0xf3, 3]);
    expect_inventory(&mut client).await;
    assert_eq!(receive(&mut client).await.as_bytes()[2..6], [0xf3, 0x05, 2, 0]);
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn a_level_reached_while_playing_is_not_told_on_entering_again(pool: sqlx::PgPool) {
    let (server, simulation, mut client) = listed_pair(&pool).await.unwrap();
    select_knight(&mut client).await.unwrap();
    expect_lumen(&mut client).await;
    back_to_the_selection(&mut client).await.unwrap();
    // Stands for a level reached in play, which the world tells at once.
    raise_both(&pool).await.unwrap();

    select_knight(&mut client).await.unwrap();
    expect_lumen(&mut client).await;
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

/// A connection that listed a level 1 Knight and a level 1 Squire.
async fn listed_pair(pool: &sqlx::PgPool) -> Result<(Server, Simulation, Wire), Box<dyn std::error::Error>> {
    let mut config = super::example()?;
    config.presence.leave_seconds = 1.try_into()?;
    let (server, simulation, address, _) = super::start_with_config(pool.clone(), 65_536, config).await?;
    let mut client = login(address, "Player", 1).await;
    for creation in [b"\x01Knight\0\0\0\0\x10", b"\x01Squire\0\0\0\0\x10"] {
        send(&mut client, Packet::short(0xf3, creation)?).await;
        receive(&mut client).await;
    }
    list_characters(&mut client).await?;
    Ok((server, simulation, client))
}

async fn raise_both(pool: &sqlx::PgPool) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE characters SET level = 2").execute(pool).await?;
    Ok(())
}

pub(super) async fn back_to_the_selection(client: &mut Wire) -> Result<(), protocol::PacketError> {
    send(client, Packet::encrypted_short(0xf1, &[2, 1])?).await;
    while super::receive_code(client, 0xf1).await.body() != [2, 1] {}
    Ok(())
}
