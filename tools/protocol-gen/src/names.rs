//! Names derived from the names in the files.

pub fn snake(camel: &str) -> String {
    let mut out = String::new();
    for (index, letter) in camel.chars().enumerate() {
        if letter.is_ascii_uppercase() && index > 0 {
            out.push('_');
        }
        out.push(letter.to_ascii_lowercase());
    }
    out
}

pub fn kebab(camel: &str) -> String {
    snake(camel).replace('_', "-")
}

pub fn camel(snake: &str) -> String {
    snake
        .split('_')
        .map(|word| {
            let mut letters = word.chars();
            letters
                .next()
                .map(|first| first.to_ascii_uppercase().to_string() + letters.as_str())
                .unwrap_or_default()
        })
        .collect()
}

/// `worlds` holds `world`s: a list is named in the plural.
pub fn singular(plural: &str) -> Option<&str> {
    plural.strip_suffix('s').filter(|rest| !rest.is_empty())
}
