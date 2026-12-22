use std::num::NonZeroU32;

/// Random rolls supplied to the game by its caller.
pub trait Dice {
    /// Returns a roll in `0..sides`.
    fn roll(&mut self, sides: NonZeroU32) -> u32;
}
