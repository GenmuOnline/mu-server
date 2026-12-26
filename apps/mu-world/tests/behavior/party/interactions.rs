//! What a pending invitation, the view, the world's rules and a departure allow of a party.

use protocol::Packet;
use sqlx::PgPool;

use super::table::{
    ANNA, BRUNO, CARLA, Who, accept, edit_profile, expect_party, gather, invitation_from, invite, refuse, result,
    run_edited, seed_all, told,
};
use crate::characters::Generation;
use crate::program::Running;
use crate::world::Player;

// A cell beside the shop of Lorencia.
const SHOPPER: Who = ANNA.at([116, 141]);
const FRIEND: Who = BRUNO.at([116, 141]);
const THIRD: Who = CARLA.at([116, 141]);
const SHOP: u16 = 1;
const VAULT: u16 = 2;
const TRADE_INVITATION: u8 = 0x36;
const NPC_ANSWER: u8 = 0x30;

/// A world where no invitation can expire while a test runs.
async fn patient_world(pool: &PgPool, label: &str, presence: &str) -> (Generation, Running) {
    run_edited(pool, label, presence, |generation| {
        edit_profile(generation, "invitation_seconds = 5", "invitation_seconds = 3600");
        keep_the_shops(generation);
    })
    .await
}

// A copied generation starts with no NPCs or shops.
fn keep_the_shops(generation: &Generation) {
    let npcs = include_str!("../../../../../generations/season-1/content/npcs.toml");
    let shops = include_str!("../../../../../generations/season-1/content/shops.toml");
    generation.write("content/npcs.toml", npcs);
    generation.write("content/shops.toml", shops);
}

async fn talk_to(player: &mut Player, npc: u16) {
    let talk = Packet::encrypted_short(0x30, &npc.to_be_bytes()).unwrap();
    player.client.send(talk).await;
}

async fn talk_to_shop(player: &mut Player) {
    talk_to(player, SHOP).await;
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

// With a view of two cells, everyone sees everyone until the inviter walks two cells east.
const WALKER: Who = ANNA;
const STAYER: Who = BRUNO.at([177, 117]);
const WITNESS: Who = CARLA.at([179, 116]);

fn narrow_the_view(generation: &Generation) {
    let maps = include_str!("../../../../../generations/season-1/content/maps.toml");
    assert!(maps.contains("view_cells = 15"), "the maps no longer declare that view");
    generation.write("content/maps.toml", &maps.replace("view_cells = 15", "view_cells = 2"));
}

async fn sees_leaving(player: &mut Player, [high, low]: [u8; 2]) {
    loop {
        let packet = next_of(player, 0x14).await;
        if packet.as_bytes()[4..].chunks_exact(2).any(|key| key == [high, low]) {
            return;
        }
    }
}

/// Both are free when another invitation reaches them instead of being answered as busy.
async fn is_free_to_be_invited(by: &mut Player, guest: &mut Player) {
    invite(by, guest.key).await;
    assert_eq!(told(guest).await.as_bytes(), invitation_from(by.key));
    refuse(guest, by.key).await;
    assert_eq!(told(by).await.as_bytes(), result(1));
}

#[sqlx::test]
async fn accepting_after_the_inviter_walked_out_of_view_forms_no_party(pool: PgPool) {
    seed_all(&pool, &[WALKER, STAYER, WITNESS]).await;
    let (_generation, running) = run_edited(&pool, "party-walked-away", "", |generation| {
        narrow_the_view(generation);
        edit_profile(generation, "invitation_seconds = 5", "invitation_seconds = 3600");
    })
    .await;
    let [mut walker, mut stayer, mut witness] = gather(&running, [WALKER, STAYER, WITNESS]).await;
    invite(&mut walker, stayer.key).await;
    assert_eq!(told(&mut stayer).await.as_bytes(), invitation_from(walker.key));
    let [x, y] = WALKER.cell;
    let two_east = Packet::short(0xd3, &[x, y, 0x72, 0x33]).unwrap();
    walker.client.send(two_east).await;
    sees_leaving(&mut stayer, walker.key).await;

    accept(&mut stayer, walker.key).await;

    assert_eq!(told(&mut stayer).await.as_bytes(), result(3));
    assert_eq!(told(&mut walker).await.as_bytes(), result(0));
    expect_party(&mut walker, &[]).await;
    expect_party(&mut stayer, &[]).await;
    is_free_to_be_invited(&mut witness, &mut walker).await;
    is_free_to_be_invited(&mut witness, &mut stayer).await;
}

#[sqlx::test]
async fn a_world_that_declares_no_party_rules_denies_invitations(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO]).await;
    let rules = "[party]\nmax_members = 5\nmax_level_difference = 130\ninvitation_seconds = 5\n\
        life_interval_milliseconds = 1000\nexperience_range = 10\n";
    let (_generation, running) = run_edited(&pool, "party-undeclared", "", |generation| {
        edit_profile(generation, rules, "");
    })
    .await;
    let [mut anna, mut bruno] = gather(&running, [ANNA, BRUNO]).await;

    invite(&mut anna, bruno.key).await;

    assert_eq!(told(&mut anna).await.as_bytes(), result(1));
    expect_party(&mut anna, &[]).await;
    expect_party(&mut bruno, &[]).await;
}

// Long enough that the departure is still counting down when the test ends.
const SLOW_EXIT: &str = "[presence]\nleave_seconds = 600";

/// Asks to leave and waits for the first notice of the countdown.
async fn start_leaving(player: &mut Player) {
    let leave = Packet::encrypted_short(0xf1, &[2, 1]).unwrap();
    player.client.send(leave).await;
    next_of(player, 0x0d).await;
}

#[sqlx::test]
async fn an_invitation_made_while_leaving_is_ignored(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO]).await;
    let (_generation, running) = patient_world(&pool, "party-leaver-invites", SLOW_EXIT).await;
    let [mut anna, mut bruno] = gather(&running, [ANNA, BRUNO]).await;
    start_leaving(&mut anna).await;

    invite(&mut anna, bruno.key).await;

    expect_party(&mut anna, &[]).await;
    expect_party(&mut bruno, &[]).await;
}

#[sqlx::test]
async fn an_invitation_cannot_be_accepted_while_leaving_but_can_be_declined(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO]).await;
    let (_generation, running) = patient_world(&pool, "party-leaver-answers", SLOW_EXIT).await;
    let [mut anna, mut bruno] = gather(&running, [ANNA, BRUNO]).await;
    invite(&mut anna, bruno.key).await;
    assert_eq!(told(&mut bruno).await.as_bytes(), invitation_from(anna.key));
    start_leaving(&mut bruno).await;

    accept(&mut bruno, anna.key).await;
    refuse(&mut bruno, anna.key).await;

    // Had the acceptance counted, the leader would hear of the party before any refusal.
    assert_eq!(told(&mut anna).await.as_bytes(), result(1));
    expect_party(&mut anna, &[]).await;
}

/// Neither may invite the other while `holder` has a window open.
async fn can_neither_invite_nor_be_invited(holder: &mut Player, other: &mut Player) {
    invite(holder, other.key).await;
    assert_eq!(told(holder).await.as_bytes(), result(0));
    expect_party(other, &[]).await;
    invite(other, holder.key).await;
    assert_eq!(told(other).await.as_bytes(), result(0));
    expect_party(holder, &[]).await;
}

#[sqlx::test]
async fn an_open_shop_keeps_its_customer_out_of_invitations_until_it_closes(pool: PgPool) {
    seed_all(&pool, &[SHOPPER, FRIEND]).await;
    let (_generation, running) = patient_world(&pool, "party-open-shop", "").await;
    let [mut shopper, mut friend] = gather(&running, [SHOPPER, FRIEND]).await;
    talk_to_shop(&mut shopper).await;
    next_of(&mut shopper, NPC_ANSWER).await;

    can_neither_invite_nor_be_invited(&mut shopper, &mut friend).await;

    close_shop(&mut shopper).await;
    // Answered after the closing, so the other cannot invite ahead of it.
    expect_party(&mut shopper, &[]).await;
    is_free_to_be_invited(&mut friend, &mut shopper).await;
}

#[sqlx::test]
async fn an_open_vault_keeps_its_owner_out_of_invitations_until_it_closes(pool: PgPool) {
    let owner = ANNA.at([147, 145]);
    let neighbor = BRUNO.at([148, 145]);
    seed_all(&pool, &[owner, neighbor]).await;
    let (_generation, running) = patient_world(&pool, "party-open-vault", "").await;
    let [mut owner, mut neighbor] = gather(&running, [owner, neighbor]).await;
    talk_to(&mut owner, VAULT).await;
    // The last packet of an opening vault.
    next_of(&mut owner, 0x83).await;

    can_neither_invite_nor_be_invited(&mut owner, &mut neighbor).await;

    owner.client.send(Packet::short(0x82, &[]).unwrap()).await;
    next_of(&mut owner, 0x82).await;
    is_free_to_be_invited(&mut neighbor, &mut owner).await;
}
