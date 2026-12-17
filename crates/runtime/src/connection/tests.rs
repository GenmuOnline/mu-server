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
    let (outbox, waiting) = OutboxDrain::channel(3);
    outbox.push(Packet::short(0x0d, &[]).unwrap()).unwrap();
    check_stalled_write(outbox, waiting).await;
}

#[tokio::test]
async fn all_packets_in_a_stalled_batch_count_until_the_write_finishes() {
    let (outbox, waiting) = OutboxDrain::channel(6);
    {
        let mut batch = outbox.batch();
        batch.push(Packet::short(0x0d, &[]).unwrap()).unwrap();
        batch.push(Packet::short(0x71, &[]).unwrap()).unwrap();
    }
    check_stalled_write(outbox, waiting).await;
}

async fn check_stalled_write(outbox: crate::Outbox, mut waiting: OutboxDrain) {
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

#[tokio::test]
async fn a_turn_and_a_following_push_keep_their_order_through_shutdown() {
    let (outbox, mut waiting) = OutboxDrain::channel(9);
    {
        let mut turn = outbox.batch();
        turn.push(Packet::short(0x0d, &[]).unwrap()).unwrap();
        turn.push(Packet::short(0x14, &[]).unwrap()).unwrap();
    }
    outbox.push(Packet::short(0x71, &[]).unwrap()).unwrap();
    outbox.close();
    let transport = Transport {
        layer: Arc::new(Plain),
        encrypted: false,
    };
    let mut output = Output::new(Writes::default(), transport, Duration::from_secs(1));
    output.deliver(waiting.next().await, &waiting).await.unwrap();
    assert_eq!(output.stream.0, [vec![0xc1, 3, 0x0d, 0xc1, 3, 0x14, 0xc1, 3, 0x71]]);
    assert!(matches!(waiting.next().await, Ready::Ended(CloseReason::Ended)));
}

#[test]
fn an_unfinished_batch_counts_against_the_same_outbox_budget() {
    let (outbox, _drain) = OutboxDrain::channel(6);
    let mut turn = outbox.batch();
    turn.push(Packet::short(0x0d, &[]).unwrap()).unwrap();
    outbox.push(Packet::short(0x14, &[]).unwrap()).unwrap();
    assert_eq!(
        turn.push(Packet::short(0x71, &[]).unwrap()),
        Err(crate::PushRefused::Full)
    );
    assert!(outbox.is_closed());
}

#[tokio::test]
async fn a_failed_write_takes_precedence_over_a_full_inbox() {
    let (outbox, mut waiting) = OutboxDrain::channel(6);
    {
        let mut turn = outbox.batch();
        turn.push(Packet::short(0x0d, &[]).unwrap()).unwrap();
        outbox.close_for_full_inbox();
        assert_eq!(
            turn.push(Packet::short(0x14, &[]).unwrap()),
            Err(crate::PushRefused::Closed)
        );
    }
    let transport = Transport {
        layer: Arc::new(Plain),
        encrypted: false,
    };
    let (stream, client) = tokio::io::duplex(1);
    drop(client);
    let mut output = Output::new(stream, transport, Duration::from_secs(1));
    assert_eq!(
        output.deliver(waiting.next().await, &waiting).await,
        Err(CloseReason::PeerLeft)
    );
}

#[test]
fn a_dropped_connection_rejects_further_sends_as_closed_after_an_overflow() {
    let (outbox, drain) = OutboxDrain::channel(3);
    outbox.push(Packet::short(0x0d, &[]).unwrap()).unwrap();
    assert_eq!(
        outbox.push(Packet::short(0x14, &[]).unwrap()),
        Err(crate::PushRefused::Full)
    );
    drop(drain);
    assert_eq!(
        outbox.push(Packet::short(0x71, &[]).unwrap()),
        Err(crate::PushRefused::Closed)
    );
}

#[tokio::test]
async fn a_group_that_does_not_fit_never_sends_its_first_packet() {
    let (outbox, mut waiting) = OutboxDrain::channel(7);
    let previous = Packet::short(0x71, &[]).unwrap();
    outbox.push(previous.clone()).unwrap();
    let entry = Packet::short(0xf3, &[3]).unwrap();
    let inventory = Packet::short(0xf3, &[0x10]).unwrap();

    assert_eq!(outbox.push_batch(vec![entry, inventory]), Err(crate::PushRefused::Full));
    assert_eq!(waiting.queued().await, [previous]);
    assert!(waiting.overflowed());
}
