//! What a client of `mu-login` sees over TCP.

#[cfg(test)]
mod accounts;
#[cfg(test)]
mod console;
#[cfg(test)]
mod conversation;
#[cfg(all(test, feature = "obfuscation"))]
mod game_transport;
#[cfg(test)]
mod limits;
#[cfg(test)]
mod program;
#[cfg(test)]
mod support;
#[cfg(test)]
#[path = "../../../../tests/support/terminal.rs"]
mod terminal;
