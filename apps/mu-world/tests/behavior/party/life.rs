//! The life of the whole party, told to each member again and again.

use protocol::Packet;
use sqlx::PgPool;

use super::table::{
    ANNA, BRUNO, CARLA, DARIO, ENDED, Who, accept, gather, invitation_from, invite, remove, run, seed_all, told,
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

#[sqlx::test]
async fn each_life_keeps_the_place_of_its_member_after_another_leaves(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO, CARLA]).await;
    halve_life(&pool, CARLA).await;
    let running = run(&pool, "party-life-places").await;
    let [mut anna, mut bruno, mut carla] = gather(&running, [ANNA, BRUNO, CARLA]).await;
    group(&mut anna, &mut bruno).await;
    group(&mut anna, &mut carla).await;

    remove(&mut bruno, 1).await;

    assert_eq!(told(&mut anna).await.code(), PARTY_LIST);
    assert_eq!(next_life(&mut anna).await, [0xc1, 6, PARTY_LIFE, 2, 0x0a, 0x25]);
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
