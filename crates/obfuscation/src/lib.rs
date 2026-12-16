//! The optional obfuscation layer, between the original protocol and the wire.

mod game;
mod login;

pub use game::GameLayer;
pub use login::{HIGHEST_WORLD_CODE, LoginLayer};
