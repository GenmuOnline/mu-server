use bytes::BytesMut;

use crate::{Kind, Packet, PacketError};

/// Takes the next whole packet off the front of `buffer`, or `None` if it has not all arrived yet.
pub fn split(buffer: &mut BytesMut, max: usize) -> Result<Option<Packet>, PacketError> {
    let Some(&header) = buffer.first() else {
        return Ok(None);
    };
    let kind = Kind::from_header(header)?;
    let Some(length) = declared_length(kind, buffer) else {
        return Ok(None);
    };
    if length <= kind.code_offset() {
        return Err(PacketError::TooShort { length });
    }
    if length > max {
        return Err(PacketError::TooLong { length, max });
    }
    if buffer.len() < length {
        return Ok(None);
    }
    Ok(Some(Packet::from_checked(kind, buffer.split_to(length).freeze())))
}

fn declared_length(kind: Kind, buffer: &[u8]) -> Option<usize> {
    match kind {
        Kind::C1 | Kind::C3 => buffer.get(1).map(|&length| usize::from(length)),
        Kind::C2 | Kind::C4 => {
            let field = buffer.get(1..3)?;
            Some(usize::from(u16::from_be_bytes([field[0], field[1]])))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::collection::vec;
    use proptest::prelude::*;

    const MAX: usize = 64;
    const TWO_REQUESTS: [u8; 10] = [0xC1, 0x04, 0xF4, 0x02, 0xC1, 0x06, 0xF4, 0x03, 0x00, 0x00];

    fn drain(buffer: &mut BytesMut) -> Vec<Packet> {
        let mut packets = Vec::new();
        while let Some(packet) = split(buffer, MAX).unwrap() {
            packets.push(packet);
        }
        packets
    }

    #[test]
    fn reads_two_packets_glued_together() {
        let mut buffer = BytesMut::from(&TWO_REQUESTS[..]);
        let packets = drain(&mut buffer);
        assert_eq!(packets.len(), 2);
        assert_eq!(packets[0].as_bytes(), [0xC1, 0x04, 0xF4, 0x02]);
        assert_eq!(packets[1].as_bytes(), [0xC1, 0x06, 0xF4, 0x03, 0x00, 0x00]);
        assert!(buffer.is_empty());
    }

    #[test]
    fn waits_for_the_rest() {
        let mut buffer = BytesMut::from(&[0xC1, 0x04][..]);
        assert_eq!(split(&mut buffer, MAX), Ok(None));
        assert_eq!(buffer.len(), 2);
        buffer.extend_from_slice(&[0xF4, 0x02]);
        let packet = split(&mut buffer, MAX).unwrap().unwrap();
        assert_eq!(packet.as_bytes(), [0xC1, 0x04, 0xF4, 0x02]);
    }

    #[test]
    fn rejects_an_unknown_header() {
        let mut buffer = BytesMut::from(&b"GET"[..]);
        assert_eq!(split(&mut buffer, MAX), Err(PacketError::UnknownKind(0x47)));
    }

    #[test]
    fn rejects_a_length_shorter_than_its_header() {
        for bytes in [&[0xC1, 0x00, 0xF4][..], &[0xC1, 0x02, 0xF4], &[0xC2, 0x00, 0x03, 0xF4]] {
            let mut buffer = BytesMut::from(bytes);
            assert!(
                matches!(split(&mut buffer, MAX), Err(PacketError::TooShort { .. })),
                "{bytes:02X?}"
            );
        }
    }

    #[test]
    fn rejects_more_than_the_maximum_without_waiting_for_the_bytes() {
        let mut buffer = BytesMut::from(&[0xC2, 0xFF, 0xFF, 0xF4][..]);
        assert_eq!(
            split(&mut buffer, MAX),
            Err(PacketError::TooLong {
                length: 0xFFFF,
                max: MAX
            })
        );
    }

    proptest! {
        #[test]
        fn any_cut_gives_the_same_packets(cuts in vec(1usize..10, 1..10)) {
            let mut buffer = BytesMut::new();
            let mut packets = Vec::new();
            let mut rest = &TWO_REQUESTS[..];
            for cut in cuts {
                let (now, later) = rest.split_at(cut.min(rest.len()));
                buffer.extend_from_slice(now);
                packets.extend(drain(&mut buffer));
                rest = later;
            }
            buffer.extend_from_slice(rest);
            packets.extend(drain(&mut buffer));
            let joined: Vec<u8> = packets.iter().flat_map(|packet| packet.as_bytes().to_vec()).collect();
            prop_assert_eq!(joined, TWO_REQUESTS.to_vec());
            prop_assert_eq!(packets.len(), 2);
        }

        #[test]
        fn never_panics(bytes in vec(any::<u8>(), 0..512)) {
            let mut buffer = BytesMut::from(&bytes[..]);
            while let Ok(Some(_)) = split(&mut buffer, MAX) {}
        }
    }
}
