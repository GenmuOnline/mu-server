//! Leaving, being expelled, and what keeps or loses a place in a party.

use protocol::Packet;
use sqlx::PgPool;

use super::table::{
    ANNA, BRUNO, CARLA, DARIO, ENDED, Who, come_back, expect_party, expect_told, gather, invitation_from, invite, join,
    list_of, remove, run, run_with_short_grace, seed_all, told,
};
use crate::program::Running;
use crate::world::Player;

const THREE: [(u8, Who); 3] = [(0, ANNA), (1, BRUNO), (2, CARLA)];
const WITHOUT_BRUNO: [(u8, Who); 2] = [(0, ANNA), (2, CARLA)];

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
async fn a_member_who_leaves_three_keeps_the_others_in_their_places(pool: PgPool) {
    let (_running, [mut anna, mut bruno, mut carla]) = three(&pool, "party-member-leaves").await;

    remove(&mut bruno, 1).await;

    expect_ended(&mut bruno).await;
    expect_told(&mut anna, &WITHOUT_BRUNO).await;
    expect_told(&mut carla, &WITHOUT_BRUNO).await;
    expect_party(&mut bruno, &[]).await;
}

#[sqlx::test]
async fn the_leader_expels_a_member_and_the_next_guest_takes_the_free_place(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO, CARLA, DARIO]).await;
    let running = run(&pool, "party-expel").await;
    let [mut anna, mut bruno, mut carla, mut dario] = gather(&running, [ANNA, BRUNO, CARLA, DARIO]).await;
    join(&mut anna, &mut bruno, &mut [], &THREE[..2]).await;
    join(&mut anna, &mut carla, &mut [&mut bruno], &THREE).await;

    remove(&mut anna, 1).await;

    expect_ended(&mut bruno).await;
    expect_told(&mut anna, &WITHOUT_BRUNO).await;
    expect_told(&mut carla, &WITHOUT_BRUNO).await;
    let refilled = [(0, ANNA), (1, DARIO), (2, CARLA)];
    join(&mut anna, &mut dario, &mut [&mut carla], &refilled).await;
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
    bruno.client.send(Packet::short(0x42, &[]).unwrap()).await;
    // A refusal may be told to the member first.
    while told(&mut bruno).await.code() != 0x42 {}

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

/// Asks to go back to the selection and waits for the world to let it.
async fn to_the_selection(player: &mut Player) {
    let leave = Packet::encrypted_short(0xf1, &[2, 1]).unwrap();
    player.client.send(leave).await;
    while player.client.receive().await.code() != 0xf1 {}
}

/// Picks the character again and waits to be in the world.
async fn enter_again(player: &mut Player, who: Who) {
    player.client.send(Packet::short(0xf3, &[0]).unwrap()).await;
    while player.client.receive().await.code() != 0xf3 {}
    player.select(who.name).await;
    loop {
        let packet = player.client.receive().await;
        if packet.code() == 0xf3 && packet.body().first() == Some(&3) {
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
