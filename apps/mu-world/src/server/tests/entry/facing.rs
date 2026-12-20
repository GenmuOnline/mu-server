use game::Direction;
use protocol::Packet;
use sqlx::PgPool;
use tokio::sync::oneshot;
use tokio::time::timeout;

use super::reentry::enter;
use super::{WAIT, send, start};

#[sqlx::test]
async fn a_standing_turn_waits_for_the_active_character_guard(pool: PgPool) {
    let (server, simulation, address, _) = start(pool, 65_536).await.unwrap();
    let (mut client, _) = enter(address).await.unwrap();
    let (ready, active) = oneshot::channel();
    let (release, paused) = oneshot::channel();
    let presence = server.presence.clone();
    let pause = tokio::spawn(async move {
        presence.pause_active_character_for_test(ready, paused).await;
    });
    let player = active.await.unwrap();

    send(&mut client, Packet::short(0x18, &[3, 0x7a]).unwrap()).await;
    timeout(WAIT, async {
        while server.presence.last_message_for_test().await != Some(0x18) {
            tokio::task::yield_now().await;
        }
        let turn = simulation.handle.turns();
        while simulation.handle.turns() == turn {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        simulation.handle.position(player).await.unwrap().facing,
        Direction::NorthWest
    );

    release.send(()).unwrap();
    pause.await.unwrap();
    timeout(WAIT, async {
        while simulation.handle.position(player).await.unwrap().facing != Direction::East {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}
