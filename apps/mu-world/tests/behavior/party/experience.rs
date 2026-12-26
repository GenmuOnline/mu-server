//! A monster felled by one member, and what the other is paid for standing by.

use protocol::profiles::custom_1_02_09::game::ExperienceGained;
use sqlx::PgPool;

use super::table::{BRUNO, KNIGHT, accept, edit_profile, enter, invitation_from, invite, run_edited, seed_all, told};
use crate::attack::still_monster;
use crate::characters::Generation;
use crate::experience::{enter as enter_the_hunt, hunt, until_experience};
use crate::support::WAIT;
use crate::world::Player;

/// Low enough that no share reaches the limit of one level, which would hide how the total was split.
fn plain_rate(generation: &Generation) {
    edit_profile(generation, "monster_multiplier = 1000.0", "monster_multiplier = 1.0");
}

async fn paid(player: &mut Player) -> ExperienceGained {
    let next = until_experience(player);
    tokio::time::timeout(WAIT, next).await.expect("experience").1
}

#[sqlx::test]
async fn a_member_who_never_struck_is_paid_as_much_as_the_one_who_killed(pool: PgPool) {
    seed_all(&pool, &[KNIGHT, BRUNO]).await;
    sqlx::query("UPDATE characters SET strength = 2000, agility = 2000 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    still_monster(&pool).await;
    let (_generation, running) = run_edited(&pool, "party-experience", "", plain_rate).await;
    let (mut knight, _, monster) = enter_the_hunt(&running).await;
    let mut bruno = enter(&running, BRUNO, &mut [(KNIGHT, &mut knight)]).await;
    invite(&mut knight, bruno.key).await;
    assert_eq!(told(&mut bruno).await.as_bytes(), invitation_from(knight.key));
    accept(&mut bruno, knight.key).await;
    told(&mut knight).await;
    told(&mut bruno).await;

    let death = tokio::time::timeout(WAIT, hunt(&mut knight, monster));
    death.await.expect("the monster dies");

    let (killer, companion) = (paid(&mut knight).await, paid(&mut bruno).await);
    assert!(killer.experience > 0, "{killer:?}");
    // Two knights of the same level split the party total in halves.
    assert_eq!(companion.experience, killer.experience);
    assert_eq!(companion.key.to_be_bytes(), monster);
}
