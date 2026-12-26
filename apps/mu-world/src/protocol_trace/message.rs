use std::fmt::Write;

use protocol::profiles::custom_1_02_09::game::{
    ActionShown, AttackResult, ClientMessage, ExperienceGained, GroundItemsAppear, Moved, ObjectDied, ObjectPosition,
    PickUpResult,
};
use protocol::{Kind, Packet};

pub(super) struct Summary {
    name: &'static str,
    fields: String,
    kind: protocol::Kind,
    code: u8,
    length: usize,
}

impl Summary {
    fn new(packet: &Packet, name: &'static str, fields: String) -> Self {
        Self {
            name,
            fields,
            kind: packet.kind(),
            code: packet.code(),
            length: packet.as_bytes().len(),
        }
    }

    pub(super) fn row(&self, micros: u128, direction: &str, status: &str) -> String {
        format!(
            "{micros}\t{direction}\t{status}\t{:?}\t{:02X}\t{}\t{}\t{}\n",
            self.kind, self.code, self.length, self.name, self.fields
        )
    }
}

pub(super) fn incoming(packet: &Packet, message: &ClientMessage) -> Option<Summary> {
    let (name, fields) = match message {
        ClientMessage::ActionRequest(action) => (
            "ActionRequest",
            format!("action={} facing={}", action.action, action.facing),
        ),
        ClientMessage::Attack(hit) => (
            "Attack",
            format!("target={} action={} facing={}", hit.target, hit.action, hit.facing),
        ),
        ClientMessage::SkillAttack(attack) => (
            "SkillAttack",
            format!("skill={} target={}", attack.skill, attack.target),
        ),
        ClientMessage::Walk(walk) => (
            "Walk",
            format!(
                "from={},{} facing={} steps={:?}",
                walk.from_x, walk.from_y, walk.facing, walk.steps
            ),
        ),
        ClientMessage::PickUpItem(item) => ("PickUpItem", format!("ground_key={}", item.index)),
        _ => return None,
    };
    Some(Summary::new(packet, name, fields))
}

pub(super) fn read_error(packet: &Packet) -> Option<Summary> {
    matches!(packet.code(), 0x18 | 0x19 | 0x22 | 0xd3 | 0xd7)
        .then(|| Summary::new(packet, "InvalidGameplay", String::new()))
}

pub(super) fn outgoing(packet: &Packet) -> Option<Summary> {
    let (name, fields) = match packet.code() {
        0x18 => {
            let action = ActionShown::read(packet).ok()??;
            (
                "ActionShown",
                format!(
                    "object={} action={} facing={}",
                    action.key, action.action, action.facing
                ),
            )
        }
        0xdf => {
            let position = ObjectPosition::read(packet).ok()??;
            (
                "ObjectPosition",
                format!("object={} at={},{}", position.key, position.x, position.y),
            )
        }
        0xd7 => {
            let hit = AttackResult::read(packet).ok()??;
            (
                "AttackResult",
                format!("object={} damage={} kind={}", hit.key, hit.damage, hit.kind),
            )
        }
        0x16 => {
            let reward = ExperienceGained::read(packet).ok()??;
            (
                "ExperienceGained",
                format!(
                    "object={} xp={} damage={}",
                    reward.key, reward.experience, reward.damage
                ),
            )
        }
        0x17 => {
            let dead = ObjectDied::read(packet).ok()??;
            ("ObjectDied", format!("object={}", dead.key))
        }
        0x20 => return ground(packet),
        0x22 => return pickup(packet),
        0xd3 => return movement(packet),
        _ => return None,
    };
    Some(Summary::new(packet, name, fields))
}

fn movement(packet: &Packet) -> Option<Summary> {
    let moved = Moved::read(packet).ok()??;
    Some(Summary::new(
        packet,
        "Moved",
        format!(
            "object={} to={},{} facing={}",
            moved.key, moved.x, moved.y, moved.facing
        ),
    ))
}

fn ground(packet: &Packet) -> Option<Summary> {
    let items = GroundItemsAppear::read(packet).ok()??;
    let mut fields = String::new();
    for item in items.items {
        let _ = write!(
            fields,
            "ground_key={} new={} cell={},{} ",
            item.key & 0x7fff,
            item.key & 0x8000 != 0,
            item.x,
            item.y
        );
        if let Some(amount) = crate::profile::items::floor_zen_amount(&item.item) {
            let _ = write!(fields, "zen={amount} ");
        }
    }
    Some(Summary::new(packet, "GroundItemsAppear", fields))
}

fn pickup(packet: &Packet) -> Option<Summary> {
    let (name, fields) = if let (Kind::C3, [0xfe, high, upper, lower, low, 0]) = (packet.kind(), packet.body()) {
        let balance = u32::from_be_bytes([*high, *upper, *lower, *low]);
        ("ZenBalance", format!("balance={balance}"))
    } else {
        let pickup = PickUpResult::read(packet).ok()??;
        ("PickUpResult", format!("result={}", pickup.result))
    };
    Some(Summary::new(packet, name, fields))
}
