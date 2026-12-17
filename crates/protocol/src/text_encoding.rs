//! The wire encodings supported by the server.

use std::fmt;
use std::str::FromStr;

use encoding_rs::{EncoderResult, WINDOWS_1252};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEncoding {
    Ascii,
    Windows1252,
    Utf8,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unsupported text encoding {0:?}, expected ascii, windows-1252 or utf-8")]
pub struct UnknownTextEncoding(String);

impl FromStr for TextEncoding {
    type Err = UnknownTextEncoding;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "ascii" => Ok(Self::Ascii),
            "windows-1252" => Ok(Self::Windows1252),
            "utf-8" => Ok(Self::Utf8),
            _ => Err(UnknownTextEncoding(name.to_owned())),
        }
    }
}

impl fmt::Display for TextEncoding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Ascii => "ascii",
            Self::Windows1252 => "windows-1252",
            Self::Utf8 => "utf-8",
        };
        formatter.write_str(name)
    }
}

impl TextEncoding {
    /// Decodes a complete field. Returns `None` if any byte sequence is invalid.
    pub fn decode(self, bytes: &[u8]) -> Option<String> {
        match self {
            Self::Ascii if !bytes.is_ascii() => None,
            Self::Ascii | Self::Utf8 => std::str::from_utf8(bytes).ok().map(str::to_owned),
            Self::Windows1252 => WINDOWS_1252
                .decode_without_bom_handling_and_without_replacement(bytes)
                .map(std::borrow::Cow::into_owned),
        }
    }

    /// Encodes the whole text. Returns `None` if a character is unmappable.
    pub fn encode(self, text: &str) -> Option<Vec<u8>> {
        match self {
            Self::Ascii if !text.is_ascii() => None,
            Self::Ascii | Self::Utf8 => Some(text.as_bytes().to_vec()),
            Self::Windows1252 => {
                let mut encoder = WINDOWS_1252.new_encoder();
                let mut bytes =
                    Vec::with_capacity(encoder.max_buffer_length_from_utf8_without_replacement(text.len())?);
                let (result, _) = encoder.encode_from_utf8_to_vec_without_replacement(text, &mut bytes, true);
                (result == EncoderResult::InputEmpty).then_some(bytes)
            }
        }
    }
}
