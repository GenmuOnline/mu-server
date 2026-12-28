//! The life of the whole party, told to each member again and again.

use protocol::Packet;
use sqlx::PgPool;

use super::table::{
    ANNA, BRUNO, CARLA, DARIO, ENDED, Who, accept, come_back, gather, invitation_from, invite, list_with_life, remove,
    run, seed_all, told,
};
use crate::support::WAIT;
use crate::world::Player;

const PARTY_LIFE: u8 = 0x44;
const PARTY_LIST: u8 = 0x42;

/// Leaves a knight with half of its 110 life.
async fn halve_life(pool: &PgPool, person: Who) {
    sqlx::query("UPDATE characters SET current_health = 55 WHERE name = $1")
        .bind(person.name)
        .execute(pool)
        .await
        .unwrap();
}

/// Forms or enlarges a party, and returns once both sides hold the new list.
async fn group(leader: &mut Player, guest: &mut Player) {
    invite(leader, guest.key).await;
    assert_eq!(told(guest).await.as_bytes(), invitation_from(leader.key));
    accept(guest, leader.key).await;
    assert_eq!(told(leader).await.code(), PARTY_LIST);
    assert_eq!(told(guest).await.code(), PARTY_LIST);
}

async fn next_life(player: &mut Player) -> Vec<u8> {
    let next = async {
        loop {
            let packet = player.client.receive().await;
            if packet.code() == PARTY_LIFE {
                return packet.as_bytes().to_vec();
            }
        }
    };
    tokio::time::timeout(WAIT, next).await.expect("the life of the party")
}

/// Asks for the party list and reads up to it: any life queued before would come first.
async fn hears_no_life(player: &mut Player) {
    player.client.send(Packet::short(PARTY_LIST, &[]).unwrap()).await;
    loop {
        let packet = player.client.receive().await;
        assert_ne!(packet.code(), PARTY_LIFE, "{packet:?}");
        if packet.code() == PARTY_LIST {
            return;
        }
    }
}

#[sqlx::test]
async fn every_member_hears_the_life_of_the_whole_party_again_and_again(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO, CARLA]).await;
    halve_life(&pool, BRUNO).await;
    let running = run(&pool, "party-life").await;
    let [mut anna, mut bruno, mut carla] = gather(&running, [ANNA, BRUNO, CARLA]).await;

    group(&mut anna, &mut bruno).await;

    // Anna in place 0 with all ten tenths, Bruno in place 1 with five.
    let life = [0xc1, 6, PARTY_LIFE, 2, 0x0a, 0x15];
    for _round in 0..2 {
        assert_eq!(next_life(&mut anna).await, life);
        assert_eq!(next_life(&mut bruno).await, life);
    }
    hears_no_life(&mut carla).await;
}

/// Carla, with half its life, is third until Bruno leaves and second afterwards.
const HURT_AFTER_BRUNO: [(u8, Who, u32, u32); 2] = [(0, ANNA, 110, 110), (1, CARLA, 55, 110)];

async fn expect_list(player: &mut Player, members: &[(u8, Who, u32, u32)]) {
    assert_eq!(told(player).await.as_bytes(), list_with_life(members));
}

/// Anna leads Bruno and Carla, and Bruno has left.
async fn bruno_leaves(anna: &mut Player, bruno: &mut Player, carla: &mut Player) {
    remove(bruno, 1).await;
    assert_eq!(told(bruno).await.as_bytes(), ENDED);
    expect_list(anna, &HURT_AFTER_BRUNO).await;
    expect_list(carla, &HURT_AFTER_BRUNO).await;
}

#[sqlx::test]
async fn list_and_life_number_the_members_alike_after_a_departure_and_a_new_entry(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO, CARLA, DARIO]).await;
    halve_life(&pool, CARLA).await;
    let running = run(&pool, "party-life-places").await;
    let [mut anna, mut bruno, mut carla, mut dario] = gather(&running, [ANNA, BRUNO, CARLA, DARIO]).await;
    group(&mut anna, &mut bruno).await;
    group(&mut anna, &mut carla).await;
    assert_eq!(told(&mut bruno).await.code(), PARTY_LIST);

    bruno_leaves(&mut anna, &mut bruno, &mut carla).await;

    let life = [0xc1, 6, PARTY_LIFE, 2, 0x0a, 0x15];
    assert_eq!(next_life(&mut anna).await, life);
    assert_eq!(next_life(&mut carla).await, life);

    // A free place.
    remove(&mut anna, 2).await;
    invite(&mut anna, dario.key).await;
    assert_eq!(told(&mut dario).await.as_bytes(), invitation_from(anna.key));
    accept(&mut dario, anna.key).await;

    let list = [(0, ANNA, 110, 110), (1, CARLA, 55, 110), (2, DARIO, 110, 110)];
    let life = [0xc1, 7, PARTY_LIFE, 3, 0x0a, 0x15, 0x2a];
    for member in [&mut anna, &mut carla, &mut dario] {
        expect_list(member, &list).await;
        assert_eq!(next_life(member).await, life);
    }

    // Carla is expelled by its new place, and Dario moves up into it.
    remove(&mut anna, 1).await;

    assert_eq!(told(&mut carla).await.as_bytes(), ENDED);
    let list = [(0, ANNA, 110, 110), (1, DARIO, 110, 110)];
    let life = [0xc1, 6, PARTY_LIFE, 2, 0x0a, 0x1a];
    for member in [&mut anna, &mut dario] {
        expect_list(member, &list).await;
        assert_eq!(next_life(member).await, life);
    }
    hears_no_life(&mut carla).await;
}

#[sqlx::test]
async fn a_member_moved_up_while_disconnected_returns_to_its_new_place(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO, CARLA]).await;
    halve_life(&pool, CARLA).await;
    let running = run(&pool, "party-life-return").await;
    let [mut anna, mut bruno, mut carla] = gather(&running, [ANNA, BRUNO, CARLA]).await;
    group(&mut anna, &mut bruno).await;
    group(&mut anna, &mut carla).await;

    drop(carla);
    remove(&mut bruno, 1).await;
    expect_list(&mut anna, &HURT_AFTER_BRUNO).await;
    let (mut carla, told_on_entry) = come_back(&running, CARLA, &["Anna", "Bruno"]).await;

    match told_on_entry.first() {
        Some(list) => assert_eq!(list.as_bytes(), list_with_life(&HURT_AFTER_BRUNO)),
        None => expect_list(&mut carla, &HURT_AFTER_BRUNO).await,
    }
    let life = [0xc1, 6, PARTY_LIFE, 2, 0x0a, 0x15];
    assert_eq!(next_life(&mut carla).await, life);
    remove(&mut carla, 1).await;
    assert_eq!(told(&mut carla).await.as_bytes(), ENDED);
    assert_eq!(told(&mut anna).await.as_bytes(), ENDED);
}

#[sqlx::test]
async fn a_dissolved_party_hears_no_more_life(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO, CARLA, DARIO]).await;
    let running = run(&pool, "party-life-ended").await;
    let [mut anna, mut bruno, mut carla, mut dario] = gather(&running, [ANNA, BRUNO, CARLA, DARIO]).await;
    group(&mut anna, &mut bruno).await;
    group(&mut carla, &mut dario).await;

    remove(&mut bruno, 1).await;

    assert_eq!(told(&mut anna).await.as_bytes(), ENDED);
    assert_eq!(told(&mut bruno).await.as_bytes(), ENDED);
    // Two rounds of the other party show that the world kept telling life.
    next_life(&mut carla).await;
    next_life(&mut carla).await;
    hears_no_life(&mut anna).await;
    hears_no_life(&mut bruno).await;
}

#[sqlx::test]
async fn a_hidden_member_keeps_its_name_but_has_empty_party_values(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO]).await;
    halve_life(&pool, BRUNO).await;
    sqlx::query("UPDATE characters SET staff_role = 'game_master' WHERE name = 'Bruno'")
        .execute(&pool)
        .await
        .unwrap();
    let running = run(&pool, "party-hidden-member").await;
    let [mut anna, mut bruno] = gather(&running, [ANNA, BRUNO]).await;
    group(&mut anna, &mut bruno).await;
    bruno
        .client
        .send(Packet::short(0, b"Bruno\0\0\0\0\0/hide\0").unwrap())
        .await;
    loop {
        if bruno.client.receive().await.code() == 0x0d {
            break;
        }
    }
    loop {
        if anna.client.receive().await.code() == 0x14 {
            break;
        }
    }
    anna.client.send(Packet::short(PARTY_LIST, &[]).unwrap()).await;
    expect_list(&mut anna, &[(0, ANNA, 110, 110), (1, BRUNO.at([0, 0]), 0, 0)]).await;
    bruno.step_east(BRUNO.cell, false).await;
    bruno.sees_move(bruno.key, [179, 117], 0x70).await;
    anna.client.send(Packet::short(PARTY_LIST, &[]).unwrap()).await;
    expect_list(&mut anna, &[(0, ANNA, 110, 110), (1, BRUNO.at([0, 0]), 0, 0)]).await;
    assert_eq!(next_life(&mut anna).await, [0xc1, 6, PARTY_LIFE, 2, 0x0a, 0x10]);
}
