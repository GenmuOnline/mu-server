use std::collections::BTreeSet;
use std::sync::Arc;

use serde::Deserialize;
use toml::Spanned;

use super::items::{StarterKit, StarterRecords};
use super::{ClassData, check_key};
use crate::{ContentError, Source};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StarterGrant {
    #[serde(default)]
    enabled: bool,
    classes: Option<Spanned<Vec<Spanned<String>>>>,
    items: StarterRecords,
}

impl StarterGrant {
    pub(crate) fn apply(&self, source: &Arc<Source>, classes: &mut [ClassData]) -> Result<(), ContentError> {
        let selected = self.selected_classes(source, classes)?;
        if !self.enabled {
            return Ok(());
        }
        for class in classes {
            if self.classes.is_none() || selected.contains(class.key.0.as_str()) {
                class.starter_grants.push(StarterKit::new(source, &self.items));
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
