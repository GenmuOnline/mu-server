use protocol::profiles::custom_1_02_09::connect::{WorldList, WorldListWorld};
use protocol::{ClientLayer, LayerError, Packet, WorldCode};

/// FoxAnti keeps only the worlds 0 to 20 intact when one is chosen.
pub const HIGHEST_WORLD_CODE: WorldCode = WorldCode::new(20);

const CODE_LAB_LIST: u8 = 0xF4;
const SUBCODE_LAB_LIST: u8 = 0x02;
const LAB_FILLER: u8 = 0xCC;

/// What the DLL on the player's PC expects from the entry server.
pub struct LoginLayer;

impl ClientLayer for LoginLayer {
    fn inbound(&self, packet: Packet) -> Result<Packet, LayerError> {
        Ok(packet)
    }

    fn outbound(&self, packet: Packet) -> Result<Packet, LayerError> {
        match WorldList::read(&packet) {
            Ok(Some(list)) => lab_list(&list.worlds),
            Ok(None) => Ok(packet),
            Err(_) => Err(LayerError::Malformed { code: packet.code() }),
        }
    }
}

fn lab_list(worlds: &[WorldListWorld]) -> Result<Packet, LayerError> {
    let unsupported = || LayerError::Unsupported { code: CODE_LAB_LIST };
    let count = u8::try_from(worlds.len()).map_err(|_| unsupported())?;
    let mut body = vec![SUBCODE_LAB_LIST, count];
    for world in worlds {
        if world.code > HIGHEST_WORLD_CODE {
            return Err(unsupported());
        }
        body.extend_from_slice(&world.code.number().to_le_bytes());
        body.extend_from_slice(&[world.load, LAB_FILLER]);
    }
    Packet::long(CODE_LAB_LIST, &body).map_err(|_| unsupported())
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
    fn refuses_a_world_the_client_could_not_choose_without_calling_it_malformed() {
        let world_21 = long(0xF4, &[0x06, 0x00, 0x01, 0x15, 0x00, 0x00, 0x00]);
        assert_eq!(
            LoginLayer.outbound(world_21),
            Err(LayerError::Unsupported { code: 0xF4 })
        );
    }
}
