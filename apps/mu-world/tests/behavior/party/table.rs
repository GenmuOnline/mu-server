//! Players in view of each other around one cell, and the party packets as the client writes and reads them.

use protocol::profiles::custom_1_02_09::game::PlayersAppear;
use protocol::{Packet, TextEncoding};
use sqlx::PgPool;

use crate::characters::Generation;
use crate::login::start;
use crate::program::Running;
use crate::support::{Client, WAIT, delay_resources};
use crate::world::{Player, seed};

/// Invitation, result, list and end. The life of the members is not part of these behaviors.
pub(super) const PARTY_CODES: [u8; 4] = [0x40, 0x41, 0x42, 0x43];
pub(super) const ENDED: [u8; 3] = [0xc1, 3, 0x43];

const FAR_CELL: [u8; 2] = [220, 110];

#[derive(Clone, Copy)]
pub(super) struct Who {
    account: &'static str,
    pub(super) name: &'static str,
    pub(super) cell: [u8; 2],
}

impl Who {
    pub(super) const fn at(mut self, cell: [u8; 2]) -> Self {
        self.cell = cell;
        self
    }
}

const fn who(account: &'static str, name: &'static str, cell: [u8; 2]) -> Who {
    Who { account, name, cell }
}

pub(super) const ANNA: Who = who("Player", "Anna", [178, 116]);
pub(super) const BRUNO: Who = who("Second", "Bruno", [178, 117]);
pub(super) const CARLA: Who = who("Third", "Carla", [177, 117]);
pub(super) const DARIO: Who = who("Fourth", "Dario", [179, 116]);
pub(super) const ELENA: Who = who("Fifth", "Elena", [180, 116]);
pub(super) const FABIO: Who = who("Sixth", "Fabio", [178, 117]);
/// The character that hunts, on the same cell as Anna.
pub(super) const KNIGHT: Who = who("Player", "Knight", [178, 116]);
/// Out of everyone's view.
pub(super) const GINA: Who = who("Seventh", "Gina", FAR_CELL);

pub(super) async fn seed_all(pool: &PgPool, people: &[Who]) {
    for person in people {
        seed(pool, person.account, person.name, person.cell).await;
    }
}

pub(super) async fn run(pool: &PgPool, label: &str) -> Running {
    start(pool, label, "[presence]\nleave_seconds = 1", delay_resources).await
}

/// A world that gives up a disconnected character after one second.
pub(super) async fn run_with_short_grace(pool: &PgPool, label: &str) -> Running {
    let presence = "[presence]\nleave_seconds = 1\nreconnect_seconds = 1";
    start(pool, label, presence, delay_resources).await
}

/// A world started on a copy of the generation, changed by `edit`. The copy has to live as long as the world.
pub(super) async fn run_edited(
    pool: &PgPool,
    label: &str,
    presence: &str,
    edit: impl FnOnce(&Generation),
) -> (Generation, Running) {
    let generation = Generation::copy(label);
    edit(&generation);
    let running = start(pool, label, presence, |config| generation.apply(config)).await;
    (generation, running)
}

/// Replaces one passage of the repack profile, which has to be there.
pub(super) fn edit_profile(generation: &Generation, from: &str, to: &str) {
    let profile = include_str!("../../../../../generations/season-1/profiles/repack-1.02i.toml");
    assert!(profile.contains(from), "the profile no longer says {from:?}");
    generation.write("profiles/repack-1.02i.toml", &profile.replace(from, to));
}

/// A world whose invitations stand for one second. The generation has to live as long as the world.
pub(super) async fn run_with_short_invitations(pool: &PgPool, label: &str) -> (Generation, Running) {
    let presence = "[presence]\nleave_seconds = 1";
    let shortened = "invitation_seconds = 1";
    run_edited(pool, label, presence, |generation| {
        edit_profile(generation, "invitation_seconds = 5", shortened);
    })
    .await
}

/// The chat notice that names the other side of a new party.
pub(super) fn joined_notice(other: Who) -> Vec<u8> {
    let text = format!("Voce esta em party com {} ", other.name);
    let length = u8::try_from(13 + text.len() + 1).unwrap();
    let mut notice = vec![0xc1, length, 0x0d, 1];
    notice.extend([0; 9]);
    notice.extend(text.as_bytes());
    notice.push(0);
    notice
}

/// In the world, once it and those already there who are near have been told of each other.
pub(super) async fn enter(running: &Running, person: Who, there: &mut [(Who, &mut Player)]) -> Player {
    let mut player = Player::login(running, person.account, false).await;
    player.select(person.name).await;
    let near: Vec<_> = there.iter_mut().filter(|(other, _)| sees(*other, person)).collect();
    let names: Vec<_> = near.iter().map(|(other, _)| other.name).collect();
    for (_, other) in near {
        reads_until(&mut other.client, &[person.name], false).await;
    }
    reads_until(&mut player.client, &names, true).await;
    player
}

/// Back within the grace: only the returned player is told of those around, and of its party.
pub(super) async fn come_back(running: &Running, person: Who, around: &[&str]) -> (Player, Vec<Packet>) {
    let mut player = Player::login(running, person.account, false).await;
    player.select(person.name).await;
    let told = reads_until(&mut player.client, around, true).await;
    (player, told)
}

fn sees(one: Who, other: Who) -> bool {
    (one.cell == FAR_CELL) == (other.cell == FAR_CELL)
}

/// Everyone in the world, in order.
pub(super) async fn gather<const COUNT: usize>(running: &Running, people: [Who; COUNT]) -> [Player; COUNT] {
    let mut there: Vec<(Who, Player)> = Vec::new();
    for person in people {
        let mut others: Vec<_> = there.iter_mut().map(|(other, player)| (*other, player)).collect();
        let player = enter(running, person, &mut others).await;
        there.push((person, player));
    }
    let players: Vec<_> = there.into_iter().map(|(_, player)| player).collect();
    players
        .try_into()
        .unwrap_or_else(|_| unreachable!("one player per person"))
}

/// Reads until those named appear and an entry is confirmed, and returns the party packets met.
async fn reads_until(client: &mut Client, names: &[&str], entering: bool) -> Vec<Packet> {
    let mut missing = names.to_vec();
    let mut unconfirmed = entering;
    let mut parties = Vec::new();
    while unconfirmed || !missing.is_empty() {
        let packet = client.receive().await;
        if PARTY_CODES.contains(&packet.code()) {
            parties.push(packet.clone());
        }
        if is_entry(&packet) {
            unconfirmed = false;
        }
        let Some(appeared) = PlayersAppear::read(&packet, TextEncoding::Ascii).unwrap() else {
            continue;
        };
        missing.retain(|name| {
            !appeared
                .players
                .iter()
                .any(|player| player.name.trim_end_matches('\0') == *name)
        });
    }
    parties
}

pub(super) fn is_entry(packet: &Packet) -> bool {
    packet.code() == 0xf3 && packet.body().first() == Some(&3)
}

/// The next party packet, whatever else the world has to tell before it.
pub(super) async fn told(player: &mut Player) -> Packet {
    // Bounded as a whole: the periodic life would keep renewing a limit set per packet.
    let next = async {
        loop {
            let packet = player.client.receive().await;
            if PARTY_CODES.contains(&packet.code()) {
                return packet;
            }
        }
    };
    tokio::time::timeout(WAIT, next).await.expect("a party packet")
}

pub(super) async fn invite(from: &mut Player, key: [u8; 2]) {
    let request = Packet::encrypted_short(0x40, &key).unwrap();
    from.client.send(request).await;
}

async fn answer(from: &mut Player, accept: u8, [high, low]: [u8; 2]) {
    let answer = Packet::encrypted_short(0x41, &[accept, high, low]).unwrap();
    from.client.send(answer).await;
}

pub(super) async fn accept(from: &mut Player, inviter: [u8; 2]) {
    answer(from, 1, inviter).await;
}

pub(super) async fn refuse(from: &mut Player, inviter: [u8; 2]) {
    answer(from, 0, inviter).await;
}

/// Leaves by naming its own place, or expels by naming another's.
pub(super) async fn remove(from: &mut Player, place: u8) {
    from.client.send(Packet::short(0x43, &[place]).unwrap()).await;
}

pub(super) fn invitation_from([high, low]: [u8; 2]) -> [u8; 5] {
    [0xc1, 5, 0x40, high, low]
}

pub(super) fn result(code: u8) -> [u8; 4] {
    [0xc1, 4, 0x41, code]
}

/// The list of knights of level 1 with all their life, each in its place.
pub(super) fn list_of(members: &[(u8, Who)]) -> Vec<u8> {
    let members: Vec<_> = members.iter().map(|&(place, person)| (place, person, 110)).collect();
    list_with_maximums(&members)
}

/// The list of knights with 110 life out of the maximum given for each.
pub(super) fn list_with_maximums(members: &[(u8, Who, u32)]) -> Vec<u8> {
    let members: Vec<_> = members
        .iter()
        .map(|&(place, person, maximum)| (place, person, 110, maximum))
        .collect();
    list_with_life(&members)
}

/// The list of knights with the current and maximum life given for each.
pub(super) fn list_with_life(members: &[(u8, Who, u32, u32)]) -> Vec<u8> {
    let count = u8::try_from(members.len()).unwrap();
    let mut list = vec![0xc1, 5 + 24 * count, 0x42, u8::from(count > 0), count];
    for &(place, person, current, maximum) in members {
        let mut name = [0; 10];
        name[..person.name.len()].copy_from_slice(person.name.as_bytes());
        list.extend(name);
        list.extend([place, 0, person.cell[0], person.cell[1], 0, 0]);
        list.extend(current.to_le_bytes());
        list.extend(maximum.to_le_bytes());
    }
    list
}

/// The next party packet that is not a result.
pub(super) async fn told_after_results(player: &mut Player) -> Packet {
    let mut packet = told(player).await;
    while packet.code() == 0x41 {
        packet = told(player).await;
    }
    packet
}

/// Anything told to this player about parties would arrive first, so it was told nothing else.
pub(super) async fn expect_party(player: &mut Player, members: &[(u8, Who)]) {
    player.client.send(Packet::short(0x42, &[]).unwrap()).await;
    assert_eq!(told(player).await.as_bytes(), list_of(members));
}

/// For a request the world may or may not answer with a result before the list.
pub(super) async fn expect_party_after_results(player: &mut Player, members: &[(u8, Who)]) {
    player.client.send(Packet::short(0x42, &[]).unwrap()).await;
    assert_eq!(told_after_results(player).await.as_bytes(), list_of(members));
}

pub(super) async fn expect_told(player: &mut Player, members: &[(u8, Who)]) {
    assert_eq!(told(player).await.as_bytes(), list_of(members));
}

/// `guest` accepts an invitation of `leader`, and everyone in the party gets the resulting list.
pub(super) async fn join(leader: &mut Player, guest: &mut Player, others: &mut [&mut Player], members: &[(u8, Who)]) {
    invite(leader, guest.key).await;
    assert_eq!(told(guest).await.as_bytes(), invitation_from(leader.key));
    accept(guest, leader.key).await;
    expect_told(leader, members).await;
    expect_told(guest, members).await;
    for other in others {
        expect_told(other, members).await;
    }
}
