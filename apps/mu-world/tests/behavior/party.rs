//! Forming and leaving a party, from the client's packets to what each member is told.

mod experience;
mod interactions;
mod invitations;
mod life;
mod membership;
mod table;

use sqlx::PgPool;

use table::{ANNA, BRUNO, accept, expect_party, expect_told, gather, invitation_from, invite, run, seed_all, told};

#[sqlx::test]
async fn an_accepted_invitation_forms_a_party_and_lists_both(pool: PgPool) {
    seed_all(&pool, &[ANNA, BRUNO]).await;
    let running = run(&pool, "party-form").await;
    let [mut anna, mut bruno] = gather(&running, [ANNA, BRUNO]).await;

    invite(&mut anna, bruno.key).await;

    assert_eq!(told(&mut bruno).await.as_bytes(), invitation_from(anna.key));
    accept(&mut bruno, anna.key).await;
    let party = [(0, ANNA), (1, BRUNO)];
    expect_told(&mut anna, &party).await;
    expect_told(&mut bruno, &party).await;
    expect_party(&mut anna, &party).await;
    expect_party(&mut bruno, &party).await;
}

#[sqlx::test]
async fn a_player_without_a_party_is_answered_with_an_empty_list(pool: PgPool) {
    seed_all(&pool, &[ANNA]).await;
    let running = run(&pool, "party-none").await;
    let [mut anna] = gather(&running, [ANNA]).await;

    expect_party(&mut anna, &[]).await;
}
