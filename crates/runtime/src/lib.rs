//! Connections with limits, console and orderly shutdown.

mod connection;
mod console;
mod files;
mod limits;
mod serve;
mod shutdown;
mod stats;

pub use console::{Command, UnknownCommand, parse_command, read_commands};
pub use files::open_files_limit;
pub use limits::Limits;
pub use serve::{Flow, Service, Session, serve};
pub use shutdown::termination_requested;
pub use stats::{CloseReason, Stats};
