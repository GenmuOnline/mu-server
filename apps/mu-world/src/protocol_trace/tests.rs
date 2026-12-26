use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use protocol::profiles::custom_1_02_09::game::{Attack, GroundItemsAppear, GroundItemsAppearItem, ObjectDied};

use super::*;

struct TestFolder(PathBuf);

impl TestFolder {
    fn new() -> Self {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        Self(std::env::temp_dir().join(format!("mu-protocol-trace-{}-{timestamp}", std::process::id())))
    }

    fn settings(&self) -> Settings {
        Settings {
            directory: self.0.clone(),
            seconds: 5.try_into().unwrap(),
            max_bytes: 4096.try_into().unwrap(),
            waiting_lines: 64.try_into().unwrap(),
        }
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn labels() -> Labels {
    Labels {
        world: 5,
        profile: "season-1".into(),
        client_version: "10209".into(),
    }
}

async fn wait_until_closed(capture: &Capture) {
    tokio::time::timeout(Duration::from_secs(3), capture.wait())
        .await
        .expect("the file writer closes");
}

#[tokio::test]
async fn a_capture_records_safe_gameplay_in_both_directions_and_the_write_result() {
    let folder = TestFolder::new();
    let capture = Capture::start(&folder.settings(), &labels()).unwrap();
    let peer = Peer::default();
    peer.entered("TraceKnight");
    assert!(peer.attach(peer.entry_for("TraceKnight").unwrap(), Arc::clone(&capture)));
    let attack = Attack {
        target: 41,
        action: 120,
        facing: 3,
    };
    peer.received(&attack.write().unwrap(), &ClientMessage::Attack(attack), false);
    let death = ObjectDied { key: 41 }.write().unwrap();
    let pile = GroundItemsAppear {
        items: vec![GroundItemsAppearItem {
            key: 0x8045,
            x: 179,
            y: 116,
            item: crate::profile::items::zen_floor_bytes(60_007).to_vec(),
        }],
    }
    .write()
    .unwrap();
    let notice = Packet::short(0x0d, b"private chat or notice").unwrap();
    peer.writing(&[death, notice, pile]).unwrap()(Ok(()));
    let failed = ObjectDied { key: 99 }.write().unwrap();
    peer.writing(&[failed]).unwrap()(Err(CloseReason::WriteTimeout));
    peer.read_error(&Packet::short(0xd7, b"private bytes").unwrap());
    peer.left("character left");
    wait_until_closed(&capture).await;

    let data = fs::read_to_string(&capture.path).unwrap();
    assert!(data.contains("protocol=custom_1_02_09"), "{data}");
    assert!(data.contains("\trx\treceived\tC1\tD7\t7\tAttack\ttarget=41"));
    assert!(data.contains("\tC1\t17\t5\tObjectDied\tobject=41"));
    assert!(data.contains("\tC2\t20\t16\tGroundItemsAppear\tground_key=69 new=true cell=179,116 zen=60007"));
    assert!(
        data.contains("\ttx\twrite-failed:write timeout\tC1\t17\t5\tObjectDied\tobject=99"),
        "{data}"
    );
    assert!(data.contains("\trx\tbad packet\tC1\tD7"));
    assert!(!data.contains("private") && !data.contains("TraceKnight"), "{data}");
}

#[tokio::test]
async fn a_trace_cannot_follow_a_reentered_character_or_exceed_its_size_budget() {
    let folder = TestFolder::new();
    let mut settings = folder.settings();
    let header_bytes = labels().header().len();
    settings.max_bytes = (header_bytes + 10).try_into().unwrap();
    let capture = Capture::start(&settings, &labels()).unwrap();
    let peer = Peer::default();
    peer.entered("Knight");
    let first_entry = peer.entry_for("Knight").unwrap();
    peer.left("character left");
    peer.entered("Knight");
    assert!(!peer.attach(first_entry, Arc::clone(&capture)));
    assert!(peer.attach(peer.entry_for("Knight").unwrap(), Arc::clone(&capture)));
    let death = ObjectDied { key: 99 }.write().unwrap();
    peer.writing(&[death]).unwrap()(Ok(()));
    wait_until_closed(&capture).await;

    assert_eq!(fs::read_to_string(&capture.path).unwrap().len(), header_bytes);
    assert!(capture.status().contains("size limit reached"));
    assert!(capture.status().contains("1 lines lost"));
    assert!(peer.capture().is_none());
}

#[tokio::test]
async fn an_idle_capture_finishes_at_its_deadline() {
    let folder = TestFolder::new();
    let mut settings = folder.settings();
    settings.seconds = 1.try_into().unwrap();
    let capture = Capture::start(&settings, &labels()).unwrap();

    wait_until_closed(&capture).await;
    assert!(capture.status().contains("closed (time limit reached)"));
    assert!(!capture.running());
}

#[test]
fn a_player_hit_is_recorded_as_an_object() {
    use protocol::profiles::custom_1_02_09::game::AttackResult;

    let packet = AttackResult {
        key: 4800,
        damage: 3,
        kind: 0,
    }
    .write()
    .unwrap();
    let trace = super::message::outgoing(&packet).unwrap().row(0, "tx", "written");

    assert!(trace.ends_with("\tAttackResult\tobject=4800 damage=3 kind=0\n"));
}
