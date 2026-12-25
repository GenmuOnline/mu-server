//! The teleport skill: what the thread checks, charges and tells around the jump.

use game::skills::{SkillKey, SkillKind};
use game::{Cell, PlayerId, TeleportOrder};
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::MapChange;

use super::delivery::Deliveries;
use super::{Client, Movement, PlayerPosition, Simulation};
use crate::profile::direction_byte;

/// The skill that carries out a jump, as the generation describes it.
#[derive(Debug, Clone)]
pub struct TeleportSkill {
    key: SkillKey,
    mana: u16,
    ag: u16,
    reach: u8,
}

impl TeleportSkill {
    pub(crate) fn new(skill: &SkillKind, reach: u8) -> Self {
        Self {
            key: skill.key.clone(),
            mana: skill.mana,
            ag: skill.ag,
            reach,
        }
    }
}

/// A request to jump to a cell, ordered with the movement of the same player.
#[derive(Debug, Clone)]
pub struct Jump {
    pub to: Cell,
    /// Absent when the generation has no teleport skill.
    pub skill: Option<TeleportSkill>,
}

impl Simulation {
    pub(super) fn teleport(&mut self, player: PlayerId, jump: Jump) {
        if self.cast_teleport(player, jump).is_none() {
            self.refuse_teleport(player);
        }
    }

    /// Nothing changes unless the skill, its cost and the destination are all good.
    fn cast_teleport(&mut self, player: PlayerId, jump: Jump) -> Option<()> {
        let skill = jump.skill?;
        let combat = self.clients.get(&player)?.combat.as_ref()?;
        if !combat.can_use(&skill.key, skill.mana, skill.ag) {
            return None;
        }
        let order = TeleportOrder {
            to: jump.to,
            reach: skill.reach,
        };
        let mut facts = Vec::new();
        self.world.teleport(player, order, &mut facts).ok()?;
        let paid = self
            .clients
            .get_mut(&player)?
            .combat
            .as_mut()?
            .pay(skill.mana, skill.ag);
        self.clear_npc_interaction(player);
        let position = self.position(player)?;
        let mut deliveries = Deliveries::new(
            &self.clients,
            &self.ground_items,
            self.limits.text_encoding,
            self.skills(),
        );
        deliveries.showing_teleport_of(player);
        deliveries.push(player, paid);
        deliveries.push(player, answer(position));
        deliveries.queue(&self.world, facts, None);
        Some(())
    }

    /// Jumps still waiting for a turn.
    pub(super) fn waiting_jumps(&self, player: PlayerId) -> usize {
        self.pending.get(&player).map_or(0, |queue| {
            queue
                .iter()
                .filter(|movement| matches!(movement, Movement::Teleport(_)))
                .count()
        })
    }

    /// One refusal for each jump that gets no turn, with the cell the character stands on.
    pub(super) fn jump_refusals(&self, player: PlayerId, jumps: usize) -> Vec<Packet> {
        let answered = self.position(player).and_then(|position| answer(position).ok());
        answered.map_or_else(Vec::new, |packet| vec![packet; jumps])
    }

    /// Queues the refusals of dropped jumps on the player's connection.
    pub(super) fn answer_jumps(&self, player: PlayerId, jumps: usize) {
        let packets = self.jump_refusals(player, jumps);
        if let Some(connection) = self.clients.get(&player).and_then(Client::connection) {
            let _ = connection.outbox.push_all(packets);
        }
    }

    /// The client waits for an answer before it asks again, so a refusal names where it stands.
    pub(super) fn refuse_teleport(&mut self, player: PlayerId) {
        let mut facts = Vec::new();
        self.world.stop_walking(player, &mut facts);
        self.send_facts(facts, None);
        self.answer_jumps(player, 1);
    }
}

// Gate 0 keeps the client's view; it reads the facing one above the direction.
fn answer(position: PlayerPosition) -> Result<Packet, WriteError> {
    MapChange {
        gate: 0,
        map: position.map.0,
        x: position.cell.x,
        y: position.cell.y,
        facing: direction_byte(position.facing) + 1,
    }
    .write()
}
