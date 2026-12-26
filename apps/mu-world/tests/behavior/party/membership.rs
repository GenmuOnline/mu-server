//! Leaving, being expelled, and what keeps or loses a place in a party.

use protocol::Packet;
use sqlx::PgPool;

use super::table::{
    ANNA, BRUNO, CARLA, DARIO, ENDED, PARTY_CODES, Who, accept, come_back, expect_party, expect_party_after_results,
    expect_told, gather, invitation_from, invite, is_entry, join, list_of, remove, result, run, run_with_short_grace,
    seed_all, told, told_after_results,
};
use crate::login::start;
use crate::program::Running;
use crate::support::{WAIT, delay_resources};
use crate::world::Player;

const THREE: [(u8, Who); 3] = [(0, ANNA), (1, BRUNO), (2, CARLA)];
/// Those behind the one who goes move up a place.
const WITHOUT_BRUNO: [(u8, Who); 2] = [(0, ANNA), (1, CARLA)];

/// Anna leads Bruno and Carla.
async fn three(pool: &PgPool, label: &str) -> (Running, [Player; 3]) {
    seed_all(pool, &[ANNA, BRUNO, CARLA]).await;
    let running = run(pool, label).await;
    let players = three_in(&running).await;
    (running, players)
}

async fn three_in(running: &Running) -> [Player; 3] {
    let [mut anna, mut bruno, mut carla] = gather(running, [ANNA, BRUNO, CARLA]).await;
    join(&mut anna, &mut bruno, &mut [], &THREE[..2]).await;
    join(&mut anna, &mut carla, &mut [&mut bruno], &THREE).await;
    [anna, bruno, carla]
}

async fn expect_ended(player: &mut Player) {
    assert_eq!(told(player).await.as_bytes(), ENDED);
}

#[sqlx::test]
async fn leaving_a_party_of_two_dissolves_it(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO]).await;
    let running = run(&pool, "party-two-leave").await;
    let [mut anna, mut bruno] = gather(&running, [ANNA, BRUNO]).await;
    join(&mut anna, &mut bruno, &mut [], &[(0, ANNA), (1, BRUNO)]).await;

    remove(&mut bruno, 1).await;

    expect_ended(&mut anna).await;
    expect_ended(&mut bruno).await;
    expect_party(&mut anna, &[]).await;
    expect_party(&mut bruno, &[]).await;
}

#[sqlx::test]
async fn the_leader_leaving_dissolves_the_whole_party(pool: PgPool) {
    let (_running, mut players) = three(&pool, "party-leader-leaves").await;

    remove(&mut players[0], 0).await;

    for player in &mut players {
        expect_ended(player).await;
        expect_party(player, &[]).await;
    }
}

#[sqlx::test]
async fn a_member_who_leaves_three_moves_the_ones_behind_up(pool: PgPool) {
    let (_running, [mut anna, mut bruno, mut carla]) = three(&pool, "party-member-leaves").await;

    remove(&mut bruno, 1).await;

    expect_ended(&mut bruno).await;
    expect_told(&mut anna, &WITHOUT_BRUNO).await;
    expect_told(&mut carla, &WITHOUT_BRUNO).await;
    expect_party(&mut bruno, &[]).await;
}

#[sqlx::test]
async fn the_leader_expels_a_member_and_the_next_guest_joins_at_the_end(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO, CARLA, DARIO]).await;
    let running = run(&pool, "party-expel").await;
    let [mut anna, mut bruno, mut carla, mut dario] = gather(&running, [ANNA, BRUNO, CARLA, DARIO]).await;
    join(&mut anna, &mut bruno, &mut [], &THREE[..2]).await;
    join(&mut anna, &mut carla, &mut [&mut bruno], &THREE).await;

    remove(&mut anna, 1).await;

    expect_ended(&mut bruno).await;
    expect_told(&mut anna, &WITHOUT_BRUNO).await;
    expect_told(&mut carla, &WITHOUT_BRUNO).await;
    let refilled = [(0, ANNA), (1, CARLA), (2, DARIO)];
    join(&mut anna, &mut dario, &mut [&mut carla], &refilled).await;
}

#[sqlx::test]
async fn a_member_who_moved_up_leaves_by_its_new_place_only(pool: PgPool) {
    let (_running, [mut anna, mut bruno, mut carla]) = three(&pool, "party-moved-leaves").await;
    remove(&mut bruno, 1).await;
    expect_ended(&mut bruno).await;
    expect_told(&mut anna, &WITHOUT_BRUNO).await;
    expect_told(&mut carla, &WITHOUT_BRUNO).await;

    // Carla's old place, now free.
    remove(&mut anna, 2).await;
    remove(&mut carla, 2).await;
    expect_party(&mut anna, &WITHOUT_BRUNO).await;
    expect_party(&mut carla, &WITHOUT_BRUNO).await;
    remove(&mut carla, 1).await;

    expect_ended(&mut anna).await;
    expect_ended(&mut carla).await;
    expect_party(&mut anna, &[]).await;
    expect_party(&mut carla, &[]).await;
}

#[sqlx::test]
async fn a_disconnected_member_who_moved_up_still_loses_its_place_after_the_grace(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO, CARLA, DARIO]).await;
    // Long enough for the departure ahead of it to be handled first.
    let presence = "[presence]\nleave_seconds = 1\nreconnect_seconds = 3";
    let running = start(&pool, "party-moved-grace", presence, delay_resources).await;
    let [mut anna, mut bruno, mut carla, mut dario] = gather(&running, [ANNA, BRUNO, CARLA, DARIO]).await;
    join(&mut anna, &mut bruno, &mut [], &THREE[..2]).await;
    join(&mut anna, &mut carla, &mut [&mut bruno], &THREE).await;
    let four = [(0, ANNA), (1, BRUNO), (2, CARLA), (3, DARIO)];
    join(&mut anna, &mut dario, &mut [&mut bruno, &mut carla], &four).await;

    drop(carla);
    remove(&mut bruno, 1).await;

    let moved = [(0, ANNA), (1, CARLA), (2, DARIO)];
    expect_told(&mut anna, &moved).await;
    expect_told(&mut dario, &moved).await;
    let without_carla = [(0, ANNA), (1, DARIO)];
    expect_told(&mut anna, &without_carla).await;
    expect_told(&mut dario, &without_carla).await;
}

#[sqlx::test]
async fn a_member_can_remove_no_one_but_itself(pool: PgPool) {
    let (_running, mut players) = three(&pool, "party-member-expels").await;

    for place in [0, 2, 4, 200] {
        remove(&mut players[1], place).await;
    }

    expect_party(&mut players[1], &THREE).await;
    for player in &mut players {
        expect_party(player, &THREE).await;
    }
}

#[sqlx::test]
async fn expelling_an_empty_place_changes_nothing(pool: PgPool) {
    let (_running, mut players) = three(&pool, "party-empty-place").await;

    for place in [3, 4, 5, 255] {
        remove(&mut players[0], place).await;
    }

    for player in &mut players {
        expect_party(player, &THREE).await;
    }
}

#[sqlx::test]
async fn a_member_who_is_not_the_leader_cannot_invite(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO, CARLA]).await;
    let running = run(&pool, "party-member-invites").await;
    let [mut anna, mut bruno, mut carla] = gather(&running, [ANNA, BRUNO, CARLA]).await;
    join(&mut anna, &mut bruno, &mut [], &THREE[..2]).await;

    invite(&mut bruno, carla.key).await;

    assert_eq!(told(&mut bruno).await.as_bytes(), result(0));
    expect_party(&mut bruno, &THREE[..2]).await;
    expect_party(&mut carla, &[]).await;
    join(&mut anna, &mut carla, &mut [&mut bruno], &THREE).await;
}

#[sqlx::test]
async fn a_disconnected_member_keeps_its_place_and_is_told_the_party_on_return(pool: PgPool) {
    let (running, [mut anna, bruno, _carla]) = three(&pool, "party-reconnect").await;
    drop(bruno);
    expect_party(&mut anna, &THREE).await;

    let (mut bruno, mut told_on_entry) = come_back(&running, BRUNO, &["Anna", "Carla"]).await;

    if told_on_entry.is_empty() {
        told_on_entry.push(told(&mut bruno).await);
    }
    assert_eq!(told_on_entry[0].as_bytes(), list_of(&THREE));
    remove(&mut bruno, 1).await;
    expect_ended(&mut bruno).await;
}

#[sqlx::test]
async fn a_member_who_does_not_come_back_within_the_grace_loses_its_place(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO, CARLA]).await;
    let running = run_with_short_grace(&pool, "party-grace-over").await;
    let [mut anna, bruno, mut carla] = three_in(&running).await;

    drop(bruno);

    expect_told(&mut anna, &WITHOUT_BRUNO).await;
    expect_told(&mut carla, &WITHOUT_BRUNO).await;
}

/// Asks to go back to the selection. The end of the party has to arrive before the world lets it.
async fn to_the_selection(player: &mut Player) {
    let leave = Packet::encrypted_short(0xf1, &[2, 1]).unwrap();
    player.client.send(leave).await;
    let mut packet = player.client.receive().await;
    while packet.code() != 0xf1 && !PARTY_CODES.contains(&packet.code()) {
        packet = player.client.receive().await;
    }
    assert_eq!(packet.as_bytes(), ENDED);
    loop {
        let packet = player.client.receive().await;
        assert!(!PARTY_CODES.contains(&packet.code()), "{packet:?}");
        if packet.code() == 0xf1 {
            return;
        }
    }
}

/// Picks the character again and waits to be in the world.
async fn enter_again(player: &mut Player, who: Who) {
    player.client.send(Packet::short(0xf3, &[0]).unwrap()).await;
    while player.client.receive().await.code() != 0xf3 {}
    player.select(who.name).await;
    loop {
        if is_entry(&player.client.receive().await) {
            return;
        }
    }
}

#[sqlx::test]
async fn going_back_to_the_selection_gives_up_the_place(pool: PgPool) {
    let (_running, [mut anna, mut bruno, mut carla]) = three(&pool, "party-selection").await;

    to_the_selection(&mut bruno).await;

    expect_told(&mut anna, &WITHOUT_BRUNO).await;
    expect_told(&mut carla, &WITHOUT_BRUNO).await;
    enter_again(&mut bruno, BRUNO).await;
    expect_party(&mut bruno, &[]).await;
}

#[sqlx::test]
async fn the_leader_going_back_to_the_selection_dissolves_the_party(pool: PgPool) {
    let (_running, [mut anna, mut bruno, mut carla]) = three(&pool, "party-leader-selection").await;

    to_the_selection(&mut anna).await;

    expect_ended(&mut bruno).await;
    expect_ended(&mut carla).await;
    enter_again(&mut anna, ANNA).await;
    expect_party(&mut anna, &[]).await;
    invite(&mut bruno, carla.key).await;
    assert_eq!(told(&mut carla).await.as_bytes(), invitation_from(bruno.key));
}

/// Anna leads Bruno and has invited Carla.
async fn a_party_with_a_pending_invitation(pool: &PgPool, label: &str) -> (Running, [Player; 3]) {
    seed_all(pool, &[ANNA, BRUNO, CARLA]).await;
    let running = run(pool, label).await;
    let [mut anna, mut bruno, mut carla] = gather(&running, [ANNA, BRUNO, CARLA]).await;
    join(&mut anna, &mut bruno, &mut [], &THREE[..2]).await;
    invite(&mut anna, carla.key).await;
    assert_eq!(told(&mut carla).await.as_bytes(), invitation_from(anna.key));
    (running, [anna, bruno, carla])
}

async fn expect_ended_for_both(anna: &mut Player, bruno: &mut Player) {
    assert_eq!(told_after_results(anna).await.as_bytes(), ENDED);
    assert_eq!(told_after_results(bruno).await.as_bytes(), ENDED);
}

async fn expect_the_invitation_void(carla: &mut Player, inviter: [u8; 2]) {
    assert_eq!(told(carla).await.as_bytes(), result(0));
    accept(carla, inviter).await;
    expect_party_after_results(carla, &[]).await;
}

/// The invitation of Carla is pending when the member in the given place leaves.
async fn an_invitation_of_a_party_that_dissolves(pool: &PgPool, label: &str, leaving: u8) {
    let (_running, [mut anna, mut bruno, mut carla]) = a_party_with_a_pending_invitation(pool, label).await;

    let leaver = if leaving == 0 { &mut anna } else { &mut bruno };
    remove(leaver, leaving).await;

    expect_ended_for_both(&mut anna, &mut bruno).await;
    expect_the_invitation_void(&mut carla, anna.key).await;
    expect_party_after_results(&mut anna, &[]).await;
    expect_party_after_results(&mut bruno, &[]).await;
}

#[sqlx::test]
async fn an_invitation_is_cancelled_when_the_inviting_leader_leaves_the_party(pool: PgPool) {
    an_invitation_of_a_party_that_dissolves(&pool, "party-leader-invite-cancel", 0).await;
}

#[sqlx::test]
async fn an_invitation_is_cancelled_when_the_only_other_member_leaves(pool: PgPool) {
    an_invitation_of_a_party_that_dissolves(&pool, "party-member-invite-cancel", 1).await;
}

async fn wait_until_out_of_the_world(pool: &PgPool, account: &str) {
    tokio::time::timeout(WAIT, async {
        loop {
            let open: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM account_sessions
                 JOIN accounts ON accounts.id = account_sessions.account_id
                 WHERE accounts.login_name = $1",
            )
            .bind(account)
            .fetch_one(pool)
            .await
            .unwrap();
            if open == 0 {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the world closes the session once the grace is over");
}

#[sqlx::test]
async fn a_member_who_returns_after_the_grace_has_no_party(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO, CARLA]).await;
    let running = run_with_short_grace(&pool, "party-return-late").await;
    let [mut anna, bruno, mut carla] = three_in(&running).await;
    drop(bruno);
    expect_told(&mut anna, &WITHOUT_BRUNO).await;
    expect_told(&mut carla, &WITHOUT_BRUNO).await;
    wait_until_out_of_the_world(&pool, "Second").await;

    let (mut bruno, told_on_entry) = come_back(&running, BRUNO, &["Anna", "Carla"]).await;

    assert!(told_on_entry.is_empty(), "{told_on_entry:?}");
    expect_party(&mut bruno, &[]).await;
}
