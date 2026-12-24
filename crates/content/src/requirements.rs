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

/// Like [`resolve`], where the name of an evolution asks for the promoted class.
pub(crate) fn resolve_names(
    source: &Source,
    classes: &[ClassData],
    names: &[Spanned<String>],
) -> Result<Vec<ClassRequirement>, ContentError> {
    let mut seen = BTreeSet::new();
    names
        .iter()
        .map(|name| {
            let wanted = name.get_ref().as_str();
            let requirement =
                named(classes, wanted).ok_or_else(|| source.wrong(name, format!("unknown class {wanted:?}")))?;
            if !seen.insert(requirement.key.0.clone()) {
                return Err(source.wrong(name, format!("duplicate class {wanted:?}")));
            }
            Ok(requirement)
        })
        .collect()
}

fn named(classes: &[ClassData], wanted: &str) -> Option<ClassRequirement> {
    classes.iter().find_map(|class| {
        let promoted = class.evolution.as_deref() == Some(wanted);
        (promoted || class.key.0 == wanted).then(|| ClassRequirement {
            key: class.key.clone(),
            promoted,
        })
    })
}
