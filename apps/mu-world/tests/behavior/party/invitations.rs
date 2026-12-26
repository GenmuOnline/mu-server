//! What becomes of an invitation that cannot, or does not, make a party.

use protocol::Packet;
use sqlx::PgPool;

use super::table::{
    ANNA, BRUNO, CARLA, DARIO, ELENA, FABIO, GINA, accept, come_back, expect_party, expect_party_after_results,
    expect_told, gather, invitation_from, invite, join, joined_notice, list_of, list_with_maximums, refuse, result,
    run, run_with_short_invitations, seed_all, told,
};
use crate::program::Running;
use crate::world::Player;

async fn set_level(pool: &PgPool, name: &str, level: i32) {
    sqlx::query("UPDATE characters SET level = $1 WHERE name = $2")
        .bind(level)
        .bind(name)
        .execute(pool)
        .await
        .unwrap();
}

async fn expect_result(player: &mut Player, code: u8) {
    assert_eq!(told(player).await.as_bytes(), result(code));
}

async fn expect_invitation(guest: &mut Player, leader: [u8; 2]) {
    assert_eq!(told(guest).await.as_bytes(), invitation_from(leader));
}

#[sqlx::test]
async fn a_refused_invitation_leaves_both_without_a_party_and_can_be_repeated(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO]).await;
    let running = run(&pool, "party-refused").await;
    let [mut anna, mut bruno] = gather(&running, [ANNA, BRUNO]).await;
    invite(&mut anna, bruno.key).await;
    expect_invitation(&mut bruno, anna.key).await;

    refuse(&mut bruno, anna.key).await;

    expect_result(&mut anna, 1).await;
    expect_party(&mut anna, &[]).await;
    expect_party(&mut bruno, &[]).await;
    join(&mut anna, &mut bruno, &mut [], &[(0, ANNA), (1, BRUNO)]).await;
}

#[sqlx::test]
async fn inviting_oneself_a_stranger_out_of_view_or_nobody_is_answered_unavailable(pool: PgPool) {
    seed_all(&pool, &[ANNA, GINA]).await;
    let running = run(&pool, "party-unavailable").await;
    let [mut anna, mut gina] = gather(&running, [ANNA, GINA]).await;

    for target in [anna.key, gina.key, [0x7f, 0xff]] {
        invite(&mut anna, target).await;
        expect_result(&mut anna, 3).await;
    }

    expect_party(&mut anna, &[]).await;
    expect_party(&mut gina, &[]).await;
}

#[sqlx::test]
async fn a_player_who_already_has_a_party_cannot_be_invited(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO, CARLA]).await;
    let running = run(&pool, "party-taken").await;
    let [mut anna, mut bruno, mut carla] = gather(&running, [ANNA, BRUNO, CARLA]).await;
    let party = [(0, ANNA), (1, BRUNO)];
    join(&mut anna, &mut bruno, &mut [], &party).await;

    invite(&mut carla, bruno.key).await;

    expect_result(&mut carla, 4).await;
    expect_party(&mut bruno, &party).await;
    expect_party(&mut carla, &[]).await;
}

#[sqlx::test]
async fn a_difference_of_131_levels_is_refused(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO]).await;
    set_level(&pool, "Bruno", 132).await;
    let running = run(&pool, "party-level-131").await;
    let [mut anna, mut bruno] = gather(&running, [ANNA, BRUNO]).await;

    invite(&mut anna, bruno.key).await;

    expect_result(&mut anna, 5).await;
    expect_party(&mut bruno, &[]).await;
}

#[sqlx::test]
async fn a_difference_of_130_levels_is_accepted(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO]).await;
    set_level(&pool, "Bruno", 131).await;
    let running = run(&pool, "party-level-130").await;
    let [mut anna, mut bruno] = gather(&running, [ANNA, BRUNO]).await;

    invite(&mut anna, bruno.key).await;

    expect_invitation(&mut bruno, anna.key).await;
    accept(&mut bruno, anna.key).await;
    // F18 and the seeded class: 110, plus 2 for each of the 130 levels over 1.
    let party = list_with_maximums(&[(0, ANNA, 110), (1, BRUNO, 370)]);
    assert_eq!(told(&mut anna).await.as_bytes(), party);
    assert_eq!(told(&mut bruno).await.as_bytes(), party);
}

#[sqlx::test]
async fn a_player_with_a_pending_invitation_is_busy_for_another(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO, CARLA]).await;
    let running = run(&pool, "party-busy").await;
    let [mut anna, mut bruno, mut carla] = gather(&running, [ANNA, BRUNO, CARLA]).await;
    invite(&mut anna, bruno.key).await;
    expect_invitation(&mut bruno, anna.key).await;

    invite(&mut carla, bruno.key).await;

    expect_result(&mut carla, 0).await;
    accept(&mut bruno, anna.key).await;
    let party = [(0, ANNA), (1, BRUNO)];
    expect_told(&mut anna, &party).await;
    expect_told(&mut bruno, &party).await;
}

#[sqlx::test]
async fn a_player_who_is_trading_is_busy_for_an_invitation(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO, CARLA]).await;
    let running = run(&pool, "party-while-trading").await;
    let [mut anna, mut bruno, mut carla] = gather(&running, [ANNA, BRUNO, CARLA]).await;
    let trade = Packet::encrypted_short(0x36, &bruno.key).unwrap();
    anna.client.send(trade).await;
    while bruno.client.receive().await.code() != 0x36 {}
    bruno.client.send(Packet::short(0x37, &[1]).unwrap()).await;
    while anna.client.receive().await.code() != 0x37 {}

    invite(&mut carla, bruno.key).await;

    expect_result(&mut carla, 0).await;
    expect_party(&mut carla, &[]).await;
}

#[sqlx::test]
async fn an_answer_naming_another_inviter_leaves_the_invitation_standing(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO, CARLA]).await;
    let running = run(&pool, "party-wrong-inviter").await;
    let [mut anna, mut bruno, mut carla] = gather(&running, [ANNA, BRUNO, CARLA]).await;
    invite(&mut anna, bruno.key).await;
    expect_invitation(&mut bruno, anna.key).await;

    refuse(&mut bruno, carla.key).await;
    accept(&mut bruno, carla.key).await;

    expect_party_after_results(&mut bruno, &[]).await;
    expect_party(&mut anna, &[]).await;
    expect_party(&mut carla, &[]).await;
    accept(&mut bruno, anna.key).await;
    expect_told(&mut anna, &[(0, ANNA), (1, BRUNO)]).await;
}

#[sqlx::test]
async fn the_inviter_is_answered_busy_when_the_invited_disconnects(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO]).await;
    let running = run(&pool, "party-invited-cut").await;
    let [mut anna, mut bruno] = gather(&running, [ANNA, BRUNO]).await;
    // The others keep seeing the old number while the place is held.
    let seen_as = bruno.key;
    invite(&mut anna, seen_as).await;
    expect_invitation(&mut bruno, anna.key).await;

    drop(bruno);

    expect_result(&mut anna, 0).await;
    let (mut bruno, _) = come_back(&running, BRUNO, &["Anna"]).await;
    accept(&mut bruno, anna.key).await;
    expect_party_after_results(&mut bruno, &[]).await;
    invite(&mut anna, seen_as).await;
    expect_invitation(&mut bruno, anna.key).await;
}

#[sqlx::test]
async fn the_invited_is_answered_busy_when_the_inviter_disconnects(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO]).await;
    let running = run(&pool, "party-inviter-cut").await;
    let [mut anna, mut bruno] = gather(&running, [ANNA, BRUNO]).await;
    let seen_as = anna.key;
    invite(&mut anna, bruno.key).await;
    expect_invitation(&mut bruno, seen_as).await;

    drop(anna);

    expect_result(&mut bruno, 0).await;
    accept(&mut bruno, seen_as).await;
    expect_party_after_results(&mut bruno, &[]).await;
}

#[sqlx::test]
async fn a_sixth_member_is_refused_when_it_accepts(pool: PgPool) {
    let people = [ANNA, BRUNO, CARLA, DARIO, ELENA, FABIO];
    seed_all(&pool, &people).await;
    let running = run(&pool, "party-full").await;
    let [mut anna, mut bruno, mut carla, mut dario, mut elena, mut fabio] = gather(&running, people).await;
    let mut party = vec![(0, ANNA), (1, BRUNO)];
    join(&mut anna, &mut bruno, &mut [], &party).await;
    party.push((2, CARLA));
    join(&mut anna, &mut carla, &mut [&mut bruno], &party).await;
    party.push((3, DARIO));
    join(&mut anna, &mut dario, &mut [&mut bruno, &mut carla], &party).await;
    party.push((4, ELENA));
    join(&mut anna, &mut elena, &mut [&mut bruno, &mut carla, &mut dario], &party).await;

    invite(&mut anna, fabio.key).await;
    expect_invitation(&mut fabio, anna.key).await;
    accept(&mut fabio, anna.key).await;

    expect_result(&mut fabio, 2).await;
    // The leader gets both the refusal and the list again, in either order.
    let mut told_to_the_leader = [told(&mut anna).await, told(&mut anna).await];
    told_to_the_leader.sort_by_key(Packet::code);
    assert_eq!(told_to_the_leader[0].as_bytes(), result(2));
    assert_eq!(told_to_the_leader[1].as_bytes(), list_of(&party));
    for member in [&mut bruno, &mut carla, &mut dario, &mut elena] {
        expect_told(member, &party).await;
    }
    expect_party(&mut fabio, &[]).await;
}

#[sqlx::test]
async fn an_expired_invitation_is_answered_busy_and_can_be_made_again(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO]).await;
    let (_generation, running) = run_with_short_invitations(&pool, "party-expiry").await;
    let [mut anna, mut bruno] = gather(&running, [ANNA, BRUNO]).await;
    invite(&mut anna, bruno.key).await;
    expect_invitation(&mut bruno, anna.key).await;

    expect_result(&mut anna, 0).await;

    accept(&mut bruno, anna.key).await;
    expect_party_after_results(&mut bruno, &[]).await;
    expect_party(&mut anna, &[]).await;
    join(&mut anna, &mut bruno, &mut [], &[(0, ANNA), (1, BRUNO)]).await;
}

#[sqlx::test]
async fn a_new_party_names_the_other_player_in_a_notice_before_the_list(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO]).await;
    let running = run(&pool, "party-notice").await;
    let [mut anna, mut bruno] = gather(&running, [ANNA, BRUNO]).await;
    invite(&mut anna, bruno.key).await;
    expect_invitation(&mut bruno, anna.key).await;

    accept(&mut bruno, anna.key).await;

    let party = list_of(&[(0, ANNA), (1, BRUNO)]);
    for (player, other) in [(&mut anna, BRUNO), (&mut bruno, ANNA)] {
        assert_eq!(player.client.receive().await.as_bytes(), joined_notice(other));
        assert_eq!(player.client.receive().await.as_bytes(), party);
    }
}

/// Anna has invited Bruno, who has answered with something that is neither yes nor no.
async fn answered_with_two(pool: &PgPool, label: &str) -> (Running, [Player; 2]) {
    seed_all(pool, &[ANNA, BRUNO]).await;
    let running = run(pool, label).await;
    let [mut anna, mut bruno] = gather(&running, [ANNA, BRUNO]).await;
    invite(&mut anna, bruno.key).await;
    expect_invitation(&mut bruno, anna.key).await;
    let [high, low] = anna.key;
    let answer = Packet::encrypted_short(0x41, &[2, high, low]).unwrap();
    bruno.client.send(answer).await;
    expect_party(&mut bruno, &[]).await;
    expect_party(&mut anna, &[]).await;
    (running, [anna, bruno])
}

#[sqlx::test]
async fn an_answer_of_two_leaves_the_invitation_to_be_accepted(pool: PgPool) {
    let (_running, [mut anna, mut bruno]) = answered_with_two(&pool, "party-two-then-yes").await;

    accept(&mut bruno, anna.key).await;

    let party = [(0, ANNA), (1, BRUNO)];
    expect_told(&mut anna, &party).await;
    expect_told(&mut bruno, &party).await;
}

#[sqlx::test]
async fn an_answer_of_two_leaves_the_invitation_to_be_refused(pool: PgPool) {
    let (_running, [mut anna, mut bruno]) = answered_with_two(&pool, "party-two-then-no").await;

    refuse(&mut bruno, anna.key).await;

    expect_result(&mut anna, 1).await;
    expect_party(&mut bruno, &[]).await;
}
