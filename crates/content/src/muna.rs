use std::collections::BTreeMap;
use std::num::{NonZeroU64, NonZeroUsize};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use toml::Spanned;

use crate::{ContentError, Source, line_at};

/// The MUna modules one world selects, with where each choice was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MunaSettings {
    /// Contract version the modules were written for.
    pub api: u8,
    /// Modules in the order they run.
    pub modules: Vec<MunaModule>,
    /// Budgets for preparing them.
    pub limits: MunaLimits,
    /// The settings file that declared the section.
    pub file: PathBuf,
    /// One-based line of the version.
    pub api_line: usize,
}

impl MunaSettings {
    /// Locates the first module beyond the supplied budget, including a running world's budget.
    pub fn check_module_limit(&self, maximum: NonZeroUsize) -> Result<(), ContentError> {
        if let Some(excess) = self.modules.get(maximum.get()) {
            return Err(module_limit_error(&self.file, excess.line, maximum));
        }
        Ok(())
    }
}

/// One selected module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MunaModule {
    /// File name under the generation's `scripts/`, without the extension.
    pub name: String,
    /// One-based line of the declaration.
    pub line: usize,
}

/// Budgets for preparing a world's modules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MunaLimits {
    /// Most modules a world can select.
    pub modules: NonZeroUsize,
    /// Most source bytes across all of them.
    pub source_bytes: NonZeroUsize,
    /// Most memory of each Luau state.
    pub memory_bytes: NonZeroUsize,
    /// Time for the whole preparation.
    pub timeout_ms: NonZeroU64,
    /// Most copies all modules together may add to one class.
    pub additions_per_class: NonZeroUsize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MunaSection {
    api: Spanned<u8>,
    modules: Spanned<Vec<Spanned<String>>>,
    limits: MunaLimits,
}

impl MunaSection {
    pub(crate) fn read(self, source: &Source) -> Result<MunaSettings, ContentError> {
        let line = |offset| line_at(source.text.as_bytes(), offset);
        let maximum = self.limits.modules;
        if let Some(excess) = self.modules.get_ref().get(maximum.get()) {
            return Err(module_limit_error(&source.path, line(excess.span().start), maximum));
        }
        let mut seen = BTreeMap::new();
        let modules = self
            .modules
            .get_ref()
            .iter()
            .map(|name| {
                check_name(source, name, &mut seen)?;
                Ok(MunaModule {
                    name: name.get_ref().clone(),
                    line: line(name.span().start),
                })
            })
            .collect::<Result<_, ContentError>>()?;
        Ok(MunaSettings {
            api: *self.api.get_ref(),
            api_line: line(self.api.span().start),
            modules,
            limits: self.limits,
            file: source.path.clone(),
        })
    }
}

fn module_limit_error(file: &Path, line: usize, maximum: NonZeroUsize) -> ContentError {
    ContentError::new(
        file,
        line,
        format!("muna.modules has more than muna.limits.modules ({maximum})"),
    )
}

// A plain name cannot point anywhere outside the scripts folder.
fn check_name(source: &Source, name: &Spanned<String>, seen: &mut BTreeMap<String, usize>) -> Result<(), ContentError> {
    let text = name.get_ref().as_str();
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-';
    if text.is_empty() || !text.bytes().all(plain) {
        let reason = format!("invalid module name {text:?}: use letters, digits, _ or -, without a path or extension");
        return Err(source.wrong(name, reason));
    }
    // Some filesystems ignore case, so a world must not depend on it.
    let line = line_at(source.text.as_bytes(), name.span().start);
    if let Some(first) = seen.insert(text.to_ascii_lowercase(), line) {
        let file = crate::diagnostic_path(&source.path);
        let reason = format!("duplicate module {text:?} (case is ignored): already declared at {file}:{first}");
        return Err(source.wrong(name, reason));
    }
    Ok(())
}
