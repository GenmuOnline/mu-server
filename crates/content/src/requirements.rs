use std::collections::BTreeSet;

use game::items::ClassRequirement;
use serde::Deserialize;
use toml::Spanned;

use crate::{ClassData, ContentError, Source};

/// One class that may use an item or a skill.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ClassRecord {
    key: String,
    #[serde(default)]
    promoted: bool,
}

/// Rejects a repeated class or one the generation does not declare.
pub(crate) fn resolve(
    source: &Source,
    classes: &[ClassData],
    entries: &[Spanned<ClassRecord>],
) -> Result<Vec<ClassRequirement>, ContentError> {
    let mut seen = BTreeSet::new();
    entries
        .iter()
        .map(|entry| {
            let ClassRecord { key, promoted } = entry.get_ref();
            if !seen.insert(key) {
                return Err(source.wrong(entry, format!("duplicate class {key:?}")));
            }
            let class = classes
                .iter()
                .find(|class| class.key.0 == *key)
                .ok_or_else(|| source.wrong(entry, format!("unknown class {key:?}")))?;
            Ok(ClassRequirement {
                key: class.key.clone(),
                promoted: *promoted,
            })
        })
        .collect()
}
