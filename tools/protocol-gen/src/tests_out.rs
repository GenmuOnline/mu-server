//! The tests written from the examples: each one reads and writes its bytes.

use std::fmt::Write as _;

use toml::{Table, Value};

use crate::check::Loaded;
use crate::encode::bytes_of_example;
use crate::model::{Direction, Field, FieldKind, Message};
use crate::names::{camel, singular, snake};
use crate::rust::HEADER_LINE;

pub fn module(module: &str, profile_type: &str, messages: &[Loaded]) -> String {
    let mut names: Vec<String> = Vec::new();
    for loaded in messages.iter().filter(|loaded| !loaded.message.example.is_empty()) {
        names.push(loaded.message.message.clone());
        if let Some(list) = loaded.message.list() {
            names.push(entry_name(&loaded.message.message, list));
        }
    }
    let has_client_examples = messages
        .iter()
        .any(|loaded| loaded.message.direction == Direction::ClientToServer && !loaded.message.example.is_empty());
    let dispatcher_uses_encoding = messages
        .iter()
        .any(|loaded| loaded.message.direction == Direction::ClientToServer && loaded.message.uses_client_encoding());
    if has_client_examples {
        names.push("ClientMessage".to_owned());
        names.push("read".to_owned());
    }
    names.sort();
    let mut out = format!("{HEADER_LINE}\n\nuse bytes::BytesMut;\nuse protocol::Packet;\n");
    if has_client_examples && dispatcher_uses_encoding
        || messages
            .iter()
            .any(|loaded| !loaded.message.example.is_empty() && loaded.message.uses_client_encoding())
    {
        out.push_str("use protocol::TextEncoding;\n");
    }
    if messages.iter().any(|loaded| loaded.message.uses(FieldKind::WorldCode)) {
        out.push_str("use protocol::WorldCode;\n");
    }
    if messages.iter().any(|loaded| loaded.message.uses(FieldKind::Secret)) {
        out.push_str("use protocol::profiles::Secret;\n");
    }
    let _ = writeln!(
        out,
        "use protocol::profiles::{module}::{profile_type}::{{{}}};\n",
        names.join(", ")
    );
    out.push_str("fn packet_of(bytes: &[u8]) -> Option<Packet> {\n    protocol::split(&mut BytesMut::from(bytes), 0x2000).ok().flatten()\n}\n\n");
    for loaded in messages {
        out.push_str(&message_tests(&loaded.message, dispatcher_uses_encoding));
    }
    out
}

fn entry_name(message: &str, list: &Field) -> String {
    let name = list.name.as_deref().unwrap_or_default();
    format!("{message}{}", camel(singular(name).unwrap_or(name)))
}

fn message_tests(message: &Message, dispatcher_uses_encoding: bool) -> String {
    let mut out = String::new();
    for (index, example) in message.example.iter().enumerate() {
        let (Ok(bytes), Ok(value)) = (
            bytes_of_example(message, &example.bytes),
            expression(message, &example.value),
        ) else {
            continue;
        };
        out.push_str(&examples_of(
            message,
            index + 1,
            &bytes,
            &value,
            dispatcher_uses_encoding,
        ));
    }
    out
}

fn examples_of(message: &Message, number: usize, bytes: &[u8], value: &str, dispatcher_uses_encoding: bool) -> String {
    let name = message.message.as_str();
    let test = format!("{}_example_{number}", snake(name));
    let literal = format!(
        "[{}]",
        bytes
            .iter()
            .map(|byte| format!("{byte:#04x}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let encoding = if message.uses_client_encoding() {
        "TextEncoding::Ascii"
    } else {
        ""
    };
    let read_arg = ascii_read_argument(message.uses_client_encoding());
    let dispatch_arg = ascii_read_argument(dispatcher_uses_encoding);
    let read = if message.manual {
        format!("Ok({value})")
    } else {
        format!("Ok(Some({value}))")
    };
    let mut out = format!(
        "#[test]\nfn {test}_reads_as_its_value() {{\n    let packet = packet_of(&{literal}).unwrap();\n    assert_eq!({name}::read(&packet{read_arg}), {read});\n}}\n\n"
    );
    if !message.manual {
        let _ = write!(
            out,
            "#[test]\nfn {test}_writes_as_its_bytes() {{\n    let value = {value};\n    assert_eq!(value.write({encoding}).unwrap().as_bytes(), {literal});\n}}\n\n"
        );
    }
    if message.direction == Direction::ClientToServer {
        let _ = write!(
            out,
            "#[test]\nfn {test}_is_found_by_its_code() {{\n    let packet = packet_of(&{literal}).unwrap();\n    assert_eq!(read(&packet{dispatch_arg}), Ok(Some(ClientMessage::{name}({value}))));\n}}\n\n"
        );
    }
    out
}

fn ascii_read_argument(needed: bool) -> &'static str {
    if needed { ", TextEncoding::Ascii" } else { "" }
}

/// The Rust expression of an example's value; a field the value does not carry is left out.
pub fn expression(message: &Message, value: &Table) -> Result<String, String> {
    if message.manual {
        return free_expression(&message.message, value);
    }
    let fields: Vec<&Field> = message
        .field
        .iter()
        .filter(|field| !matches!(field.kind, FieldKind::Hole | FieldKind::Const) && !message.is_count_of_a_list(field))
        .collect();
    build(&message.message, message, &fields, value)
}

/// A message written by hand has the fields its struct says, so the example names them.
fn free_expression(name: &str, value: &Table) -> Result<String, String> {
    let mut parts = Vec::new();
    for (field, given) in value {
        let literal = free_value(given);
        if !literal.is_ascii() {
            return Err(format!("the example for `{field}` must use ASCII"));
        }
        parts.push(format!("{field}: {literal}"));
    }
    Ok(format!("{name} {{ {} }}", parts.join(", ")))
}

fn free_value(value: &Value) -> String {
    match value {
        Value::Array(items) => format!("vec![{}]", items.iter().map(free_value).collect::<Vec<_>>().join(", ")),
        other => other.to_string(),
    }
}

fn build(name: &str, message: &Message, fields: &[&Field], value: &Table) -> Result<String, String> {
    if fields.is_empty() {
        return Ok(name.to_owned());
    }
    let mut parts = Vec::new();
    for field in fields {
        let label = field.label();
        let given = value.get(&label).ok_or_else(|| format!("the value has no `{label}`"))?;
        parts.push(format!("{label}: {}", field_expression(name, message, field, given)?));
    }
    Ok(format!("{name} {{ {} }}", parts.join(", ")))
}

fn field_expression(owner: &str, message: &Message, field: &Field, given: &Value) -> Result<String, String> {
    match (field.kind, given) {
        (FieldKind::Text, Value::String(text)) => Ok(format!("{text:?}.to_owned()")),
        (FieldKind::List, Value::Array(entries)) => {
            let name = entry_name(owner, field);
            let each: Vec<&Field> = field
                .each
                .iter()
                .filter(|each| !matches!(each.kind, FieldKind::Hole | FieldKind::Const))
                .collect();
            let mut built = Vec::new();
            for entry in entries {
                let Value::Table(table) = entry else {
                    return Err(format!("an entry of `{}` is not a table", field.label()));
                };
                built.push(build(&name, message, &each, table)?);
            }
            Ok(format!("vec![{}]", built.join(", ")))
        }
        (
            FieldKind::U8 | FieldKind::U16Le | FieldKind::U16Be | FieldKind::U32Le | FieldKind::NibbleHigh,
            Value::Integer(number),
        ) => Ok(number.to_string()),
        (FieldKind::Secret, Value::String(text)) => Ok(format!("Secret::new({text:?})")),
        (FieldKind::Bytes, Value::Array(items)) => {
            let numbers: Vec<String> = items.iter().map(Value::to_string).collect();
            Ok(format!("vec![{}]", numbers.join(", ")))
        }
        (FieldKind::WorldCode, Value::Integer(number)) => Ok(format!("WorldCode::new({number})")),
        _ => Err(format!("`{}` has a value of the wrong kind", field.label())),
    }
}
