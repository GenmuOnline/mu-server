use std::net::SocketAddr;
use std::sync::mpsc;
use std::time::Duration;

use sqlx::PgPool;
use tokio::sync::oneshot;

use super::{Server, WAIT, Wire, block_first_save, enter, receive, reservation, start, timeout, turn, walk_east};
use crate::supervision::{Failure, watch_world};
use crate::world_thread::WorldHandle;

#[sqlx::test]
async fn a_stalled_world_finishes_only_the_position_already_sent_to_postgres(pool: PgPool) {
    let (server, simulation, address, account) = start(&pool).await.unwrap();
    let (mut client, _) = enter(address).await.unwrap();
    walk_east(&mut client).await.unwrap();
    let lock = block_first_save(&pool).await.unwrap();
    turn(&mut client, 3).await.unwrap();
    drop(client);
    let (player, _) = reservation(&server, account).await;

    let (mut returning, release) = stall_return(&server, &simulation.handle, address, player)
        .await
        .unwrap();
    let report = watch_world(simulation.handle.clone(), Duration::from_millis(500)).unwrap();
    assert_eq!(
        timeout(WAIT, report).await.unwrap(),
        Failure::WorldStalled {
            last_message: "reattach",
        }
    );
    server.presence.stop_reading_simulation();
    timeout(WAIT, async {
        tokio::join!(server.stop(WAIT), async {
            // The closed socket confirms shutdown started before PostgreSQL can finish the write.
            assert!(returning.next().await.unwrap().is_none());
            lock.commit().await.unwrap();
        });
    })
    .await
    .expect("the database must drain while the world remains stalled");

    assert_eq!(saved_checkpoint(&pool).await.unwrap(), (0, 134, 127, 7, 1));
    release.send(()).unwrap();
    assert!(simulation.stop().await);
}

async fn stall_return(
    server: &Server,
    world: &WorldHandle,
    address: SocketAddr,
    player: game::PlayerId,
) -> Result<(Wire, mpsc::Sender<()>), Box<dyn std::error::Error>> {
    let mut client = Wire::connect(address, true, None).await?;
    let hello = receive(&mut client).await;
    let player_index = u16::from_be_bytes(hello.as_bytes()[5..7].try_into()?);
    let outbox = server.clients.outboxes().pop().ok_or("missing returning connection")?;
    let (started, ready) = oneshot::channel();
    let (release, stalled) = mpsc::channel();
    let world = world.clone();
    tokio::spawn(async move {
        world
            .reattach(player, player_index, outbox, move |_, _| {
                assert!(started.send(()).is_ok());
                let _ = stalled.recv_timeout(WAIT * 2);
                false
            })
            .await;
    });
    timeout(WAIT, ready).await??;
    Ok((client, release))
}

async fn saved_checkpoint(pool: &PgPool) -> Result<(i16, i16, i16, i16, i64), sqlx::Error> {
    sqlx::query_as(
        "SELECT map_number, position_x, position_y, facing_direction, save_version FROM characters WHERE name = 'Knight'",
    )
    .fetch_one(pool)
    .await
}
