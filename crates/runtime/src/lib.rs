//! Connections with limits, console, log and orderly shutdown.

mod client_network;
mod connection;
mod console;
mod files;
mod limits;
mod logging;
mod outbox;
#[cfg(feature = "screen")]
mod screen;
mod serve;
mod shutdown;
mod stats;
mod watchdog;
pub use watchdog::Watchdog;

pub use console::{CommandSpec, Console, ConsoleSettings, ConsoleTheme, Lines, LogSink, Secret, help_text};
pub use files::open_files_limit;
pub use limits::Limits;
pub use logging::{LogError, LogGuard, LogSettings, start_logging};
pub use outbox::{Outbox, OutboxBatch, PushRefused};
#[cfg(feature = "screen")]
pub use screen::Panel;
pub use serve::{Connections, Flow, ObserveOutput, Service, Session, Transport, WriteReport, accept_until, serve};
pub use shutdown::termination_requested;
pub use stats::{CloseReason, Stats};
