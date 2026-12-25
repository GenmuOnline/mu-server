//! What a pending invitation, the view, the world's rules and a departure allow of a party.

use protocol::Packet;
use sqlx::PgPool;

use super::table::{
    ANNA, BRUNO, CARLA, Who, edit_profile, expect_party, gather, invitation_from, invite, refuse, run_edited, seed_all,
    told,
};
use crate::characters::Generation;
use crate::program::Running;
use crate::world::Player;

// A cell beside the shop of Lorencia.
const SHOPPER: Who = ANNA.at([116, 141]);
const FRIEND: Who = BRUNO.at([116, 141]);
const THIRD: Who = CARLA.at([116, 141]);
const SHOP: u16 = 1;
const TRADE_INVITATION: u8 = 0x36;
const NPC_ANSWER: u8 = 0x30;

/// A world where no invitation can expire while a test runs.
async fn patient_world(pool: &PgPool, label: &str, presence: &str) -> (Generation, Running) {
    run_edited(pool, label, presence, |generation| {
        edit_profile(generation, "invitation_seconds = 5", "invitation_seconds = 3600");
    })
    .await
}

async fn talk_to_shop(player: &mut Player) {
    let talk = Packet::encrypted_short(0x30, &SHOP.to_be_bytes()).unwrap();
    player.client.send(talk).await;
}

async fn close_shop(player: &mut Player) {
    player.client.send(Packet::short(0x31, &[]).unwrap()).await;
}

async fn ask_to_trade(player: &mut Player, key: [u8; 2]) {
    let request = Packet::encrypted_short(TRADE_INVITATION, &key).unwrap();
    player.client.send(request).await;
}

async fn next_of(player: &mut Player, code: u8) -> Packet {
    loop {
        let packet = player.client.receive().await;
        if packet.code() == code {
            return packet;
        }
    }
}

/// Asks for the party list and reads up to it: everything the world had queued before comes first.
async fn hears_nothing_of(player: &mut Player, code: u8) {
    player.client.send(Packet::short(0x42, &[]).unwrap()).await;
    loop {
        let packet = player.client.receive().await;
        assert_ne!(packet.code(), code, "{packet:?}");
        if packet.code() == 0x42 {
            return;
        }
    }
}

/// Shopper has invited Friend, who has not answered.
async fn pending(pool: &PgPool, label: &str) -> (Generation, Running, [Player; 3]) {
    seed_all(pool, &[SHOPPER, FRIEND, THIRD]).await;
    let (generation, running) = patient_world(pool, label, "").await;
    let [mut shopper, mut friend, third] = gather(&running, [SHOPPER, FRIEND, THIRD]).await;
    invite(&mut shopper, friend.key).await;
    assert_eq!(told(&mut friend).await.as_bytes(), invitation_from(shopper.key));
    (generation, running, [shopper, friend, third])
}

#[sqlx::test]
async fn neither_side_of_a_pending_invitation_can_trade(pool: PgPool) {
    let (_generation, _running, [mut shopper, mut friend, mut third]) = pending(&pool, "party-no-trade").await;

    for busy in [&mut shopper, &mut friend] {
        ask_to_trade(&mut third, busy.key).await;
        hears_nothing_of(&mut third, TRADE_INVITATION).await;
        hears_nothing_of(busy, TRADE_INVITATION).await;
        ask_to_trade(busy, third.key).await;
        hears_nothing_of(busy, TRADE_INVITATION).await;
        hears_nothing_of(&mut third, TRADE_INVITATION).await;
    }
    refuse(&mut friend, shopper.key).await;
    assert_eq!(told(&mut shopper).await.code(), 0x41);

    for free in [&mut shopper, &mut friend] {
        ask_to_trade(&mut third, free.key).await;
        next_of(free, TRADE_INVITATION).await;
        free.client.send(Packet::short(0x37, &[0]).unwrap()).await;
        next_of(&mut third, 0x37).await;
    }
}

#[sqlx::test]
async fn neither_side_of_a_pending_invitation_can_open_a_shop(pool: PgPool) {
    let (_generation, _running, [mut shopper, mut friend, _third]) = pending(&pool, "party-no-shop").await;

    for busy in [&mut shopper, &mut friend] {
        talk_to_shop(busy).await;
        hears_nothing_of(busy, NPC_ANSWER).await;
    }
    refuse(&mut friend, shopper.key).await;
    assert_eq!(told(&mut shopper).await.code(), 0x41);

    for free in [&mut shopper, &mut friend] {
        talk_to_shop(free).await;
        next_of(free, NPC_ANSWER).await;
        close_shop(free).await;
    }
}
