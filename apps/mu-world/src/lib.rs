//! The world simulation, game connections, registry and operator console.

pub mod args;
pub mod command;
pub mod config;
pub mod countdown;
pub mod program;
pub mod registry;
pub mod report;
pub mod supervision;

mod character_inventory;
mod characters;
mod combat;
mod death;
mod death_zen;
mod dice;
mod login;
mod luau_module;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the world thread does not ask for experience yet")
)]
mod monster_experience;
mod move_command;
mod name_pattern;
mod playing;
mod presence;
pub mod profile;
mod server;
mod session;
mod simulation;
mod vault_command;
mod vault_fee;
mod wear;
pub mod world_thread;

#[cfg(test)]
mod test_monsters;
