//! Rules a message must keep before anything is written from it.

use crate::error::Problem;
use crate::model::{Field, FieldKind, Message};

pub struct Loaded {
    pub file: String,
    pub message: Message,
}

pub fn check_message(file: &str, message: &Message) -> Result<(), Problem> {
    let fail = |text: String| Problem::new(file, text);
    check_names(message).map_err(fail)?;
    check_fields(message, message.first_free()).map_err(fail)?;
    check_end(message).map_err(fail)?;
    check_list(message).map_err(fail)
}

fn check_names(message: &Message) -> Result<(), String> {
    if !is_camel_case(&message.message) {
        return Err(format!("`{}` is not a CamelCase message name", message.message));
    }
    check_unique_names(&message.field)?;
    for list in message.field.iter().filter(|field| field.kind == FieldKind::List) {
        check_unique_names(&list.each)?;
    }
    Ok(())
}

fn check_unique_names(fields: &[Field]) -> Result<(), String> {
    let mut seen: Vec<&str> = Vec::new();
    for field in fields {
        check_name_of(field)?;
        if let Some(name) = field.name.as_deref() {
            if seen.contains(&name) {
                return Err(format!("two fields are named `{name}`"));
            }
            seen.push(name);
        }
    }
    Ok(())
}

fn check_name_of(field: &Field) -> Result<(), String> {
    let needs_name = !matches!(field.kind, FieldKind::Hole | FieldKind::Const);
    match field.name.as_deref() {
        Some(name) if !needs_name => Err(format!(
            "a {} at {} has no name, and it has `{name}`",
            field.kind.name(),
            field.at
        )),
        Some("client_encoding") => Err("`client_encoding` is reserved for the generated encoding parameter".to_owned()),
        Some(name) if !is_snake_case(name) => Err(format!("`{name}` is not a snake_case field name")),
        None if needs_name => Err(format!("the {} at {} has no name", field.kind.name(), field.at)),
        _ => Ok(()),
    }
}

fn is_camel_case(text: &str) -> bool {
    text.starts_with(|first: char| first.is_ascii_uppercase()) && text.chars().all(|c| c.is_ascii_alphanumeric())
}

fn is_snake_case(text: &str) -> bool {
    text.starts_with(|first: char| first.is_ascii_lowercase())
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Fields that are not the list: each must have what its type needs and none may touch another.
fn check_fields(message: &Message, first_free: usize) -> Result<(), String> {
    let mut taken: Vec<(usize, usize, String)> = Vec::new();
    for field in &message.field {
        check_shape(field)?;
        if field.at < first_free {
            return Err(format!(
                "{} at {} is inside the header, the code or the subcode",
                field.label(),
                field.at
            ));
        }
        let end = field.at + field.size().unwrap_or(1);
        if let Some((_, _, other)) = taken.iter().find(|(start, stop, _)| field.at < *stop && *start < end) {
            return Err(format!("fields `{other}` and `{}` overlap", field.label()));
        }
        taken.push((field.at, end, field.label()));
    }
    Ok(())
}

fn check_shape(field: &Field) -> Result<(), String> {
    if field.charset.is_some() && !matches!(field.kind, FieldKind::Text | FieldKind::Secret) {
        return Err(format!(
            "only text and secret fields can declare `charset`, found `{}`",
            field.label()
        ));
    }
    if field.plain && field.kind != FieldKind::Secret {
        return Err(format!(
            "only secret fields can declare `plain`, found `{}`",
            field.label()
        ));
    }
    let missing = |what: &str| Err(format!("{} at {} needs `{what}`", field.kind.name(), field.at));
    match field.kind {
        FieldKind::Text | FieldKind::Bytes | FieldKind::Secret if field.length.is_none_or(|length| length == 0) => {
            missing("length")
        }
        FieldKind::Const if field.value.is_none() => missing("value"),
        FieldKind::List if field.count.is_none() || field.stride.is_none() || field.each.is_empty() => {
            missing("count, stride and at least one `each` field")
        }
        _ => Ok(()),
    }
}

fn check_end(message: &Message) -> Result<(), String> {
    let end = message
        .field
        .iter()
        .filter_map(|field| field.size().map(|size| field.at + size))
        .max()
        .unwrap_or_else(|| message.first_free());
    match (message.length, message.list()) {
        (Some(_), Some(list)) => Err(format!(
            "`{}` is a list, so the message has no fixed length",
            list.label()
        )),
        (Some(length), None) if end > length => {
            Err(format!("a field ends at {end}, past the declared length {length}"))
        }
        _ => Ok(()),
    }
}

fn check_list(message: &Message) -> Result<(), String> {
    let lists = message
        .field
        .iter()
        .filter(|field| field.kind == FieldKind::List)
        .count();
    if lists > 1 {
        return Err("a message holds at most one list".to_owned());
    }
    let Some(list) = message.list() else {
        return Ok(());
    };
    let start = list.at;
    if message
        .field
        .iter()
        .any(|field| field.kind != FieldKind::List && field.at >= start)
    {
        return Err(format!("`{}` must be the last field", list.label()));
    }
    check_count(message, list)?;
    check_entries(list)
}

fn check_count(message: &Message, list: &Field) -> Result<(), String> {
    let count = list.count.as_deref().unwrap_or_default();
    let counted = message.field.iter().find(|field| {
        field.name.as_deref() == Some(count)
            && matches!(field.kind, FieldKind::U8 | FieldKind::U16Le | FieldKind::U16Be)
    });
    match counted {
        Some(field) if field.at + field.size().unwrap_or(1) <= list.at => Ok(()),
        Some(_) => Err(format!("the count `{count}` of `{}` comes after it", list.label())),
        None => Err(format!(
            "list `{}` counts with `{count}`, which is not a number field of the message",
            list.label()
        )),
    }
}

fn check_entries(list: &Field) -> Result<(), String> {
    let stride = list.stride.unwrap_or(0);
    let mut taken: Vec<(usize, usize, String)> = Vec::new();
    for field in &list.each {
        check_shape(field)?;
        let end = field.at + field.size().unwrap_or(1);
        if field.kind == FieldKind::List || end > stride {
            return Err(format!(
                "{} in `{}` does not fit in its stride of {stride}",
                field.label(),
                list.label()
            ));
        }
        if let Some((_, _, other)) = taken.iter().find(|(start, stop, _)| field.at < *stop && *start < end) {
            return Err(format!(
                "fields `{other}` and `{}` of `{}` overlap",
                field.label(),
                list.label()
            ));
        }
        taken.push((field.at, end, field.label()));
    }
    Ok(())
}

/// No two messages of one direction answer to the same code.
pub fn check_unique(loaded: &[Loaded]) -> Result<(), Problem> {
    for (index, one) in loaded.iter().enumerate() {
        for other in &loaded[..index] {
            if clash(&one.message, &other.message) {
                return Err(Problem::new(
                    &one.file,
                    format!(
                        "`{}` and `{}` share a code and a direction ({})",
                        one.message.message, other.message.message, other.file
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn clash(one: &Message, other: &Message) -> bool {
    let separate_manual_lengths = one.direction == crate::model::Direction::ServerToClient
        && one.manual
        && other.manual
        && one.exact_length
        && other.exact_length
        && one.length.is_some()
        && other.length.is_some()
        && one.length != other.length;
    let same_subcode = match (one.subcode, other.subcode) {
        (Some(left), Some(right)) => left == right,
        _ => true,
    };
    one.direction == other.direction && one.code == other.code && same_subcode && !separate_manual_lengths
}
