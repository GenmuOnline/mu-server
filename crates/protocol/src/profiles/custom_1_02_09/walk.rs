use crate::Packet;
use crate::profiles::ReadError;

const MESSAGE: &str = "Walk";
const HEADER_LENGTH: usize = 6;
const HIGHEST_DIRECTION: u8 = 7;

/// A path the client wants to walk: where it thinks it is, where it ends up facing, and each step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Walk {
    pub from_x: u8,
    pub from_y: u8,
    pub facing: u8,
    /// Every step is a direction, from 0 to 7.
    pub steps: Vec<u8>,
}

impl Walk {
    /// Steps travel two to a byte, the first one in the high half.
    pub fn read(packet: &Packet) -> Result<Walk, ReadError> {
        let bytes = packet.as_bytes();
        let &[_, _, _, from_x, from_y, facing_and_count, ref packed @ ..] = bytes else {
            return Err(truncated(HEADER_LENGTH, bytes.len()));
        };
        let count = usize::from(facing_and_count & 0x0F);
        let needed = HEADER_LENGTH + count.div_ceil(2);
        if bytes.len() < needed {
            return Err(truncated(needed, bytes.len()));
        }
        let steps = packed
            .iter()
            .flat_map(|byte| [byte >> 4, byte & 0x0F])
            .take(count)
            .map(direction)
            .collect::<Result<Vec<u8>, ReadError>>()?;
        Ok(Walk {
            from_x,
            from_y,
            facing: facing_and_count >> 4,
            steps,
        })
    }
}

fn truncated(needed: usize, found: usize) -> ReadError {
    ReadError::Truncated {
        message: MESSAGE,
        needed,
        found,
    }
}

fn direction(value: u8) -> Result<u8, ReadError> {
    if value > HIGHEST_DIRECTION {
        return Err(ReadError::OutOfRange {
            message: MESSAGE,
            field: "steps",
            value,
            highest: HIGHEST_DIRECTION,
        });
    }
    Ok(value)
}
