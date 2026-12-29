//! The life each party member is told about, once a second.

use game::{CombatAttributes, CountedHands, WeaponReach};

use super::*;
use crate::world_thread::PlayerCombat;

const SECOND: Duration = Duration::from_secs(1);
const MILLISECOND: Duration = Duration::from_millis(1);
const THIRD: u16 = 3;
const FOURTH: u16 = 4;
const PARTY_LIFE: u8 = 0x44;
// A result no request produces, so it marks where the reading stops.
const MARKER: [u8; 4] = [0xc1, 4, 0x41, 0xee];

fn with_maximum_life(max_health: f32) -> CombatAttributes {
    CombatAttributes {
        level: 1,
        right_hand: [1, 2],
        left_hand: [1, 2],
        counted_hands: CountedHands::Left,
        reach: WeaponReach::Hand,
        magic_damage: [1, 2],
        energy: 10,
        magic_rise: 0,
        attack_rating: 1,
        defense: 1,
        dodge: 1,
        attack_speed: 1,
        magic_speed: 1,
        attack_interval_speed: 1,
        critical_rate: 0,
        excellent_rate: 0,
        damage_reduction: 0,
        damage_reflect: 0,
        equipment_recovery: Default::default(),
        zen_bonus_percent: 0,
        damage_bonus: 0,
        ammunition_damage: None,
        resistances: [0; 4],
        substitutions: Default::default(),
        max_health,
        max_mana: 1.0,
        max_ag: 1,
    }
}

impl Member {
    /// The life packets this member has been sent since the last call.
    async fn life_packets(&mut self) -> Vec<Vec<u8>> {
        self.packets_of(PARTY_LIFE).await
    }

    async fn packets_of(&mut self, code: u8) -> Vec<Vec<u8>> {
        let marker = Packet::short(MARKER[2], &MARKER[3..]).expect("marker");
        self.outbox.push(marker).expect("queued");
        let mut unread = Vec::new();
        let mut life = Vec::new();
        loop {
            let packet = self.next_packet(&mut unread).await;
            if packet == MARKER {
                break;
            }
            life.push(packet);
        }
        life.retain(|packet| packet.get(2) == Some(&code));
        life
    }

    async fn next_packet(&mut self, unread: &mut Vec<u8>) -> Vec<u8> {
        loop {
            if let Some(packet) = take_packet(unread) {
                return packet;
            }
            let mut chunk = [0; 512];
            let read = timeout(Duration::from_secs(3), self.socket.read(&mut chunk))
                .await
                .expect("the marker arrives")
                .expect("read");
            assert_ne!(read, 0, "connection closed");
            unread.extend_from_slice(&chunk[..read]);
        }
    }
}

impl Stage {
    /// Gives a disconnected member a new connection, as a returning session does.
    async fn reconnect(&mut self, member: &mut Member, index: u16) {
        member.socket = TcpStream::connect(self.address).await.expect("connect");
        member.outbox = self.outboxes.recv().await.expect("outbox");
        let (attached, mut position) = oneshot::channel();
        self.sim.handle(ToWorld::Reattach {
            player: member.player,
            player_index: index,
            outbox: member.outbox.clone(),
            session: None,
            introduce: Box::new(|_, _| true),
            attached,
        });
        position.try_recv().expect("reattached");
    }
}

fn set_life(sim: &mut Simulation, member: &Member, life: f32, maximum: f32) {
    let client = sim.clients.get_mut(&member.player).expect("joined");
    client.combat = Some(PlayerCombat::entering(with_maximum_life(maximum), life, 1.0));
}

fn form(sim: &mut Simulation, (leader, leader_index): (&Member, u16), (guest, guest_index): (&Member, u16)) {
    let at = sim.party_epoch;
    let invite = PartyAction::Invite(guest_index);
    sim.handle_party((leader.player, leader_index, &leader.outbox), invite, at);
    let answer = PartyAction::Answer {
        inviter: leader_index,
        accept: true,
    };
    sim.handle_party((guest.player, guest_index, &guest.outbox), answer, at);
    assert!(sim.party_slots(guest.player).is_some(), "the party formed");
}

fn life_of(entries: &[u8]) -> Vec<u8> {
    let count = u8::try_from(entries.len()).expect("a party");
    [&[0xc1, 4 + count, PARTY_LIFE, count], entries].concat()
}

/// Anna leads Bruno; Anna has all her life and Bruno half of his.
async fn pair() -> (Stage, Member, Member) {
    let mut stage = Stage::new().await;
    let anna = stage.join("Anna", LEADER, Cell { x: 141, y: 74 }).await;
    let bruno = stage.join("Bruno", GUEST, Cell { x: 142, y: 74 }).await;
    set_life(&mut stage.sim, &anna, 110.0, 110.0);
    set_life(&mut stage.sim, &bruno, 55.0, 110.0);
    form(&mut stage.sim, (&anna, LEADER), (&bruno, GUEST));
    (stage, anna, bruno)
}

#[tokio::test]
async fn every_member_hears_the_life_of_the_whole_party_once_a_second() {
    let (mut stage, mut anna, mut bruno) = pair().await;
    let round = vec![life_of(&[0x0a, 0x15])];

    stage.sim.turn(SECOND - MILLISECOND);
    assert!(anna.life_packets().await.is_empty());

    for second in [1, 2] {
        stage.sim.turn(SECOND * second);
        assert_eq!(anna.life_packets().await, round, "second {second}");
        assert_eq!(bruno.life_packets().await, round, "second {second}");
        stage.sim.turn(SECOND * second + SECOND - MILLISECOND);
        assert!(anna.life_packets().await.is_empty(), "within second {second}");
    }
}

#[tokio::test]
async fn a_stalled_world_sends_one_round_and_not_the_ones_it_missed() {
    let (mut stage, mut anna, _bruno) = pair().await;
    stage.sim.turn(SECOND);
    anna.life_packets().await;

    stage.sim.turn(SECOND * 5);
    assert_eq!(anna.life_packets().await.len(), 1);
    stage.sim.turn(SECOND * 6 - MILLISECOND);
    assert!(anna.life_packets().await.is_empty());
    stage.sim.turn(SECOND * 6);
    assert_eq!(anna.life_packets().await.len(), 1);
}

#[tokio::test]
async fn life_is_told_in_whole_tenths_of_the_maximum_rounding_down() {
    let (mut stage, mut anna, bruno) = pair().await;
    let cases = [
        (110.0, 110.0, 10),
        (109.0, 110.0, 9),
        (55.0, 110.0, 5),
        (54.0, 110.0, 4),
        (11.0, 110.0, 1),
        (10.0, 110.0, 0),
        (110.0, 220.0, 5),
    ];

    for (second, (life, maximum, tenths)) in (1..).zip(cases) {
        set_life(&mut stage.sim, &bruno, life, maximum);
        stage.sim.turn(SECOND * second);
        let told = anna.life_packets().await;
        assert_eq!(told, [life_of(&[0x0a, 0x10 | tenths])], "{life} of {maximum}");
    }
}

// One thousandth short of 90 percent, which single precision division rounds up to it.
#[tokio::test]
async fn life_a_thousandth_short_of_the_next_tenth_is_not_rounded_up_to_it() {
    let (mut stage, mut anna, bruno) = pair().await;
    set_life(&mut stage.sim, &bruno, 8_195.399, 9_106.0);

    stage.sim.turn(SECOND);

    assert_eq!(anna.life_packets().await, [life_of(&[0x0a, 0x18])]);
}

#[tokio::test]
async fn a_maximum_raised_after_entering_is_the_one_measured_against() {
    let (mut stage, mut anna, bruno) = pair().await;
    let client = stage.sim.clients.get_mut(&bruno.player).expect("joined");
    let combat = client.combat.as_mut().expect("a character");
    combat.refit(with_maximum_life(220.0)).expect("new equipment");

    stage.sim.turn(SECOND);

    assert_eq!(anna.life_packets().await, [life_of(&[0x0a, 0x12])]);
}

#[tokio::test]
async fn a_member_without_life_left_is_told_with_none() {
    let (mut stage, mut anna, bruno) = pair().await;
    let client = stage.sim.clients.get_mut(&bruno.player).expect("joined");
    assert!(client.combat.as_mut().expect("a character").damage(1000));

    stage.sim.turn(SECOND);

    assert_eq!(anna.life_packets().await, [life_of(&[0x0a, 0x10])]);
}

/// Anna leads Bruno, Carla and Dario, in that order.
async fn four() -> (Stage, Member, [Member; 3]) {
    let (mut stage, anna, bruno) = pair().await;
    let carla = stage.join("Carla", THIRD, Cell { x: 143, y: 74 }).await;
    let dario = stage.join("Dario", FOURTH, Cell { x: 140, y: 74 }).await;
    set_life(&mut stage.sim, &carla, 55.0, 110.0);
    set_life(&mut stage.sim, &dario, 22.0, 110.0);
    form(&mut stage.sim, (&anna, LEADER), (&carla, THIRD));
    form(&mut stage.sim, (&anna, LEADER), (&dario, FOURTH));
    (stage, anna, [bruno, carla, dario])
}

fn leave_place(sim: &mut Simulation, (member, index): (&Member, u16), place: u8) {
    let at = sim.party_epoch;
    let leave = PartyAction::Leave(place);
    sim.handle_party((member.player, index, &member.outbox), leave, at);
}

#[tokio::test]
async fn those_behind_a_leaver_move_up_a_place() {
    let (mut stage, mut anna, [bruno, _carla, _dario]) = four().await;
    leave_place(&mut stage.sim, (&bruno, GUEST), 1);

    stage.sim.turn(SECOND);

    assert_eq!(anna.life_packets().await, [life_of(&[0x0a, 0x15, 0x22])]);
}

#[tokio::test]
async fn a_newcomer_takes_the_last_place() {
    let (mut stage, mut anna, [bruno, _carla, _dario]) = four().await;
    leave_place(&mut stage.sim, (&bruno, GUEST), 1);
    set_life(&mut stage.sim, &bruno, 55.0, 110.0);
    form(&mut stage.sim, (&anna, LEADER), (&bruno, GUEST));

    stage.sim.turn(SECOND);

    assert_eq!(anna.life_packets().await, [life_of(&[0x0a, 0x15, 0x22, 0x35])]);
}

#[tokio::test]
async fn the_leader_expels_whoever_is_now_shown_in_a_place() {
    let (mut stage, mut anna, [bruno, _carla, _dario]) = four().await;
    leave_place(&mut stage.sim, (&bruno, GUEST), 1);
    leave_place(&mut stage.sim, (&anna, LEADER), 1);

    stage.sim.turn(SECOND);

    assert_eq!(anna.life_packets().await, [life_of(&[0x0a, 0x12])]);
}

#[tokio::test]
async fn a_disconnected_member_is_still_listed_and_is_sent_nothing() {
    let (mut stage, mut anna, mut bruno) = pair().await;
    stage.sim.detach(bruno.player);

    stage.sim.turn(SECOND);

    assert_eq!(anna.life_packets().await, [life_of(&[0x0a, 0x15])]);
    assert!(bruno.life_packets().await.is_empty());
}

#[tokio::test]
async fn a_returning_member_is_told_the_life_of_the_party_again() {
    let (mut stage, _anna, mut bruno) = pair().await;
    stage.sim.detach(bruno.player);
    stage.sim.turn(SECOND);

    stage.reconnect(&mut bruno, GUEST).await;
    stage.sim.turn(SECOND * 2);

    assert_eq!(bruno.life_packets().await, [life_of(&[0x0a, 0x15])]);
}

#[tokio::test]
async fn each_party_hears_only_of_its_own_members() {
    let (mut stage, mut anna, _bruno) = pair().await;
    let mut carla = stage.join("Carla", THIRD, Cell { x: 143, y: 74 }).await;
    let dario = stage.join("Dario", FOURTH, Cell { x: 140, y: 74 }).await;
    set_life(&mut stage.sim, &carla, 33.0, 110.0);
    set_life(&mut stage.sim, &dario, 22.0, 110.0);
    form(&mut stage.sim, (&carla, THIRD), (&dario, FOURTH));

    stage.sim.turn(SECOND);

    assert_eq!(anna.life_packets().await, [life_of(&[0x0a, 0x15])]);
    assert_eq!(carla.life_packets().await, [life_of(&[0x03, 0x12])]);
}

#[tokio::test]
async fn a_disbanded_party_hears_no_more_of_anyone() {
    let (mut stage, mut anna, mut bruno) = pair().await;
    stage.sim.turn(SECOND);
    anna.life_packets().await;
    bruno.life_packets().await;
    let at = stage.sim.party_epoch;
    let sim = &mut stage.sim;
    sim.handle_party((anna.player, LEADER, &anna.outbox), PartyAction::Leave(0), at);

    sim.turn(SECOND * 2);

    assert!(anna.life_packets().await.is_empty());
    assert!(bruno.life_packets().await.is_empty());
}

#[tokio::test]
async fn a_hidden_members_life_changes_only_on_its_own_screen() {
    let (mut stage, mut anna, mut bruno) = pair().await;
    assert!(stage.sim.world.set_hidden(bruno.player, true, &mut Vec::new()));
    let slots = stage.sim.party_slots(bruno.player).expect("party");
    for (life, tenths) in [(55.0, 5), (22.0, 2)] {
        set_life(&mut stage.sim, &bruno, life, 110.0);
        stage.sim.party_life(slots);
        assert_eq!(anna.life_packets().await, [life_of(&[0x0a, 0x10])]);
        assert_eq!(bruno.life_packets().await, [life_of(&[0x0a, 0x10 | tenths])]);
    }
}

#[tokio::test]
async fn the_party_roster_updates_when_a_member_hides_and_returns() {
    let (mut stage, mut anna, bruno) = pair().await;
    let initial = anna.packets_of(0x42).await;
    let initial = initial.last().expect("roster on joining");
    let actor = crate::world_thread::ConnectionIdentity {
        player: bruno.player,
        index: GUEST,
    };

    assert!(matches!(
        stage.sim.set_hidden(actor, true),
        crate::world_thread::VisibilityOutcome::Applied
    ));
    let hidden = anna.packets_of(0x42).await;
    assert_eq!(hidden.len(), 1, "the hidden roster is sent immediately");
    assert_eq!(&hidden[0][29..39], b"Bruno\0\0\0\0\0");
    assert_eq!(&hidden[0][40..53], &[0; 13]);

    assert!(matches!(
        stage.sim.set_hidden(actor, false),
        crate::world_thread::VisibilityOutcome::Applied
    ));
    assert_eq!(anna.packets_of(0x42).await, std::slice::from_ref(initial));
}
