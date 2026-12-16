use protocol::{ClientLayer, LayerError, Packet};

/// Webzen's code for each code the client of the day sends in its place.
const CODES_FOXANTI_CHANGES: [(u8, u8); 5] = [(0xA3, 0xD3), (0xA4, 0xD7), (0x1D, 0x10), (0xA5, 0x19), (0xA6, 0x1E)];

const XOR_ON_THE_WIRE: u8 = 0xAA;

/// What FoxAnti does to the game: five codes on the way in, and a XOR on everything that goes out.
pub struct GameLayer;

impl ClientLayer for GameLayer {
    fn inbound(&self, packet: Packet) -> Result<Packet, LayerError> {
        let webzens = CODES_FOXANTI_CHANGES
            .iter()
            .find(|(sent, _)| *sent == packet.code())
            .map(|(_, webzens)| *webzens);
        Ok(webzens.map_or(packet.clone(), |code| packet.with_code(code)))
    }

    fn outbound(&self, packet: Packet) -> Result<Packet, LayerError> {
        Ok(packet)
    }

    fn wire(&self, bytes: &mut [u8]) {
        for byte in bytes {
            *byte ^= XOR_ON_THE_WIRE;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::cipher::Inbound;

    fn short(code: u8, body: &[u8]) -> Packet {
        Packet::short(code, body).unwrap()
    }

    #[test]
    fn a_walk_arrives_with_webzens_code() {
        let sent = short(0xA3, &[0xB6, 0x73, 0x73, 0x76, 0x70]);
        let received = GameLayer.inbound(sent).unwrap();
        assert_eq!(received.as_bytes(), [0xC1, 0x08, 0xD3, 0xB6, 0x73, 0x73, 0x76, 0x70]);
    }

    #[test]
    fn gives_back_the_five_codes_foxanti_changes() {
        for (sent, webzens) in [(0xA3, 0xD3), (0xA4, 0xD7), (0x1D, 0x10), (0xA5, 0x19), (0xA6, 0x1E)] {
            let received = GameLayer.inbound(short(sent, &[0x01])).unwrap();
            assert_eq!(received.code(), webzens, "{sent:#04x}");
        }
    }

    #[test]
    fn leaves_every_other_code_alone() {
        for code in [0xD3, 0xF1, 0x0E, 0x71, 0xA0] {
            let packet = short(code, &[0x01, 0x02]);
            assert_eq!(GameLayer.inbound(packet.clone()).unwrap(), packet, "{code:#04x}");
        }
    }

    #[test]
    fn everything_sent_is_xored_with_aa() {
        let mut bytes = short(0xF1, &[0x01, 0x01]).as_bytes().to_vec();
        GameLayer.wire(&mut bytes);
        assert_eq!(bytes, [0x6B, 0xAF, 0x5B, 0xAB, 0xAB]);
    }

    #[test]
    fn the_captured_walk_reads_as_webzens() {
        let wire = short(0xA3, &[0x9C, 0x53, 0x92, 0x7B, 0x78]);
        let opened = Inbound::new().open(wire).unwrap();
        let received = GameLayer.inbound(opened).unwrap();
        assert_eq!(received.as_bytes(), [0xC1, 0x08, 0xD3, 0xB6, 0x73, 0x73, 0x76, 0x70]);
    }
}
