//! What the clients are told about invitations and parties.

use game::PlayerId;
use game::party::{Invitation, PartySlots};
use game::recovery::Amount;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{
    Notice, PartyEnded, PartyInvitation, PartyLife, PartyLifeMember, PartyList, PartyListMember, PartyResult,
};
use protocol::{Packet, TextEncoding};
use tracing::warn;

use crate::world_thread::{Client, Simulation};

const NAME_BYTES: usize = 10;

impl Simulation {
    pub(super) fn party_result(&self, player: PlayerId, result: u8) {
        self.tell_party(player, PartyResult { result }.write());
    }

    /// Names the inviter by the index others know it by, which a reconnection keeps.
    pub(super) fn party_invitation(&self, invitee: PlayerId, inviter: PlayerId) -> bool {
        let Some(client) = self.clients.get(&inviter) else {
            return false;
        };
        let inviter = client.index.number();
        self.tell_party(invitee, PartyInvitation { inviter }.write())
    }

    /// Every member keeps the place it has in the party, gaps included.
    pub(super) fn party_list(&self, player: PlayerId, slots: Option<PartySlots>) {
        let members = (0_u8..)
            .zip(slots.into_iter().flatten())
            .filter_map(|(slot, member)| self.party_member(slot, member?))
            .collect();
        let list = PartyList {
            result: u8::from(slots.is_some()),
            members,
        };
        self.tell_party(player, list.write(self.limits.text_encoding));
    }

    pub(super) fn party_ended(&self, player: PlayerId) {
        self.tell_party(player, PartyEnded.write());
    }

    /// One packet with the whole party for each of its members, itself included.
    pub(super) fn party_life(&self, slots: PartySlots) {
        let members = (0_u8..)
            .zip(slots)
            .filter_map(|(slot, member)| self.life_entry(slot, member?))
            .collect();
        let life = PartyLife { members };
        for member in slots.into_iter().flatten() {
            self.tell_party(member, life.write());
        }
    }

    fn life_entry(&self, slot: u8, member: PlayerId) -> Option<PartyLifeMember> {
        let combat = self.clients.get(&member)?.combat.as_ref();
        let tenths = combat.map_or(0, |combat| life_tenths(combat.life(), combat.attributes().max_health));
        Some(PartyLifeMember {
            slot_and_life: (slot << 4) | tenths,
        })
    }

    /// Tells both players of an accepted invitation who they are now in a party with.
    pub(super) fn party_welcome(&self, invitation: Invitation) {
        let Invitation { inviter, invitee } = invitation;
        for (to, other) in [(inviter, invitee), (invitee, inviter)] {
            let Some(other) = self.clients.get(&other) else {
                continue;
            };
            let notice = Notice {
                text: format!("Voce esta em party com {} ", other.name),
            };
            self.tell_party(to, notice.write(self.limits.text_encoding));
        }
    }

    /// Members within their reconnection grace are still in the world, with their own values.
    fn party_member(&self, slot: u8, member: PlayerId) -> Option<PartyListMember> {
        let client = self.clients.get(&member)?;
        let (map, cell) = self.world.where_is(member)?;
        let (life, maximum_life) = client
            .combat
            .as_ref()
            .map_or((0.0, 0.0), |combat| (combat.life(), combat.attributes().max_health));
        Some(PartyListMember {
            name: fitting_name(&client.name, self.limits.text_encoding).to_owned(),
            slot,
            map: map.0,
            x: cell.x,
            y: cell.y,
            life: Amount::from_single(life).units(),
            maximum_life: Amount::from_single(maximum_life).units(),
        })
    }

    /// Reports whether the packet reached the queue of a connection.
    fn tell_party(&self, player: PlayerId, packet: Result<Packet, WriteError>) -> bool {
        let Some(connection) = self.clients.get(&player).and_then(Client::connection) else {
            return false;
        };
        match packet {
            Ok(packet) => connection.outbox.push(packet).is_ok(),
            Err(error) => {
                warn!(%error, "cannot write a party packet");
                false
            }
        }
    }
}

/// The longest start of the name that fits its field once encoded.
fn fitting_name(name: &str, encoding: TextEncoding) -> &str {
    let mut end = name.len();
    while end > 0
        && encoding
            .encode(&name[..end])
            .is_some_and(|bytes| bytes.len() > NAME_BYTES)
    {
        end = name.floor_char_boundary(end - 1);
    }
    &name[..end]
}

/// Whole tenths of the maximum, rounded down.
fn life_tenths(life: f32, maximum: f32) -> u8 {
    let tenth = maximum / 10.0;
    (1..=10)
        .rev()
        .find(|&tenths| life / tenth >= f32::from(tenths))
        .unwrap_or(0)
}
