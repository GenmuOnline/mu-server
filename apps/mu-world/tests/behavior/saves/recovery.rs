use sqlx::PgPool;

use super::{WALKED_POSITION, playing, request_exit, wait_for_position, walk};
use crate::support::{WAIT, cut_database_connections, session_count};

#[sqlx::test]
async fn a_failed_logout_saves_after_the_database_recovers_without_another_login(pool: PgPool) {
    let settings = "[registry]\nrenew_seconds = 1";
    let (_world, mut player) = playing(&pool, "save-outage-exit", settings).await;
    walk(&mut player).await;
    let mut outage = cut_database_connections(&pool).await;
    request_exit(&mut player, 2).await;
    let notice = player.client.receive().await;
    outage.reopen().await;
    assert_eq!(notice.code(), 0x0d);
    player.client.expect_closed(WAIT).await;

    wait_for_position(&pool, WALKED_POSITION).await;
    assert_eq!(session_count(&pool).await, 0);
}
