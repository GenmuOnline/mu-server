use crate::Packet;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LayerError {
    #[error("malformed packet with code {code:#04x}")]
    Malformed { code: u8 },
    #[error("packet {code:#04x} holds something the client of the day cannot receive")]
    Unsupported { code: u8 },
}

/// What the client of the day adds to the base protocol, applied to each packet at the edge.
pub trait ClientLayer: Send + Sync {
    fn inbound(&self, packet: Packet) -> Result<Packet, LayerError>;
    fn outbound(&self, packet: Packet) -> Result<Packet, LayerError>;
    /// The last step before the bytes reach the socket.
    fn wire(&self, _bytes: &mut [u8]) {}
}

/// The base protocol as Webzen wrote it.
pub struct Plain;

impl ClientLayer for Plain {
    fn inbound(&self, packet: Packet) -> Result<Packet, LayerError> {
        Ok(packet)
    }

    fn outbound(&self, packet: Packet) -> Result<Packet, LayerError> {
        Ok(packet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plain_layer_leaves_packets_as_they_are() {
        let packet = Packet::short(0xF4, &[0x02]).unwrap();
        assert_eq!(Plain.inbound(packet.clone()).unwrap(), packet);
        assert_eq!(Plain.outbound(packet.clone()).unwrap(), packet);
    }
}
