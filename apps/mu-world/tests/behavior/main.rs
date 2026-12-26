//! What the login server and the operator see of a `mu-world`.

#[cfg(test)]
mod admission;
#[cfg(test)]
mod aid;
#[cfg(test)]
mod ammunition;
#[cfg(test)]
mod area_skills;
#[cfg(test)]
mod attack;
#[cfg(test)]
mod casting;
#[cfg(test)]
mod characters;
#[cfg(test)]
mod combat;
#[cfg(test)]
mod console;
#[cfg(test)]
mod crashes;
#[cfg(test)]
mod experience;
#[cfg(test)]
mod facing;
#[cfg(all(test, feature = "obfuscation"))]
mod game_transport;
#[cfg(test)]
mod ground;
#[cfg(test)]
mod inventory;
#[cfg(test)]
mod leaving;
#[cfg(test)]
mod login;
#[cfg(test)]
mod monsters;
#[cfg(test)]
mod npc;
#[cfg(test)]
mod party;
#[cfg(test)]
mod potions;
#[cfg(test)]
mod presence;
#[cfg(test)]
mod program;
#[cfg(test)]
mod progress;
#[cfg(test)]
mod registration;
#[cfg(test)]
mod reload;
#[cfg(test)]
mod repair;
#[cfg(test)]
mod saves;
#[cfg(test)]
mod scrolls;
#[cfg(test)]
mod skills;
#[cfg(test)]
mod summons;
#[cfg(test)]
mod support;
#[cfg(test)]
mod teleport;
#[cfg(test)]
#[path = "../../../../tests/support/terminal.rs"]
mod terminal;
#[cfg(test)]
mod trade;
#[cfg(test)]
mod vip;
#[cfg(test)]
mod world;
