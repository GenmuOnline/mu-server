use protocol::Packet;
use sqlx::PgPool;

use crate::world::{OPEN_CELL, neighbors};

#[sqlx::test]
async fn nearby_players_open_and_cancel_a_trade(pool: PgPool) {
    let (_running, mut first, mut second) = neighbors(&pool, "trade-open-cancel", OPEN_CELL).await;
    first
        .client
        .send(Packet::encrypted_short(0x36, &second.key).unwrap())
        .await;
    let invitation = second.client.receive().await;
    assert_eq!(invitation.code(), 0x36);
    assert_eq!(&invitation.as_bytes()[3..9], b"Knight");
    second.client.send(Packet::short(0x37, &[1]).unwrap()).await;
    assert_eq!(first.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    assert_eq!(second.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    first.client.send(Packet::encrypted_short(0x3d, &[]).unwrap()).await;
    assert_eq!(first.client.receive().await.as_bytes(), [0xc1, 4, 0x3d, 0]);
    assert_eq!(second.client.receive().await.as_bytes(), [0xc1, 4, 0x3d, 0]);
}
