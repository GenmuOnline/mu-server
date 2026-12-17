//! What the files of `protocols/` say, as read from TOML.

use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub profile: String,
    pub module: String,
    pub description: String,
    pub types: Vec<String>,
    pub highest_world_code: u16,
    pub world_code_status: Status,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Direction {
    ClientToServer,
    ServerToClient,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Header {
    C1,
    C2,
}

impl Header {
    pub fn byte(self) -> u8 {
        match self {
            Header::C1 => 0xC1,
            Header::C2 => 0xC2,
        }
    }

    /// Where the code sits: after the header byte and the length field.
    pub fn code_at(self) -> usize {
        match self {
            Header::C1 => 2,
            Header::C2 => 3,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Header::C1 => "C1",
            Header::C2 => "C2",
        }
    }

    /// The header an encrypted message has once the cipher opened it.
    pub fn encrypted_byte(self) -> u8 {
        match self {
            Header::C1 => 0xC3,
            Header::C2 => 0xC4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Verified,
    Inferred,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FieldKind {
    U8,
    U16Le,
    U16Be,
    U32Le,
    WorldCode,
    NibbleHigh,
    Bytes,
    Secret,
    Text,
    List,
    Hole,
    Const,
}

impl FieldKind {
    pub fn name(self) -> &'static str {
        match self {
            FieldKind::U8 => "u8",
            FieldKind::U16Le => "u16-le",
            FieldKind::U16Be => "u16-be",
            FieldKind::U32Le => "u32-le",
            FieldKind::WorldCode => "world-code",
            FieldKind::NibbleHigh => "nibble-high",
            FieldKind::Bytes => "bytes",
            FieldKind::Secret => "secret",
            FieldKind::Text => "text",
            FieldKind::List => "list",
            FieldKind::Hole => "hole",
            FieldKind::Const => "const",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Charset {
    Client,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    pub at: usize,
    #[serde(rename = "type")]
    pub kind: FieldKind,
    pub name: Option<String>,
    pub length: Option<usize>,
    pub terminated: Option<bool>,
    pub charset: Option<Charset>,
    #[serde(default)]
    pub plain: bool,
    pub value: Option<u8>,
    pub count: Option<String>,
    pub stride: Option<usize>,
    #[serde(default)]
    pub each: Vec<Field>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Example {
    pub source: String,
    pub bytes: String,
    pub value: toml::Table,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub message: String,
    pub direction: Direction,
    pub header: Header,
    pub code: u8,
    pub subcode: Option<u8>,
    pub status: Status,
    pub sent_when: String,
    pub effect: String,
    pub evidence: Vec<String>,
    pub length: Option<usize>,
    #[serde(default)]
    pub exact_length: bool,
    #[serde(default)]
    pub encrypted: bool,
    #[serde(default)]
    pub manual: bool,
    #[serde(default)]
    pub field: Vec<Field>,
    #[serde(default)]
    pub example: Vec<Example>,
}

impl Message {
    /// The first position a field may use: after the header, the length field, the code and the subcode.
    pub fn first_free(&self) -> usize {
        self.header.code_at() + 1 + usize::from(self.subcode.is_some())
    }

    pub fn header_byte(&self) -> u8 {
        if self.encrypted {
            self.header.encrypted_byte()
        } else {
            self.header.byte()
        }
    }

    pub fn list(&self) -> Option<&Field> {
        self.field.iter().find(|field| field.kind == FieldKind::List)
    }

    /// Fields whose value is the length of a list: the list says it, so the message does not carry it.
    pub fn is_count_of_a_list(&self, field: &Field) -> bool {
        match (&field.name, self.list().and_then(|list| list.count.as_ref())) {
            (Some(name), Some(count)) => name == count,
            _ => false,
        }
    }
}

impl Message {
    pub fn uses_client_encoding(&self) -> bool {
        self.field
            .iter()
            .any(|field| field.charset.is_some() || field.entries_use_client_encoding())
    }

    pub fn uses(&self, kind: FieldKind) -> bool {
        let is_kind = |field: &Field| field.kind == kind;
        self.field
            .iter()
            .any(|field| is_kind(field) || field.each.iter().any(is_kind))
    }
}

impl Field {
    pub fn entries_use_client_encoding(&self) -> bool {
        self.each.iter().any(|field| field.charset.is_some())
    }

    /// Bytes the field takes in the packet; a list has no fixed size.
    pub fn size(&self) -> Option<usize> {
        match self.kind {
            FieldKind::U8 | FieldKind::Const | FieldKind::NibbleHigh => Some(1),
            FieldKind::U32Le => Some(4),
            FieldKind::U16Le | FieldKind::U16Be | FieldKind::WorldCode => Some(2),
            FieldKind::Text | FieldKind::Hole | FieldKind::Bytes | FieldKind::Secret => Some(self.length.unwrap_or(1)),
            FieldKind::List => None,
        }
    }

    pub fn label(&self) -> String {
        self.name
            .clone()
            .unwrap_or_else(|| format!("{} at {}", self.kind.name(), self.at))
    }
}
