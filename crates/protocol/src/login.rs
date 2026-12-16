//! The messages of the entry server: what a client asks and what it is told.

use crate::{Kind, Packet, PacketError};

const CODE_HELLO: u8 = 0x00;
const CODE_LAUNCHER_VERSION: u8 = 0x05;
const CODE_LAUNCHER_ACCEPTED: u8 = 0x02;
const CODE_WORLDS: u8 = 0xF4;
const SUBCODE_WORLD_LIST_REQUEST: u8 = 0x02;
const SUBCODE_SELECT_WORLD: u8 = 0x03;
const SUBCODE_WORLD_LIST: u8 = 0x06;
const SUBCODE_WORLD_ADDRESS: u8 = 0x03;
const HELLO_BODY: u8 = 0x01;
const LAUNCHER_ACCEPTED_BODY: u8 = 0x00;
const ADDRESS_FIELD_LENGTH: usize = 16;
const WORLD_LIST_ENTRY_LENGTH: usize = 4;

/// What the address field holds at most: the last byte is the terminating zero.
pub const MAX_HOST_LENGTH: usize = ADDRESS_FIELD_LENGTH - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    LauncherVersion { major: u8, minor: u8, patch: u8 },
    WorldList,
    SelectWorld { code: u16 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldEntry {
    pub code: u16,
    pub load: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Hello,
    LauncherAccepted,
    WorldList(Vec<WorldEntry>),
    WorldAddress { host: String, port: u16 },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    #[error("packet {code:#04x} needs {needed} bytes after its length but has {found}")]
    Truncated { code: u8, needed: usize, found: usize },
    #[error("the world list says {count} worlds but carries {bytes} bytes of them")]
    WrongWorldCount { count: usize, bytes: usize },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WriteError {
    #[error("host is {length} bytes long and only {max} fit in the address field")]
    HostTooLong { length: usize, max: usize },
    #[error("{count} worlds do not fit in a list")]
    TooManyWorlds { count: usize },
    #[error(transparent)]
    Packet(#[from] PacketError),
}

/// `None` means the code is not one this server answers; the caller decides what that costs.
pub fn read_request(packet: &Packet) -> Result<Option<Request>, ReadError> {
    if packet.kind() != Kind::C1 {
        return Ok(None);
    }
    match packet.code() {
        CODE_LAUNCHER_VERSION => read_launcher_version(packet.body()).map(Some),
        CODE_WORLDS => read_world_request(packet.body()),
        _ => Ok(None),
    }
}

fn read_launcher_version(body: &[u8]) -> Result<Request, ReadError> {
    let &[major, minor, patch, ..] = body else {
        return Err(truncated(CODE_LAUNCHER_VERSION, 3, body));
    };
    Ok(Request::LauncherVersion { major, minor, patch })
}

fn read_world_request(body: &[u8]) -> Result<Option<Request>, ReadError> {
    match body {
        [] => Err(truncated(CODE_WORLDS, 1, body)),
        [SUBCODE_WORLD_LIST_REQUEST, ..] => Ok(Some(Request::WorldList)),
        [SUBCODE_SELECT_WORLD, low, high, ..] => Ok(Some(Request::SelectWorld {
            code: u16::from_le_bytes([*low, *high]),
        })),
        [SUBCODE_SELECT_WORLD, ..] => Err(truncated(CODE_WORLDS, 3, body)),
        _ => Ok(None),
    }
}

fn truncated(code: u8, needed: usize, body: &[u8]) -> ReadError {
    ReadError::Truncated {
        code,
        needed,
        found: body.len(),
    }
}

/// `None` means the packet is not the world list.
pub fn read_world_list(packet: &Packet) -> Result<Option<Vec<WorldEntry>>, ReadError> {
    if packet.kind() != Kind::C2 || packet.code() != CODE_WORLDS {
        return Ok(None);
    }
    match packet.body() {
        [SUBCODE_WORLD_LIST, high, low, worlds @ ..] => {
            read_worlds(usize::from(u16::from_be_bytes([*high, *low])), worlds).map(Some)
        }
        [SUBCODE_WORLD_LIST, ..] => Err(truncated(CODE_WORLDS, 3, packet.body())),
        _ => Ok(None),
    }
}

fn read_worlds(count: usize, bytes: &[u8]) -> Result<Vec<WorldEntry>, ReadError> {
    let (worlds, rest) = bytes.as_chunks::<WORLD_LIST_ENTRY_LENGTH>();
    if worlds.len() != count || !rest.is_empty() {
        return Err(ReadError::WrongWorldCount {
            count,
            bytes: bytes.len(),
        });
    }
    let entry = |&[low, high, load, _]: &[u8; WORLD_LIST_ENTRY_LENGTH]| WorldEntry {
        code: u16::from_le_bytes([low, high]),
        load,
    };
    Ok(worlds.iter().map(entry).collect())
}

pub fn write_reply(reply: &Reply) -> Result<Packet, WriteError> {
    match reply {
        Reply::Hello => Ok(Packet::short(CODE_HELLO, &[HELLO_BODY])?),
        Reply::LauncherAccepted => Ok(Packet::short(CODE_LAUNCHER_ACCEPTED, &[LAUNCHER_ACCEPTED_BODY])?),
        Reply::WorldList(worlds) => write_world_list(worlds),
        Reply::WorldAddress { host, port } => write_world_address(host, *port),
    }
}

fn write_world_list(worlds: &[WorldEntry]) -> Result<Packet, WriteError> {
    let count = u16::try_from(worlds.len()).map_err(|_| WriteError::TooManyWorlds { count: worlds.len() })?;
    let mut body = vec![SUBCODE_WORLD_LIST];
    body.extend_from_slice(&count.to_be_bytes());
    for world in worlds {
        body.extend_from_slice(&world.code.to_le_bytes());
        body.extend_from_slice(&[world.load, 0x00]);
    }
    Ok(Packet::long(CODE_WORLDS, &body)?)
}

fn write_world_address(host: &str, port: u16) -> Result<Packet, WriteError> {
    if host.len() > MAX_HOST_LENGTH {
        return Err(WriteError::HostTooLong {
            length: host.len(),
            max: MAX_HOST_LENGTH,
        });
    }
    let mut body = vec![SUBCODE_WORLD_ADDRESS];
    body.extend_from_slice(host.as_bytes());
    body.resize(1 + ADDRESS_FIELD_LENGTH, 0x00);
    body.extend_from_slice(&port.to_le_bytes());
    Ok(Packet::short(CODE_WORLDS, &body)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::BytesMut;

    fn bytes_of(hex: &str) -> Vec<u8> {
        let digits: Vec<u8> = hex
            .lines()
            .filter(|line| !line.starts_with('#'))
            .flat_map(str::bytes)
            .filter(|byte| !byte.is_ascii_whitespace())
            .collect();
        digits
            .chunks(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect()
    }

    fn packet_of(hex: &str) -> Packet {
        let mut buffer = BytesMut::from(&bytes_of(hex)[..]);
        let packet = crate::split(&mut buffer, 1024).unwrap().unwrap();
        assert!(buffer.is_empty(), "fixture holds more than one packet");
        packet
    }

    macro_rules! fixture {
        ($name:literal) => {
            include_str!(concat!("../../../tests/fixtures/connectserver/", $name, ".hex"))
        };
    }

    fn request_of(hex: &str) -> Result<Option<Request>, ReadError> {
        read_request(&packet_of(hex))
    }

    #[test]
    fn reads_the_world_list_request() {
        assert_eq!(request_of(fixture!("client-world-list")), Ok(Some(Request::WorldList)));
    }

    #[test]
    fn reads_the_world_code_low_byte_first() {
        assert_eq!(
            request_of(fixture!("client-select-world-0")),
            Ok(Some(Request::SelectWorld { code: 0 }))
        );
        assert_eq!(
            request_of(fixture!("client-select-world-99")),
            Ok(Some(Request::SelectWorld { code: 99 }))
        );
        assert_eq!(request_of("C106F4032C01"), Ok(Some(Request::SelectWorld { code: 300 })));
    }

    #[test]
    fn reads_the_launcher_version() {
        assert_eq!(
            request_of(fixture!("client-launcher-0.97.02")),
            Ok(Some(Request::LauncherVersion {
                major: 0,
                minor: 97,
                patch: 2
            }))
        );
    }

    #[test]
    fn leaves_other_codes_to_whoever_handles_them() {
        for hex in [
            fixture!("client-unknown-code-99"),
            fixture!("client-unknown-subcode-f409"),
            fixture!("client-enter-game"),
            "C10310",
            "C10311",
        ] {
            assert_eq!(request_of(hex), Ok(None), "{hex}");
        }
    }

    #[test]
    fn does_not_read_the_forms_the_1_02i_client_never_sends() {
        for hex in [
            fixture!("client-old-version-01"),
            fixture!("client-old-version-06"),
            fixture!("client-old-version-07"),
            fixture!("client-list-f404"),
            fixture!("client-order-f500"),
        ] {
            assert_eq!(request_of(hex), Ok(None), "{hex}");
        }
    }

    #[test]
    fn ignores_a_request_in_a_long_packet() {
        assert_eq!(request_of("C20005F402"), Ok(None));
    }

    #[test]
    fn rejects_a_request_that_lacks_a_byte() {
        assert_eq!(
            request_of("C105F40300"),
            Err(ReadError::Truncated {
                code: 0xF4,
                needed: 3,
                found: 2
            })
        );
        assert_eq!(
            request_of("C105050061"),
            Err(ReadError::Truncated {
                code: 0x05,
                needed: 3,
                found: 2
            })
        );
        assert_eq!(
            request_of("C103F4"),
            Err(ReadError::Truncated {
                code: 0xF4,
                needed: 1,
                found: 0
            })
        );
    }

    fn written(reply: &Reply) -> Vec<u8> {
        write_reply(reply).unwrap().as_bytes().to_vec()
    }

    #[test]
    fn writes_hello_and_launcher_accepted() {
        assert_eq!(written(&Reply::Hello), bytes_of(fixture!("server-hello")));
        assert_eq!(
            written(&Reply::LauncherAccepted),
            bytes_of(fixture!("server-launcher-accepted"))
        );
    }

    #[test]
    fn writes_the_list_as_the_1_02_client_reads_it() {
        let list = Reply::WorldList(vec![WorldEntry { code: 0, load: 0 }]);
        assert_eq!(written(&list), bytes_of(fixture!("server-world-list-client")));
    }

    #[test]
    fn writes_code_and_load_of_every_world() {
        let list = Reply::WorldList(vec![WorldEntry { code: 0, load: 3 }, WorldEntry { code: 1, load: 40 }]);
        assert_eq!(
            written(&list),
            [0xC2, 0x00, 0x0F, 0xF4, 0x06, 0x00, 0x02, 0, 0, 3, 0, 1, 0, 40, 0]
        );
    }

    #[test]
    fn reads_back_the_list_as_the_1_02_client_receives_it() {
        let list = packet_of(fixture!("server-world-list-client"));
        assert_eq!(read_world_list(&list), Ok(Some(vec![WorldEntry { code: 0, load: 0 }])));
    }

    #[test]
    fn reading_a_list_gives_back_every_world_written() {
        let worlds = vec![WorldEntry { code: 0, load: 3 }, WorldEntry { code: 300, load: 128 }];
        let list = write_reply(&Reply::WorldList(worlds.clone())).unwrap();
        assert_eq!(read_world_list(&list), Ok(Some(worlds)));
    }

    #[test]
    fn a_packet_that_is_not_the_list_is_not_read_as_one() {
        let hello = write_reply(&Reply::Hello).unwrap();
        let address = write_reply(&Reply::WorldAddress {
            host: "192.0.2.10".to_owned(),
            port: 55901,
        })
        .unwrap();
        assert_eq!(read_world_list(&hello), Ok(None));
        assert_eq!(read_world_list(&address), Ok(None));
    }

    #[test]
    fn rejects_a_list_whose_count_does_not_match_its_worlds() {
        let two_declared_one_present = packet_of("C2000BF406000200000000");
        assert_eq!(
            read_world_list(&two_declared_one_present),
            Err(ReadError::WrongWorldCount { count: 2, bytes: 4 })
        );
    }

    #[test]
    fn rejects_a_list_cut_before_its_count() {
        assert_eq!(
            read_world_list(&packet_of("C20005F406")),
            Err(ReadError::Truncated {
                code: 0xF4,
                needed: 3,
                found: 1
            })
        );
    }

    #[test]
    fn writes_the_world_address_with_the_port_low_byte_first() {
        let address = Reply::WorldAddress {
            host: "192.0.2.10".to_owned(),
            port: 55901,
        };
        assert_eq!(written(&address), bytes_of(fixture!("server-world-address")));
    }

    #[test]
    fn the_address_leaves_room_for_the_terminating_zero() {
        let fits = Reply::WorldAddress {
            host: "a".repeat(15),
            port: 1,
        };
        assert!(write_reply(&fits).is_ok());
        let too_long = Reply::WorldAddress {
            host: "a".repeat(16),
            port: 1,
        };
        assert_eq!(
            write_reply(&too_long),
            Err(WriteError::HostTooLong { length: 16, max: 15 })
        );
    }
}
