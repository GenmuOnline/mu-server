use std::{sync::Arc, time::Duration};

use protocol::Packet;
use runtime::{Flow, Service, Session, Stats, Transport};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    net::TcpStream,
    time::timeout,
};
use tokio_util::sync::CancellationToken;

use mu_world::config::LimitsConfig;

struct WorldGreeting;

impl Session for WorldGreeting {
    fn greeting(&mut self) -> Vec<Packet> {
        vec![
            Packet::short(0x71, &[]).unwrap_or_else(|error| panic!("write the ping: {error}")),
            Packet::encrypted_long(0xf3, &[0x10, 0])
                .unwrap_or_else(|error| panic!("write the empty inventory: {error}")),
        ]
    }

    async fn handle(&mut self, packet: Packet) -> Flow {
        assert_eq!(packet.as_bytes(), [0xc1, 8, 0xd3, 0xb6, 0x73, 0x73, 0x76, 0x70]);
        Flow::Reply(vec![
            Packet::short(0x71, &[]).unwrap_or_else(|error| panic!("write the ping: {error}")),
        ])
    }
}

#[tokio::test]
async fn with_the_game_layer_every_byte_leaves_xored() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let service = Service {
        transport: Transport {
            layer: Arc::new(obfuscation::GameLayer),
            encrypted: true,
        },
        limits: (&LimitsConfig::default()).into(),
        stats: Stats::default(),
    };
    let shutdown = CancellationToken::new();
    let server = tokio::spawn(runtime::serve(
        listener,
        service,
        |_, _| WorldGreeting,
        shutdown.clone(),
    ));

    let mut client = TcpStream::connect(address).await.unwrap();
    // Ping plus the reference cipher's empty inventory, both under the captured wire XOR.
    let expected = [
        0x6b, 0xa9, 0xdb, 0x6e, 0xaa, 0xa4, 0x09, 0x61, 0xb0, 0x2a, 0x2e, 0xb2, 0x1b, 0xcc, 0xc6, 0x88, 0xb1,
    ];
    let mut bytes = [0; 17];
    timeout(Duration::from_secs(3), client.read_exact(&mut bytes))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(bytes, expected);
    client
        .write_all(&[0xc1, 8, 0xa3, 0x9c, 0x53, 0x92, 0x7b, 0x78])
        .await
        .unwrap();
    let mut reply = [0; 3];
    timeout(Duration::from_secs(3), client.read_exact(&mut reply))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reply, [0x6b, 0xa9, 0xdb]);
    shutdown.cancel();
    server.await.unwrap();
}
