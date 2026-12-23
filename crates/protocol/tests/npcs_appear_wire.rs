use bytes::BytesMut;
use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::{NpcsAppear, NpcsAppearNpc};

const FIRST_KEY: u16 = 0x02b4;

fn monster(key: u16) -> NpcsAppearNpc {
    NpcsAppearNpc {
        key,
        class: 2,
        effects: 0,
        x: 142,
        y: 71,
        target_x: 142,
        target_y: 71,
        facing: 0xe0,
    }
}

fn monsters(count: u16) -> NpcsAppear {
    NpcsAppear {
        npcs: (0..count).map(|offset| monster(FIRST_KEY + offset)).collect(),
    }
}

fn wire(count: u8, length: u16) -> Vec<u8> {
    let mut bytes = vec![0xc2];
    bytes.extend(length.to_be_bytes());
    bytes.extend([0x13, count]);
    for offset in 0..u16::from(count) {
        bytes.extend((FIRST_KEY + offset).to_be_bytes());
        bytes.extend([0x00, 0x02, 0, 0, 0, 0, 142, 71, 142, 71, 0xe0, 0, 0, 0]);
    }
    bytes
}

fn packet_of(bytes: &[u8]) -> Packet {
    let Ok(Some(packet)) = protocol::split(&mut BytesMut::from(bytes), 0x2000) else {
        panic!("expected a complete monster appearance");
    };
    packet
}

#[test]
fn writes_74_monsters_in_1189_bytes() {
    assert_eq!(monsters(74).write().unwrap().as_bytes(), wire(74, 1189));
}

#[test]
fn writes_75_monsters_in_1205_bytes() {
    assert_eq!(monsters(75).write().unwrap().as_bytes(), wire(75, 1205));
}

#[test]
fn reads_74_monsters_with_their_keys_and_facing() {
    assert_eq!(NpcsAppear::read(&packet_of(&wire(74, 1189))), Ok(Some(monsters(74))));
}

#[test]
fn reads_75_monsters_with_their_keys_and_facing() {
    assert_eq!(NpcsAppear::read(&packet_of(&wire(75, 1205))), Ok(Some(monsters(75))));
}
