use std::collections::BTreeSet;
use std::num::{NonZeroU32, NonZeroU64};
use std::time::{Duration, Instant};

use game::{Attribute, MonsterKind};
use serde::Deserialize;
use toml::Spanned;

use crate::{ContentError, Source};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default, rename = "monster")]
    monsters: Vec<Record>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    key: Spanned<String>,
    number: Spanned<u16>,
    attribute: u8,
    level: u16,
    life: Spanned<u32>,
    damage: Spanned<[u32; 2]>,
    defense: u32,
    magic_defense: u32,
    accuracy: u32,
    evasion: u32,
    move_range: u8,
    attack_type: u16,
    attack_range: u8,
    view_range: u8,
    move_milliseconds: Spanned<u64>,
    attack_milliseconds: Spanned<u64>,
    respawn_seconds: Spanned<u64>,
    item_rate: u32,
    money_rate: u32,
    max_item_level: u8,
    skill: u16,
    resistances: [u8; 4],
}

pub(crate) fn load(source: &Source) -> Result<Vec<MonsterKind>, ContentError> {
    let file: File = source.parse()?;
    let mut keys = BTreeSet::new();
    let mut numbers = BTreeSet::new();
    file.monsters
        .into_iter()
        .map(|record| {
            let key = record.key.get_ref();
            if !is_key(key) {
                return Err(source.wrong(&record.key, format!("invalid monster key {key:?}")));
            }
            if !keys.insert(key.clone()) {
                return Err(source.wrong(&record.key, format!("duplicate monster key {key:?}")));
            }
            let number = *record.number.get_ref();
            if !numbers.insert(number) {
                let reason = format!("duplicate monster number {number} for {key:?}");
                return Err(source.wrong(&record.number, reason));
            }
            record.into_kind(source)
        })
        .collect()
}

pub(crate) fn is_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

impl Record {
    fn into_kind(self, source: &Source) -> Result<MonsterKind, ContentError> {
        let [move_interval, attack_interval, respawn] = self.periods(source, self.key.get_ref())?;
        let key = self.key.into_inner();
        let life = NonZeroU32::new(*self.life.get_ref())
            .ok_or_else(|| source.wrong(&self.life, format!("monster {key:?}: life must be positive")))?;
        let [min_damage, max_damage] = *self.damage.get_ref();
        if min_damage > max_damage {
            let reason = format!("monster {key:?}: damage minimum exceeds maximum");
            return Err(source.wrong(&self.damage, reason));
        }
        Ok(MonsterKind {
            key,
            number: self.number.into_inner(),
            attribute: Attribute(self.attribute),
            level: self.level,
            life,
            min_damage,
            max_damage,
            defense: self.defense,
            magic_defense: self.magic_defense,
            accuracy: self.accuracy,
            evasion: self.evasion,
            move_range: self.move_range,
            attack_type: self.attack_type,
            attack_range: self.attack_range,
            view_range: self.view_range,
            move_interval,
            attack_interval,
            respawn,
            item_rate: divisor(self.item_rate),
            money_rate: divisor(self.money_rate),
            max_item_level: self.max_item_level,
            skill: self.skill,
            resistances: self.resistances,
        })
    }

    fn periods(&self, source: &Source, key: &str) -> Result<[Duration; 3], ContentError> {
        let now = Instant::now();
        let period = |value: &Spanned<u64>, field: &str, unit: fn(u64) -> Duration, margin: Duration| {
            let wrong = |reason: &str| source.wrong(value, format!("monster {key:?}: {field} {reason}"));
            let amount = NonZeroU64::new(*value.get_ref()).ok_or_else(|| wrong("must be positive"))?;
            let period = unit(amount.get());
            // Same headroom as the loot periods: twice the delay must fit in the clock.
            match now.checked_add(period.saturating_add(margin).saturating_mul(2)) {
                Some(_) => Ok(period),
                None => Err(wrong("exceeds the clock's supported duration")),
            }
        };
        let milliseconds = Duration::from_millis;
        Ok([
            period(
                &self.move_milliseconds,
                "move_milliseconds",
                milliseconds,
                Duration::ZERO,
            )?,
            period(
                &self.attack_milliseconds,
                "attack_milliseconds",
                milliseconds,
                Duration::ZERO,
            )?,
            // A respawn may wait one second more than configured.
            period(
                &self.respawn_seconds,
                "respawn_seconds",
                Duration::from_secs,
                Duration::from_secs(1),
            )?,
        ])
    }
}

// 1.02i raises a zero divisor to one when it uses it.
fn divisor(rate: u32) -> NonZeroU32 {
    NonZeroU32::new(rate).unwrap_or(NonZeroU32::MIN)
}
