use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use game::skills::{SkillCatalog, SkillKey};

use game::{Cell, Direction, Fact, GroundIdentity, GroundSighting, PlayerId, World};
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{
    GroundItemsAppear, GroundItemsAppearItem, GroundItemsDisappear, GroundItemsDisappearItem, NpcsAppear, NpcsAppearNpc,
};
use protocol::{Packet, TextEncoding};
use runtime::OutboxBatch;
use tracing::warn;

use super::{Client, monsters, summons};
use crate::profile::{self, Arrivals};

struct Recipient<'a> {
    index: u16,
    batch: OutboxBatch<'a>,
}

impl Recipient<'_> {
    fn appearance(&self, client: &Client, is_self: bool) -> (u16, [u8; 17]) {
        let index = if is_self { self.index } else { client.index.number() };
        (index, client.equipment)
    }

    fn queue(&mut self, packets: Vec<Result<Packet, WriteError>>) {
        for packet in packets {
            let packet = match packet {
                Ok(packet) => packet,
                Err(error) => {
                    warn!(%error, "cannot write world packet");
                    continue;
                }
            };
            if self.batch.push(packet).is_err() {
                break;
            }
        }
    }
}

/// Each batch borrows the connection that was active when the turn began.
pub(super) struct Deliveries<'a> {
    clients: &'a BTreeMap<PlayerId, Client>,
    ground_items: &'a BTreeMap<GroundIdentity, [u8; 7]>,
    encoding: TextEncoding,
    // Turns the skills of the facts into the client's numbers.
    skills: Arc<SkillCatalog>,
    recipients: HashMap<PlayerId, Recipient<'a>>,
    /// Whose appearances come from a jump.
    teleported: Option<PlayerId>,
}

impl<'a> Deliveries<'a> {
    pub(super) fn new(
        clients: &'a BTreeMap<PlayerId, Client>,
        ground_items: &'a BTreeMap<GroundIdentity, [u8; 7]>,
        encoding: TextEncoding,
        skills: Arc<SkillCatalog>,
    ) -> Self {
        Self {
            clients,
            ground_items,
            encoding,
            skills,
            recipients: HashMap::new(),
            teleported: None,
        }
    }

    /// Tells a player and those who see them which lasting skills are over.
    pub(super) fn aid_ended(&mut self, world: &World, player: PlayerId, ended: &[SkillKey]) {
        for to in std::iter::once(player).chain(world.player_observers(player)) {
            self.aid_ended_to(player, to, ended);
        }
    }

    pub(super) fn aid_ended_to(&mut self, player: PlayerId, to: PlayerId, ended: &[SkillKey]) {
        let Some(client) = self.clients.get(&player) else {
            return;
        };
        let catalog = Arc::clone(&self.skills);
        if let Some(recipient) = self.recipient(to) {
            let (key, _) = recipient.appearance(client, to == player);
            recipient.queue(profile::skills::cancellations(&catalog, ended, key));
        }
    }

    pub(super) fn showing_teleport_of(&mut self, player: PlayerId) {
        self.teleported = Some(player);
    }

    fn recipient(&mut self, to: PlayerId) -> Option<&mut Recipient<'a>> {
        match self.recipients.entry(to) {
            Entry::Occupied(entry) => Some(entry.into_mut()),
            Entry::Vacant(entry) => {
                let connection = self.clients.get(&to)?.connection()?;
                Some(entry.insert(Recipient {
                    index: connection.index,
                    batch: connection.outbox.batch(),
                }))
            }
        }
    }

    /// Adds a packet after whatever the facts queued for that player.
    pub(super) fn push(&mut self, to: PlayerId, packet: Result<Packet, WriteError>) {
        if let Some(recipient) = self.recipient(to) {
            recipient.queue(vec![packet]);
        }
    }

    pub(super) fn queue(&mut self, world: &World, facts: Vec<Fact>, newcomer: Option<PlayerId>) {
        let clients = self.clients;
        let ground_items = self.ground_items;
        let encoding = self.encoding;
        let teleported = self.teleported;
        let skills = Arc::clone(&self.skills);
        let mut previous = None;
        for fact in facts {
            log_monster_death(&fact);
            // A kill is resolved by the game; no client is told about that fact itself.
            let Some(to) = addressee(&fact) else {
                continue;
            };
            let Some(recipient) = self.recipient(to) else {
                continue;
            };
            if let Some(packets) = summons::packets(&fact, world, clients, encoding)
                .or_else(|| npc_packets(&fact, world))
                .or_else(|| monsters::packets(&fact))
                .or_else(|| ground_packets(&fact, ground_items))
            {
                recipient.queue(packets);
                continue;
            }
            let movement = observer_movement(&fact);
            if let Some((last, packet)) = &previous
                && movement == Some(*last)
            {
                let _ = recipient.batch.push(Packet::clone(packet));
                continue;
            }

            let appearance = |player| {
                clients
                    .get(&player)
                    .map(|client| recipient.appearance(client, player == to))
            };
            let deaths = fallen_in_view(&fact, clients);
            let arrivals = Arrivals { newcomer, teleported };
            let mut packets = profile::packets(fact, appearance, arrivals, world, (encoding, &skills));
            packets.extend(deaths);
            if let (Some(movement), [Ok(packet)]) = (movement, packets.as_slice()) {
                previous = Some((movement, packet.clone()));
            }
            recipient.queue(packets);
        }
    }
}

/// A new observer needs the death after the appearance or the character looks alive.
fn fallen_in_view(fact: &Fact, clients: &BTreeMap<PlayerId, Client>) -> Vec<Result<Packet, WriteError>> {
    use protocol::profiles::custom_1_02_09::game::ObjectDied;

    let Fact::Appeared { who, .. } = fact else {
        return Vec::new();
    };
    who.iter()
        .filter_map(|sighting| clients.get(&sighting.player))
        .filter(|client| client.fallen.is_some())
        .map(|client| {
            ObjectDied {
                key: client.index.number(),
            }
            .write()
        })
        .collect()
}

fn log_monster_death(fact: &Fact) {
    let Fact::MonsterKilled(kill) = fact else {
        return;
    };
    tracing::debug!(
        kill = ?kill.id, map = kill.map.0, monster = kill.number, object = kill.object_index,
        x = kill.cell.x, y = kill.cell.y, world_ms = %kill.at.as_millis(), "monster killed"
    );
}

fn addressee(fact: &Fact) -> Option<PlayerId> {
    match fact {
        Fact::NpcRangeLost { to, .. }
        | Fact::NpcsAppeared { to, .. }
        | Fact::NpcsDisappeared { to, .. }
        | Fact::MonstersAppeared { to, .. }
        | Fact::MonsterDied { to, .. }
        | Fact::MonstersDisappeared { to, .. }
        | Fact::MonsterWalking { to, .. }
        | Fact::Appeared { to, .. }
        | Fact::GroundAppeared { to, .. }
        | Fact::GroundDisappeared { to, .. }
        | Fact::Disappeared { to, .. }
        | Fact::Walking { to, .. }
        | Fact::Turned { to, .. }
        | Fact::Attacked { to, .. }
        | Fact::MonsterAttacked { to, .. }
        | Fact::PlayerDamaged { to, .. }
        | Fact::ExperienceGained { to, .. }
        | Fact::LeveledUp { to, .. }
        | Fact::SummonLife { to, .. }
        | Fact::SkillCast { to, .. }
        | Fact::AreaSkillCast { to, .. }
        | Fact::AttackResult { to, .. } => Some(*to),
        Fact::WalkRefused { player, .. } => Some(*player),
        Fact::MonsterKilled(_)
        | Fact::SummonAggression { .. }
        | Fact::SummonKilled { .. }
        | Fact::PlayerBlow { .. }
        | Fact::MonsterStrike { .. }
        | Fact::SummonPlayerStrike { .. }
        | Fact::SummonStrike { .. }
        | Fact::ExperienceExpired(_) => None,
    }
}

fn npc_packets(fact: &Fact, world: &World) -> Option<Vec<Result<Packet, WriteError>>> {
    match fact {
        Fact::NpcsAppeared { npcs, .. } => {
            let entries: Vec<_> = npcs
                .iter()
                .filter_map(|&key| {
                    let npc = world.npc(key)?;
                    Some(NpcsAppearNpc {
                        key,
                        class: npc.class,
                        effects: 0,
                        x: npc.cell.x,
                        y: npc.cell.y,
                        target_x: npc.cell.x,
                        target_y: npc.cell.y,
                        facing: crate::profile::direction_byte(npc.facing) << 4,
                    })
                })
                .collect();
            Some(
                entries
                    .chunks(255)
                    .map(|chunk| NpcsAppear { npcs: chunk.to_vec() }.write())
                    .collect(),
            )
        }
        Fact::NpcsDisappeared { keys, .. } => Some(profile::disappearances(keys.iter().copied())),
        _ => None,
    }
}

fn ground_packets(fact: &Fact, items: &BTreeMap<GroundIdentity, [u8; 7]>) -> Option<Vec<Result<Packet, WriteError>>> {
    match fact {
        Fact::GroundAppeared {
            items: visible, new, ..
        } => Some(ground_appearances(visible, *new, items)),
        Fact::GroundDisappeared { keys, .. } => {
            let entries: Vec<_> = keys.iter().map(|&key| GroundItemsDisappearItem { key }).collect();
            Some(
                entries
                    .chunks(255)
                    .map(|chunk| GroundItemsDisappear { items: chunk.to_vec() }.write())
                    .collect(),
            )
        }
        _ => None,
    }
}

fn ground_appearances(
    visible: &[GroundSighting],
    new: bool,
    items: &BTreeMap<GroundIdentity, [u8; 7]>,
) -> Vec<Result<Packet, WriteError>> {
    let entries: Vec<_> = visible
        .iter()
        .filter_map(|sighting| {
            Some(GroundItemsAppearItem {
                key: sighting.key | if new { 0x8000 } else { 0 },
                x: sighting.cell.x,
                y: sighting.cell.y,
                item: items.get(&sighting.item)?.to_vec(),
            })
        })
        .collect();
    entries
        .chunks(255)
        .map(|chunk| GroundItemsAppear { items: chunk.to_vec() }.write())
        .collect()
}

// After reattachment the walker sees a new connection index, but observers keep the original one.
fn observer_movement(fact: &Fact) -> Option<(PlayerId, Cell, Direction)> {
    match *fact {
        Fact::Walking {
            to,
            who,
            target,
            facing,
        } if to != who => Some((who, target, facing)),
        _ => None,
    }
}

#[cfg(test)]
mod effect_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newly_dropped_items_use_the_creation_bit_and_existing_items_do_not() {
        let visible = [GroundSighting {
            key: 42,
            cell: Cell { x: 10, y: 11 },
            item: GroundIdentity::Stored(7),
        }];
        let items = BTreeMap::from([(GroundIdentity::Stored(7), [1; 7])]);
        let new = ground_appearances(&visible, true, &items).remove(0).unwrap();
        let existing = ground_appearances(&visible, false, &items).remove(0).unwrap();
        assert_eq!(&new.as_bytes()[5..7], &[0x80, 42]);
        assert_eq!(&existing.as_bytes()[5..7], &[0, 42]);
    }

    #[test]
    fn a_ground_item_and_a_zen_stack_each_take_sixteen_bytes_separate_from_monsters() {
        let visible = [GroundSighting {
            key: 0,
            cell: Cell { x: 225, y: 48 },
            item: GroundIdentity::Stored(7),
        }];
        // The ordinary record is from capture 605. The Zen marker exercises the same wire width.
        for item in [[7, 0, 0x33, 0x28, 0, 0x70, 0], [0x0f, 0, 1, 0, 0, 0xe0, 0]] {
            let items = BTreeMap::from([(GroundIdentity::Stored(7), item)]);
            // A pile already on the floor reaches a late arrival without the new flag.
            for (new, flag) in [(true, 0x80), (false, 0)] {
                let packets = ground_appearances(&visible, new, &items);
                assert_eq!(packets.len(), 1);
                let bytes = packets[0].as_ref().unwrap().as_bytes();
                assert_eq!(&bytes[..9], &[0xc2, 0, 16, 0x20, 1, flag, 0, 225, 48]);
                assert_eq!(&bytes[9..], &item);
            }
        }
    }

    #[test]
    fn ground_sightings_split_at_the_wire_count_limit() {
        let visible: Vec<_> = (0..256)
            .map(|key| GroundSighting {
                key,
                cell: Cell { x: 10, y: 11 },
                item: GroundIdentity::Stored(7),
            })
            .collect();
        let items = BTreeMap::from([(GroundIdentity::Stored(7), [1; 7])]);
        let packets = ground_appearances(&visible, false, &items);
        assert_eq!(packets.len(), 2);
        assert_eq!(packets[0].as_ref().unwrap().as_bytes()[4], 255);
        assert_eq!(packets[1].as_ref().unwrap().as_bytes()[4], 1);
    }
}
