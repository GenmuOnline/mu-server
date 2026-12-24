//! Editor declarations for the names one generation lends to its modules.

use content::Generation;

pub(crate) fn declarations(generation: &Generation) -> String {
    let classes: Vec<_> = generation.classes.iter().map(|class| class.key.0.as_str()).collect();
    let items: Vec<_> = generation
        .items()
        .definitions()
        .map(|item| item.key.0.as_str())
        .collect();
    ::muna::declarations(&classes, &items)
}
