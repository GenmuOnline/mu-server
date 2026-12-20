use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};

use game::{Cell, Direction, Fact, PlayerId, World};
use protocol::profiles::WriteError;
use protocol::{Packet, TextEncoding};
use runtime::OutboxBatch;
use tracing::warn;

use super::Client;
use crate::profile;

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
    encoding: TextEncoding,
    recipients: HashMap<PlayerId, Recipient<'a>>,
}

impl<'a> Deliveries<'a> {
    pub(super) fn new(clients: &'a BTreeMap<PlayerId, Client>, encoding: TextEncoding) -> Self {
        Self {
            clients,
            encoding,
            recipients: HashMap::new(),
        }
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

    pub(super) fn queue(&mut self, world: &World, facts: Vec<Fact>, newcomer: Option<PlayerId>) {
        let clients = self.clients;
        let encoding = self.encoding;
        let mut previous = None;
        for fact in facts {
            let to = match &fact {
                Fact::Appeared { to, .. }
                | Fact::Disappeared { to, .. }
                | Fact::Walking { to, .. }
                | Fact::Turned { to, .. } => *to,
                Fact::WalkRefused { player, .. } => *player,
            };
            let Some(recipient) = self.recipient(to) else {
                continue;
            };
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
            let packets = profile::packets(fact, appearance, newcomer, world, encoding);
            if let (Some(movement), [Ok(packet)]) = (movement, packets.as_slice()) {
                previous = Some((movement, packet.clone()));
            }
            recipient.queue(packets);
        }
    }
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
