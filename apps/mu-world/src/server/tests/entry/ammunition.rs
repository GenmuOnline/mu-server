use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::MoveItem;
use sqlx::PgPool;
use tokio::sync::oneshot;
use tokio::time::timeout;

use super::reentry::select_knight;
use super::wire::Wire;
use super::{WAIT, login, receive, receive_code, send, start};

#[sqlx::test]
async fn taking_off_the_bow_during_aiming_does_not_spend_an_arrow(pool: PgPool) {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await.unwrap();
    let mut client = login(address, "Player", 1).await;
    seed_archer(&pool, &mut client).await.unwrap();
    let entered = select_knight(&mut client).await.unwrap();
    let bow = entered[1].as_bytes()[6..]
        .chunks_exact(8)
        .find(|item| item[0] == 1)
        .expect("the equipped bow");

    let (aimed, waiting) = oneshot::channel();
    let (resume, recheck) = oneshot::channel();
    let presence = server.presence.clone();
    let shot = tokio::spawn(async move { presence.spend_aimed_shot_for_test(aimed, recheck).await });
    timeout(WAIT, waiting).await.unwrap().unwrap();
    move_bow_to_backpack(&mut client, bow).await.unwrap();
    resume.send(()).unwrap();

    let spent = timeout(WAIT, shot).await.unwrap().unwrap().unwrap();
    let arrows: i32 = sqlx::query_scalar("SELECT durability FROM items WHERE definition = 'arrow'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!((spent, arrows), (false, 2));

    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

async fn seed_archer(pool: &PgPool, client: &mut Wire) -> Result<(), Box<dyn std::error::Error>> {
    send(client, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x20")?).await;
    assert_eq!(&receive(client).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::raw_sql(
        "UPDATE characters SET class = 'fairy_elf', level = 6, strength = 30, agility = 80 WHERE name = 'Knight';
         DELETE FROM items WHERE character_id = (SELECT id FROM characters WHERE name = 'Knight');
         INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', 1, 'short_bow', 0, 20 FROM characters WHERE name = 'Knight'
         UNION ALL SELECT id, 'equipment', 0, 'arrow', 0, 2 FROM characters WHERE name = 'Knight'",
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn move_bow_to_backpack(client: &mut Wire, bow: &[u8]) -> Result<(), protocol::profiles::WriteError> {
    let request = MoveItem {
        source_container: 0,
        source_slot: 1,
        item: bow[1..].to_vec(),
        target_container: 0,
        target_slot: 12,
    };
    send(client, request.write()?).await;
    assert_eq!(
        &receive_code(client, 0x24).await.as_bytes()[..5],
        &[0xc3, 12, 0x24, 0, 12]
    );
    Ok(())
}
