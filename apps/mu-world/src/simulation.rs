//! A monotonic clock drives the world independently of the network and registry.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use content::Generation;
use game::{Dice, World};
use tokio::time::{Instant, MissedTickBehavior, interval};

use crate::config::Config;
use crate::dice::SystemDice;
use crate::profile::items::{Item, inventory_bytes};
use crate::world_thread::shop::ShopSnapshot;
use crate::world_thread::{ToWorld, WorldHandle, WorldLimits, spawn_world_with_shops};
use protocol::profiles::custom_1_02_09::game::{ContainerItems, ContainerItemsItem};

pub(super) struct Simulation {
    pub handle: WorldHandle,
    thread: Option<std::thread::JoinHandle<()>>,
    clock: tokio::task::JoinHandle<()>,
}

impl Simulation {
    pub fn start(config: &Config, generation: &mut Generation) -> std::io::Result<Self> {
        Self::start_with_dice(config, generation, SystemDice::from_system()?)
    }

    fn start_with_dice(
        config: &Config,
        generation: &mut Generation,
        dice: impl Dice + Send + 'static,
    ) -> std::io::Result<Self> {
        let mut world = World::with_visibility(std::mem::take(&mut generation.maps), generation.visibility_update);
        if !world.set_npcs(std::mem::take(&mut generation.npcs)) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid NPC definitions",
            ));
        }
        if !world.set_ground_capacity(config.limits.ground_items_per_map) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid ground item capacity",
            ));
        }
        let limits = WorldLimits {
            pending_messages_per_player: config.limits.pending_messages_per_player,
            messages_per_player_per_turn: config.limits.messages_per_player_per_turn,
            text_encoding: config.client.text_encoding,
            trade_invite_duration: Duration::from_secs(config.limits.trade_invite_seconds.get()),
        };
        let shops = shop_packets(generation)?;
        let (handle, thread) = spawn_world_with_shops(world, limits, shops, dice)?;
        let turn_milliseconds = config.limits.turn_milliseconds.get();
        let every = Duration::from_millis(turn_milliseconds);
        let watchdog_seconds = config.supervision.watchdog_seconds.get();
        if every >= Duration::from_secs(watchdog_seconds) {
            tracing::warn!(
                turn_milliseconds,
                watchdog_seconds,
                "the watchdog may stop the world before its next turn"
            );
        }
        let clock = tokio::spawn(tick(handle.clone(), every));
        Ok(Self {
            handle,
            thread: Some(thread),
            clock,
        })
    }

    pub async fn stop(mut self) -> bool {
        let thread = self.thread.take();
        drop(self);
        if let Some(thread) = thread {
            return matches!(tokio::task::spawn_blocking(move || thread.join()).await, Ok(Ok(())));
        }
        true
    }
}

impl Drop for Simulation {
    fn drop(&mut self) {
        self.clock.abort();
        let _ = self.handle.send(ToWorld::Stop);
    }
}

async fn tick(world: WorldHandle, every: Duration) {
    let start = Instant::now();
    let mut ticks = interval(every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        if world.send(ToWorld::Time(start.elapsed())).is_err() {
            break;
        }
    }
}

#[cfg(all(test, feature = "obfuscation"))]
mod tests {
    use std::num::NonZeroU32;

    use super::*;
    use crate::config;

    struct ScriptedDice(std::array::IntoIter<u32, 2>);

    impl Dice for ScriptedDice {
        fn roll(&mut self, sides: NonZeroU32) -> u32 {
            let Some(roll) = self.0.next() else {
                panic!("scripted dice ran out of rolls");
            };
            assert!(roll < sides.get());
            roll
        }
    }

    #[tokio::test]
    async fn dropping_the_program_stops_the_world_even_if_the_clock_was_live() {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/mu-world.example.toml");
        let config = config::load(&file).unwrap();
        let mut generation = config.load_generation().unwrap();
        let dice = ScriptedDice([69, 70].into_iter());
        let simulation = Simulation::start_with_dice(&config, &mut generation, dice).unwrap();
        let mut count = simulation.handle.subscribe_player_count();
        drop(simulation);
        let closed = tokio::time::timeout(Duration::from_secs(2), count.changed()).await;
        assert!(matches!(closed, Ok(Err(_))));
    }
}

fn shop_packets(generation: &Generation) -> std::io::Result<BTreeMap<String, Arc<ShopSnapshot>>> {
    generation
        .shops
        .iter()
        .map(|(key, stock)| {
            let items = stock
                .entries
                .iter()
                .map(|(&slot, entry)| {
                    let definition = generation.items.validate_instance(&entry.item).map_err(invalid_shop)?;
                    let item = inventory_bytes(Item {
                        definition,
                        instance: &entry.item,
                    })
                    .map_err(invalid_shop)?;
                    Ok(ContainerItemsItem {
                        slot,
                        item: item.to_vec(),
                    })
                })
                .collect::<std::io::Result<Vec<_>>>()?;
            let packet = ContainerItems { grid: 0, items }.write().map_err(invalid_shop)?;
            Ok((
                key.clone(),
                Arc::new(ShopSnapshot {
                    stock: stock.clone(),
                    packet,
                }),
            ))
        })
        .collect()
}

fn invalid_shop(error: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string())
}
