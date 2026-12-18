use crate::profiles::wire::{ReadError, Reader};
use crate::{Packet, TextEncoding};

const MESSAGE: &str = "Chat";
const TEXT_AT: u8 = 13;
const MAX_TEXT_LENGTH: u8 = 60;

/// Chat text received from the client. The session supplies the sender's identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chat {
    pub text: String,
}

impl Chat {
    pub fn read(packet: &Packet, encoding: TextEncoding) -> Result<Self, ReadError> {
        let text_at = usize::from(TEXT_AT);
        let max_text_length = usize::from(MAX_TEXT_LENGTH);
        let reader = Reader::new(packet, MESSAGE, text_at + 1)?;
        let wire_text = &packet.as_bytes()[text_at..];
        if wire_text.len() > max_text_length {
            return Err(ReadError::OutOfRange {
                message: MESSAGE,
                field: "length",
                value: reader.u8(1),
                highest: TEXT_AT + MAX_TEXT_LENGTH,
            });
        }
        let terminated = match wire_text.iter().position(|&byte| byte == 0) {
            Some(end) if wire_text[end..].iter().all(|&byte| byte == 0) => Some(&wire_text[..end]),
            None if wire_text.len() == max_text_length => Some(wire_text),
            _ => None,
        };
        let text = terminated
            .and_then(|text| encoding.decode(text))
            .ok_or(ReadError::NotText {
                message: MESSAGE,
                field: "text",
            })?;
        Ok(Self { text })
    }
}
