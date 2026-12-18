use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU8;
use std::path::PathBuf;

use game::ClassKey;
use game::items::{ItemKey, OptionKind};
use serde::Deserialize;
use toml::Spanned;

use super::{ClassData, check_key};
use crate::{ContentError, Source, line_at};

/// A request for a class's starting kit, before placement or character creation.
#[derive(Debug, Clone)]
pub struct StarterAddition {
    /// Class that will receive this item.
    pub class: ClassKey,
    /// Definition in the selected generation's catalog.
    pub item: ItemKey,
    /// Fixed character slot, or automatic backpack placement when absent.
    pub slot: Option<u8>,
    /// Independent copies to place. A fixed slot accepts one copy.
    pub count: NonZeroU8,
    /// Upgrade level of each copy.
    pub level: u8,
    /// Explicit initial durability, or the calculated maximum when absent.
    pub durability: Option<u8>,
    /// Item options and their grades.
    pub options: BTreeMap<OptionKind, u8>,
    /// Source path for diagnostics, never opened by the kit builder.
    pub file: PathBuf,
    /// One-based line in the source.
    pub line: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StarterRecord {
    slot: Option<u8>,
    count: Option<u8>,
    item: String,
    #[serde(default)]
    level: u8,
    durability: Option<u8>,
    #[serde(default)]
    options: BTreeMap<String, u8>,
}

pub(super) type StarterRecords = Vec<Spanned<StarterRecord>>;

pub(super) fn from_records(
    source: &Source,
    class: &ClassKey,
    records: &[Spanned<StarterRecord>],
) -> Result<Vec<StarterAddition>, ContentError> {
    records
        .iter()
        .map(|entry| {
            let record = entry.get_ref();
            let count = NonZeroU8::new(record.count.unwrap_or(1))
                .ok_or_else(|| source.wrong(entry, "starter count cannot be zero"))?;
            let options = record
                .options
                .iter()
                .map(|(key, &rank)| {
                    let kind = OptionKind::from_key(key)
                        .ok_or_else(|| source.wrong(entry, format!("unknown item option {key:?}")))?;
                    Ok((kind, rank))
                })
                .collect::<Result<_, ContentError>>()?;
            Ok(StarterAddition {
                class: class.clone(),
                item: ItemKey(record.item.clone()),
                slot: record.slot,
                count,
                level: record.level,
                durability: record.durability,
                options,
                file: source.path.clone(),
                line: line_at(source.text.as_bytes(), entry.span().start),
            })
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StarterGrant {
    #[serde(default)]
    enabled: bool,
    classes: Option<Spanned<Vec<Spanned<String>>>>,
    items: StarterRecords,
}

impl StarterGrant {
    pub(crate) fn apply(&self, source: &Source, classes: &mut [ClassData]) -> Result<(), ContentError> {
        let selected = self.selected_classes(source, classes)?;
        if !self.enabled {
            return Ok(());
        }
        for class in classes {
            if self.classes.is_none() || selected.contains(class.key.0.as_str()) {
                class
                    .starter_grants
                    .extend(from_records(source, &class.key, &self.items)?);
            }
        }
        Ok(())
    }

    fn selected_classes(&self, source: &Source, classes: &[ClassData]) -> Result<BTreeSet<&str>, ContentError> {
        let mut selected = BTreeSet::new();
        let Some(keys) = &self.classes else { return Ok(selected) };
        if keys.get_ref().is_empty() {
            return Err(source.wrong(keys, "omit classes to grant items to every class"));
        }
        for name in keys.get_ref() {
            let key = check_key(source, name, &mut selected)?;
            if !classes.iter().any(|class| class.key == key) {
                return Err(source.wrong(name, format!("unknown class {:?}", key.0)));
            }
        }
        Ok(selected)
    }
}
