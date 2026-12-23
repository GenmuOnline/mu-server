//! One catalog record: read from the published file or built from a row, and written back.

use game::items::{EquipKind, OptionKind};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Published {
    pub(crate) durability: Durability,
    #[serde(rename = "item")]
    pub(crate) items: Vec<Definition>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Durability {
    pub(crate) normal_bonus: [u8; 16],
    pub(crate) excellent_bonus: u8,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Definition {
    pub(crate) key: String,
    pub(crate) client: Client,
    pub(crate) size: [u8; 2],
    pub(crate) durability: u16,
    pub(crate) base_level: u16,
    #[serde(default)]
    pub(crate) requirements: Requirements,
    pub(crate) equip: Option<String>,
    #[serde(default)]
    pub(crate) classes: Vec<Class>,
    pub(crate) weapon: Option<Weapon>,
    pub(crate) defense: Option<u16>,
    #[serde(default)]
    pub(crate) blocking: u16,
    #[serde(default)]
    pub(crate) max_level: u8,
    #[serde(default)]
    pub(crate) options: Vec<String>,
    #[serde(default)]
    pub(crate) resistance: [u8; 4],
    #[serde(default)]
    pub(crate) drops: bool,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Client {
    pub(crate) group: u8,
    pub(crate) number: u8,
    pub(crate) level: Option<u8>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Requirements {
    pub(crate) level: u16,
    pub(crate) strength: u16,
    pub(crate) agility: u16,
    pub(crate) vitality: u16,
    pub(crate) energy: u16,
    pub(crate) command: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Class {
    pub(crate) key: String,
    #[serde(default)]
    pub(crate) promoted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Weapon {
    pub(crate) damage: [u16; 2],
    pub(crate) attack_speed: u16,
}

pub(crate) fn equip_name(kind: EquipKind) -> &'static str {
    match kind {
        EquipKind::OneHand => "one_hand",
        EquipKind::Bow => "bow",
        EquipKind::Arrow => "arrow",
        EquipKind::Shield => "shield",
        EquipKind::Wings => "wings",
        EquipKind::Raven => "raven",
        EquipKind::Ring => "ring",
    }
}

pub(crate) fn option_name(option: OptionKind) -> &'static str {
    match option {
        OptionKind::Skill => "skill",
        OptionKind::Luck => "luck",
        OptionKind::Additional => "additional",
        OptionKind::Excellent => "excellent",
        OptionKind::WingSpecial => "wing_special",
    }
}

impl Definition {
    pub(crate) fn toml(&self) -> String {
        let mut lines = vec![
            "[[item]]".to_owned(),
            format!("key = \"{}\"", self.key),
            format!("client = {{ {} }}", self.client.fields()),
            format!("size = [{}, {}]", self.size[0], self.size[1]),
            format!("durability = {}", self.durability),
            format!("base_level = {}", self.base_level),
        ];
        self.write_equipment(&mut lines);
        if self.max_level > 0 {
            lines.push(format!("max_level = {}", self.max_level));
        }
        if !self.options.is_empty() {
            let names: Vec<_> = self.options.iter().map(|name| format!("\"{name}\"")).collect();
            lines.push(format!("options = [{}]", names.join(", ")));
        }
        if self.resistance != [0; 4] {
            lines.push(format!("resistance = {:?}", self.resistance));
        }
        if self.drops {
            lines.push("drops = true".to_owned());
        }
        lines.join("\n") + "\n"
    }

    fn write_equipment(&self, lines: &mut Vec<String>) {
        if self.requirements != Requirements::default() {
            lines.push(format!("requirements = {{ {} }}", self.requirements.fields()));
        }
        if let Some(equip) = &self.equip {
            lines.push(format!("equip = \"{equip}\""));
        }
        if !self.classes.is_empty() {
            let classes: Vec<_> = self.classes.iter().map(Class::toml).collect();
            lines.push(format!("classes = [{}]", classes.join(", ")));
        }
        if let Some(Weapon { damage, attack_speed }) = self.weapon {
            let [minimum, maximum] = damage;
            lines.push(format!(
                "weapon = {{ damage = [{minimum}, {maximum}], attack_speed = {attack_speed} }}"
            ));
        }
        if let Some(defense) = self.defense {
            lines.push(format!("defense = {defense}"));
        }
        if self.blocking > 0 {
            lines.push(format!("blocking = {}", self.blocking));
        }
    }
}

impl Client {
    fn fields(&self) -> String {
        let Self { group, number, level } = *self;
        let level = level.map_or(String::new(), |level| format!(", level = {level}"));
        format!("group = {group}, number = {number}{level}")
    }
}

impl Requirements {
    fn fields(&self) -> String {
        let named = [
            ("level", self.level),
            ("strength", self.strength),
            ("agility", self.agility),
            ("vitality", self.vitality),
            ("energy", self.energy),
            ("command", self.command),
        ];
        let present: Vec<_> = named
            .iter()
            .filter(|(_, value)| *value > 0)
            .map(|(name, value)| format!("{name} = {value}"))
            .collect();
        present.join(", ")
    }
}

impl Class {
    pub(crate) fn toml(&self) -> String {
        let promoted = if self.promoted { ", promoted = true" } else { "" };
        format!("{{ key = \"{}\"{promoted} }}", self.key)
    }
}
