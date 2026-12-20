use crate::profiles::wire::{self, ReadError, Reader, WriteError};
use crate::{Kind, Packet, TextEncoding};

const CODE: u8 = 0x0D;
const TYPE_AT: usize = 3;
const TEXT_AT: usize = 13;
const MIN_LENGTH: usize = TEXT_AT + 1;
const CHAT_TYPE: u8 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
}

impl Notice {
    pub const TEXT_MAX_LENGTH: usize = 255 - MIN_LENGTH;

    pub fn write(&self, encoding: TextEncoding) -> Result<Packet, WriteError> {
        let encoded = encoding.encode(&self.text).ok_or(WriteError::UnencodableText {
            message: "Notice",
            field: "text",
            encoding,
        })?;
        if encoded.contains(&0) {
            return Err(WriteError::EmbeddedNul {
                message: "Notice",
                field: "text",
            });
        }
        if encoded.len() > Self::TEXT_MAX_LENGTH {
            return Err(WriteError::TextTooLong {
                message: "Notice",
                field: "text",
                length: encoded.len(),
                max: Self::TEXT_MAX_LENGTH,
            });
        }
        let mut body = vec![0; TEXT_AT - TYPE_AT];
        body[0] = CHAT_TYPE;
        body.extend(encoded);
        body.push(0);
        Ok(Packet::short(CODE, &body)?)
    }

    pub fn read(packet: &Packet, encoding: TextEncoding) -> Result<Option<Self>, ReadError> {
        if !wire::is(packet, Kind::C1, CODE, None) {
            return Ok(None);
        }
        let reader = Reader::new(packet, "Notice", MIN_LENGTH)?;
        if reader.u8(TYPE_AT) != CHAT_TYPE {
            return Ok(None);
        }
        let text = packet.as_bytes()[TEXT_AT..]
            .strip_suffix(&[0])
            .filter(|text| !text.contains(&0))
            .and_then(|text| encoding.decode(text))
            .ok_or(ReadError::NotText {
                message: "Notice",
                field: "text",
            })?;
        Ok(Some(Self { text }))
    }
}
