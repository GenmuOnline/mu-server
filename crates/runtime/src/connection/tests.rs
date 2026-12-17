use std::pin::Pin;
use std::task::{Context, Poll};

use protocol::Plain;

use super::*;

#[derive(Default)]
struct Writes(Vec<Vec<u8>>);

impl AsyncWrite for Writes {
    fn poll_write(mut self: Pin<&mut Self>, _: &mut Context<'_>, bytes: &[u8]) -> Poll<std::io::Result<usize>> {
        self.0.push(bytes.to_vec());
        Poll::Ready(Ok(bytes.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

#[tokio::test]
async fn pushes_that_wait_leave_in_one_write() {
    let (outbox, mut waiting) = OutboxDrain::channel(64);
    outbox.push(Packet::short(0x0d, &[]).unwrap()).unwrap();
    outbox.push(Packet::short(0x14, &[]).unwrap()).unwrap();
    let transport = Transport {
        layer: Arc::new(Plain),
        encrypted: false,
    };
    let mut output = Output::new(Writes::default(), transport, Duration::from_secs(1));
    output.deliver(waiting.next().await, &waiting).await.unwrap();
    assert_eq!(output.stream.0, [vec![0xc1, 3, 0x0d, 0xc1, 3, 0x14]]);
}

#[tokio::test]
async fn a_stalled_write_still_counts_against_the_outbox_limit() {
    let (outbox, mut waiting) = OutboxDrain::channel(3);
    outbox.push(Packet::short(0x0d, &[]).unwrap()).unwrap();
    let transport = Transport {
        layer: Arc::new(Plain),
        encrypted: false,
    };
    let (stream, mut client) = tokio::io::duplex(1);
    let mut output = Output::new(stream, transport, Duration::from_secs(1));
    let delivery = output.deliver(waiting.next().await, &waiting);
    tokio::pin!(delivery);
    let mut first = [0];
    tokio::select! {
        result = &mut delivery => panic!("write ended while the reader was stalled: {result:?}"),
        read = client.read_exact(&mut first) => assert_eq!(read.unwrap(), 1),
    }
    assert_eq!(
        outbox.push(Packet::short(0x14, &[]).unwrap()),
        Err(crate::PushRefused::Full)
    );
}
