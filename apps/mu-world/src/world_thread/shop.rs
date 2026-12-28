use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use content::{ShopEntry, ShopStock};
use game::{NpcKind, PlayerId};
use protocol::Packet;
use tokio::sync::oneshot;

use super::{Attachment, Simulation, ToWorld, WorldHandle};

pub(crate) struct ShopSnapshot {
    pub(crate) stock: ShopStock,
    pub(crate) packet: Packet,
}

pub(super) struct ActiveShop {
    pub(super) npc: u16,
    pub(super) revision: Arc<ShopSnapshot>,
    pub(super) valid: Arc<AtomicBool>,
}

impl ActiveShop {
    fn matches_revision(&self, current: &Arc<ShopSnapshot>) -> bool {
        Arc::ptr_eq(current, &self.revision)
    }
}

impl Drop for ActiveShop {
    fn drop(&mut self) {
        self.valid.store(false, Ordering::Release);
    }
}

pub struct ShopLease {
    movement: u64,
    player: PlayerId,
    world: WorldHandle,
    pub(crate) valid: Arc<AtomicBool>,
    pub(crate) entry: Option<ShopEntry>,
    pub(crate) npc_class: u16,
}

impl Drop for ShopLease {
    fn drop(&mut self) {
        let _ = self.world.release_ground_movement(self.player, self.movement);
    }
}

pub enum ShopCommand {
    Reserve {
        player: PlayerId,
        world: WorldHandle,
        index: u16,
        slot: Option<u8>,
        reply: oneshot::Sender<ShopLease>,
    },
}

impl WorldHandle {
    pub(crate) async fn reserve_shop(&self, player: PlayerId, index: u16, slot: Option<u8>) -> Option<ShopLease> {
        let (reply, received) = oneshot::channel();
        self.send(ToWorld::Shop(ShopCommand::Reserve {
            player,
            world: self.clone(),
            index,
            slot,
            reply,
        }))
        .ok()?;
        received.await.ok()
    }
}

impl Simulation {
    pub(super) fn reserve_shop(
        &mut self,
        actor: (PlayerId, WorldHandle),
        index: u16,
        slot: Option<u8>,
        reply: oneshot::Sender<ShopLease>,
    ) {
        let (player, world) = actor;
        if reply.is_closed() {
            return;
        }
        if self.pending.contains_key(&player) || self.world.is_walking(player) {
            return;
        }
        let Some(position) = self.position(player) else { return };
        let Some(client) = self.clients.get(&player) else {
            return;
        };
        let Attachment::Online(connection) = &client.attachment else {
            return;
        };
        let Some(active) = connection
            .interaction
            .as_ref()
            .and_then(|interaction| interaction.shop())
        else {
            return;
        };
        let Some(npc) = self.world.npc(active.npc) else { return };
        let NpcKind::Shop(key) = &npc.kind else { return };
        if !npc.reachable(position.map, position.cell) || !self.world.npc_sightings(player).contains(&active.npc) {
            return;
        }
        let Some(stock) = self.shops.get(key) else { return };
        if !active.matches_revision(stock) {
            return;
        }
        let entry = match slot {
            Some(slot) => match stock.stock.entries.get(&slot) {
                Some(entry) => Some(entry.clone()),
                None => return,
            },
            None => None,
        };
        let valid = active.valid.clone();
        let npc_class = npc.class;
        let Some(movement) = self.hold_ground_player(player, index) else {
            return;
        };
        let _ = reply.send(ShopLease {
            movement,
            player,
            world,
            valid,
            entry,
            npc_class,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_interaction_rejects_a_replaced_stock_snapshot() {
        let snapshot = || {
            Arc::new(ShopSnapshot {
                stock: ShopStock {
                    entries: Default::default(),
                },
                packet: Packet::long(0x31, &[0, 0]).unwrap(),
            })
        };
        let original = snapshot();
        let active = ActiveShop {
            npc: 1,
            revision: original.clone(),
            valid: Arc::new(AtomicBool::new(true)),
        };
        assert!(active.matches_revision(&original));
        assert!(!active.matches_revision(&snapshot()));
    }
    #[tokio::test]
    async fn discarded_successful_handoff_releases_the_movement_ticket() {
        use game::{Arrival, Cell, ClassKey, Direction, MapNumber, MapRules, Terrain, World};
        use std::time::{Duration, Instant};
        use tokio::sync::{mpsc, watch};
        let rules = MapRules {
            terrain: Terrain::new(Box::new([0; 65_536])),
            view_cells: 1,
            step: Duration::ZERO,
            start_tolerance_cells: 1,
            longest_path_steps: 1,
        };
        let mut game = World::new(
            [(MapNumber(0), rules)].into(),
            crate::test_monsters::HIT_RULES,
            crate::test_monsters::engagement_rules(),
        );
        let player = game
            .enter(
                Arrival {
                    name: "test".into(),
                    class: ClassKey("test".into()),
                    map: MapNumber(0),
                    cell: Cell { x: 1, y: 1 },
                    facing: Direction::North,
                },
                &mut Vec::new(),
            )
            .unwrap();
        let (inbox, mut received) = mpsc::unbounded_channel();
        let (_, completed) = watch::channel((Instant::now(), None));
        let (_, last_message) = watch::channel("test");
        let (_, experience) = watch::channel(Default::default());
        let (_, names) = watch::channel(Vec::new());
        let (_, count) = watch::channel(0);
        let world = WorldHandle {
            inbox,
            movements: std::sync::Weak::new(),
            stopping: Arc::default(),
            turns: Arc::default(),
            ground_revision: Arc::default(),
            completed,
            experience,
            last_message,
            names,
            count,
            test_hooks: Arc::default(),
        };
        let (send, receive) = oneshot::channel();
        let lease = ShopLease {
            movement: 7,
            player,
            world,
            valid: Arc::new(AtomicBool::new(true)),
            entry: None,
            npc_class: 251,
        };
        assert!(send.send(lease).is_ok());
        drop(receive);
        assert!(
            matches!(received.recv().await, Some(ToWorld::Ground(super::super::GroundCommand::Release { player: released, ticket: 7 })) if released == player)
        );
    }
}
