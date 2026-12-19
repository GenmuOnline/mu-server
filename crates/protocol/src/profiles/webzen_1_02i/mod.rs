//! The 1.02i client as Webzen shipped it.

mod chat;
pub mod connect;
pub mod game;
mod notice;
mod pick_up_result;
mod profile;
mod vault_pin_action;
mod walk;
mod zen_balance;

pub use profile::{HIGHEST_WORLD_CODE, NAME};

/// Character slots that the client can display per account.
pub const MAX_CHARACTER_SLOTS: usize = 5;

/// Capacity in bytes of a character name in the client.
pub const MAX_CHARACTER_NAME_BYTES: usize = 10;
