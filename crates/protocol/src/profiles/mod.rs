//! One module per client profile, written from the files of `protocols/`.

pub mod webzen_1_02i;
pub(crate) mod wire;

pub use wire::{ReadError, Secret, WriteError};
