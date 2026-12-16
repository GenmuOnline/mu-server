use protocol::{ClientLayer, Kind, LayerError, Packet};

/// FoxAnti keeps only the worlds 0 to 20 intact when one is chosen.
pub const HIGHEST_WORLD_CODE: u16 = 20;

const CODE_WORLDS: u8 = 0xF4;
const SUBCODE_LAB_LIST: u8 = 0x02;
const SUBCODE_CLIENT_LIST: u8 = 0x06;
const CLIENT_ENTRY_LENGTH: usize = 4;
const LAB_FILLER: u8 = 0xCC;

/// What the DLL on the player's PC expects from the entry server.
pub struct LoginLayer;

impl ClientLayer for LoginLayer {
    fn inbound(&self, packet: Packet) -> Result<Packet, LayerError> {
        Ok(packet)
    }

    fn outbound(&self, packet: Packet) -> Result<Packet, LayerError> {
        match (packet.kind(), packet.code(), packet.body()) {
            (Kind::C2, CODE_WORLDS, [SUBCODE_CLIENT_LIST, entries @ ..]) => lab_list(entries),
            _ => Ok(packet),
        }
    }
}

fn lab_list(entries: &[u8]) -> Result<Packet, LayerError> {
    let malformed = || LayerError::Malformed { code: CODE_WORLDS };
    let (count, worlds) = entries.split_first_chunk::<2>().ok_or_else(malformed)?;
    let count = usize::from(u16::from_be_bytes(*count));
    if worlds.len() != count * CLIENT_ENTRY_LENGTH {
        return Err(malformed());
    }
    let count = u8::try_from(count).map_err(|_| malformed())?;
    let mut body = vec![SUBCODE_LAB_LIST, count];
    for world in worlds.chunks_exact(CLIENT_ENTRY_LENGTH) {
        let (code, load) = ([world[0], world[1]], world[2]);
        if u16::from_le_bytes(code) > HIGHEST_WORLD_CODE {
            return Err(malformed());
        }
        body.extend_from_slice(&[code[0], code[1], load, LAB_FILLER]);
    }
    Packet::long(CODE_WORLDS, &body).map_err(|_| malformed())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long(code: u8, body: &[u8]) -> Packet {
        Packet::long(code, body).unwrap()
    }

    #[test]
    fn rewrites_the_list_as_the_lab_sends_it() {
        let ours = long(0xF4, &[0x06, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00]);
        let sent = LoginLayer.outbound(ours).unwrap();
        assert_eq!(
            sent.as_bytes(),
            [0xC2, 0x00, 0x0A, 0xF4, 0x02, 0x01, 0x00, 0x00, 0x00, 0xCC]
        );
    }

    // connectserver.md: two bytes of code, low first, then the load, then a byte the original never writes.
    #[test]
    fn puts_the_load_after_the_two_bytes_of_the_code() {
        let ours = long(
            0xF4,
            &[0x06, 0x00, 0x02, 0x00, 0x00, 0x03, 0x00, 0x01, 0x00, 0x28, 0x00],
        );
        let sent = LoginLayer.outbound(ours).unwrap();
        assert_eq!(
            sent.as_bytes(),
            [
                0xC2, 0x00, 0x0E, 0xF4, 0x02, 0x02, 0x00, 0x00, 0x03, 0xCC, 0x01, 0x00, 0x28, 0xCC
            ]
        );
    }

    #[test]
    fn leaves_everything_else_alone() {
        let hello = Packet::short(0x00, &[0x01]).unwrap();
        let address = Packet::short(0xF4, &[0x03, 0x31, 0x00, 0x5D, 0xDA]).unwrap();
        let busy = Packet::short(0xF4, &[0x05, 0xCC, 0xCC]).unwrap();
        for packet in [hello, address, busy] {
            assert_eq!(LoginLayer.outbound(packet.clone()).unwrap(), packet);
        }
    }

    #[test]
    fn changes_nothing_on_the_way_in() {
        let request = Packet::short(0xF4, &[0x02]).unwrap();
        assert_eq!(LoginLayer.inbound(request.clone()).unwrap(), request);
    }

    #[test]
    fn rejects_a_list_whose_count_does_not_match_its_length() {
        let two_declared_one_present = long(0xF4, &[0x06, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00]);
        assert_eq!(
            LoginLayer.outbound(two_declared_one_present),
            Err(LayerError::Malformed { code: 0xF4 })
        );
    }

    #[test]
    fn rejects_a_world_the_client_could_not_choose() {
        let world_21 = long(0xF4, &[0x06, 0x00, 0x01, 0x15, 0x00, 0x00, 0x00]);
        assert_eq!(LoginLayer.outbound(world_21), Err(LayerError::Malformed { code: 0xF4 }));
    }
}
