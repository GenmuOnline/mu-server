//! The optional obfuscation layer, between the original protocol and the wire.

mod login;

pub use login::{HIGHEST_WORLD_CODE, LoginLayer};
