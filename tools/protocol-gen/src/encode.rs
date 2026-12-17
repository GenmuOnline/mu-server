//! Writes an example's value into bytes, field by field, to compare with the bytes the file claims.

use std::ops::Range;

use toml::{Table, Value};

use crate::model::{Field, FieldKind, Header, Message};

pub struct Encoded {
    pub bytes: Vec<u8>,
    pub spans: Vec<(String, Range<usize>)>,
}

pub fn encode(message: &Message, value: &Table) -> Result<Encoded, String> {
    let total = total_length(message, value)?;
    let mut bytes = vec![0u8; total];
    let mut spans = Vec::new();
    write_header(message, &mut bytes, total)?;
    for field in &message.field {
        encode_field(
            message,
            field,
            value,
            &mut Writing {
                bytes: &mut bytes,
                spans: &mut spans,
                base: 0,
            },
        )?;
    }
    Ok(Encoded { bytes, spans })
}

struct Writing<'a> {
    bytes: &'a mut [u8],
    spans: &'a mut Vec<(String, Range<usize>)>,
    base: usize,
}

fn total_length(message: &Message, value: &Table) -> Result<usize, String> {
    if let Some(list) = message.list() {
        let entries = entries_of(list, value)?.len();
        return Ok(list.at + entries * list.stride.unwrap_or(0));
    }
    let end = message
        .field
        .iter()
        .filter_map(|field| field.size().map(|size| field.at + size))
        .max();
    Ok(message
        .length
        .unwrap_or(0)
        .max(end.unwrap_or(0))
        .max(message.first_free()))
}

fn entries_of<'a>(list: &Field, value: &'a Table) -> Result<&'a [Value], String> {
    let name = list.name.as_deref().unwrap_or_default();
    match value.get(name) {
        Some(Value::Array(entries)) => Ok(entries),
        Some(_) => Err(format!("`{name}` is not an array")),
        None => Err(format!("the value has no `{name}`")),
    }
}

fn write_header(message: &Message, bytes: &mut [u8], total: usize) -> Result<(), String> {
    let header = message.header;
    put(bytes, 0, &[message.header_byte()])?;
    match header {
        Header::C1 => put(
            bytes,
            1,
            &[u8::try_from(total).map_err(|_| format!("{total} bytes do not fit a C1 packet"))?],
        )?,
        Header::C2 => put(
            bytes,
            1,
            &u16::try_from(total)
                .map_err(|_| format!("{total} bytes do not fit a C2 packet"))?
                .to_be_bytes(),
        )?,
    }
    put(bytes, header.code_at(), &[message.code])?;
    match message.subcode {
        Some(subcode) => put(bytes, header.code_at() + 1, &[subcode]),
        None => Ok(()),
    }
}

fn put(bytes: &mut [u8], at: usize, data: &[u8]) -> Result<(), String> {
    let slot = bytes
        .get_mut(at..at + data.len())
        .ok_or_else(|| format!("a field at {at} does not fit in {} bytes", at + data.len()))?;
    slot.copy_from_slice(data);
    Ok(())
}

fn encode_field(message: &Message, field: &Field, value: &Table, writing: &mut Writing<'_>) -> Result<(), String> {
    let at = writing.base + field.at;
    let label = field.label();
    match field.kind {
        FieldKind::Hole => {}
        FieldKind::Const => put(writing.bytes, at, &[field.value.unwrap_or(0)])?,
        FieldKind::List => return encode_list(message, field, value, writing),
        _ if message.is_count_of_a_list(field) => {
            let list = message.list().ok_or("a count without its list")?;
            let count = entries_of(list, value)?.len();
            put(
                writing.bytes,
                at,
                &number_bytes(
                    field.kind,
                    i64::try_from(count).map_err(|_| "too many entries".to_owned())?,
                    &label,
                )?,
            )?;
        }
        _ => put(writing.bytes, at, &data_of(field, value, &label)?)?,
    }
    let size = field.size().unwrap_or(1);
    writing.spans.push((label, at..at + size));
    Ok(())
}

fn data_of(field: &Field, value: &Table, label: &str) -> Result<Vec<u8>, String> {
    let given = value.get(label).ok_or_else(|| format!("the value has no `{label}`"))?;
    match (field.kind, given) {
        (FieldKind::Text, Value::String(text)) => {
            let room = field.length.unwrap_or(0) - usize::from(field.terminated.unwrap_or(true));
            text_bytes(text, field.length.unwrap_or(0), room, label)
        }
        (FieldKind::Secret, Value::String(text)) => {
            let length = field.length.unwrap_or(0);
            let mut data = text_bytes(text, length, length, label)?;
            if field.plain {
                return Ok(data);
            }
            for (byte, key) in data.iter_mut().zip([0xFC_u8, 0xCF, 0xAB].iter().cycle()) {
                *byte ^= key;
            }
            Ok(data)
        }
        (FieldKind::Bytes, Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::Integer(number) => {
                    u8::try_from(*number).map_err(|_| format!("`{label}` holds {number}, not a byte"))
                }
                _ => Err(format!("`{label}` holds something that is not a byte")),
            })
            .collect::<Result<Vec<u8>, String>>()
            .and_then(|data| {
                if data.len() == field.length.unwrap_or(0) {
                    Ok(data)
                } else {
                    Err(format!(
                        "`{label}` has {} bytes and the field {}",
                        data.len(),
                        field.length.unwrap_or(0)
                    ))
                }
            }),
        (FieldKind::Text | FieldKind::Secret, _) => Err(format!("`{label}` is not a string")),
        (FieldKind::Bytes, _) => Err(format!("`{label}` is not an array of bytes")),
        (_, Value::Integer(number)) => number_bytes(field.kind, *number, label),
        _ => Err(format!("`{label}` is not a number")),
    }
}

fn text_bytes(text: &str, length: usize, room: usize, label: &str) -> Result<Vec<u8>, String> {
    if !text.is_ascii() {
        return Err(format!("the example for `{label}` must use ASCII"));
    }
    if text.len() > room {
        return Err(format!(
            "`{label}` is {} bytes and the field leaves room for {room}",
            text.len()
        ));
    }
    let mut data = text.as_bytes().to_vec();
    data.resize(length, 0);
    Ok(data)
}

fn number_bytes(kind: FieldKind, number: i64, label: &str) -> Result<Vec<u8>, String> {
    let out_of_range = || format!("`{label}` is {number}, which a {} cannot hold", kind.name());
    match kind {
        FieldKind::U8 => Ok(vec![u8::try_from(number).map_err(|_| out_of_range())?]),
        FieldKind::NibbleHigh => match u8::try_from(number) {
            Ok(half) if half <= 0x0F => Ok(vec![half << 4]),
            _ => Err(out_of_range()),
        },
        FieldKind::U32Le => Ok(u32::try_from(number)
            .map_err(|_| out_of_range())?
            .to_le_bytes()
            .to_vec()),
        FieldKind::U16Le | FieldKind::WorldCode => Ok(u16::try_from(number)
            .map_err(|_| out_of_range())?
            .to_le_bytes()
            .to_vec()),
        FieldKind::U16Be => Ok(u16::try_from(number)
            .map_err(|_| out_of_range())?
            .to_be_bytes()
            .to_vec()),
        _ => Err(format!("`{label}` is not a number field")),
    }
}

fn encode_list(message: &Message, list: &Field, value: &Table, writing: &mut Writing<'_>) -> Result<(), String> {
    let stride = list.stride.unwrap_or(0);
    for (index, entry) in entries_of(list, value)?.iter().enumerate() {
        let Value::Table(entry) = entry else {
            return Err(format!("entry {index} of `{}` is not a table", list.label()));
        };
        let base = list.at + index * stride;
        for field in &list.each {
            let mut inner = Writing {
                bytes: writing.bytes,
                spans: writing.spans,
                base,
            };
            encode_field(message, field, entry, &mut inner)?;
        }
    }
    Ok(())
}

/// The bytes of an example as the cipher hands them over: an encrypted message arrives as C3 or C4.
pub fn bytes_of_example(message: &Message, text: &str) -> Result<Vec<u8>, String> {
    let mut bytes = parse_hex(text)?;
    if let (true, Some(first)) = (message.encrypted, bytes.first_mut()) {
        *first = match *first {
            0xC1 => 0xC3,
            0xC2 => 0xC4,
            other => other,
        };
    }
    Ok(bytes)
}

/// Reads `C2 00 0B F4` as bytes.
pub fn parse_hex(text: &str) -> Result<Vec<u8>, String> {
    let digits: Vec<u8> = text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .flat_map(str::bytes)
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if !digits.len().is_multiple_of(2) {
        return Err("the hexadecimal text has an odd number of digits".to_owned());
    }
    digits
        .chunks(2)
        .map(|pair| {
            let text = std::str::from_utf8(pair).map_err(|_| "the hexadecimal text is not ASCII".to_owned())?;
            u8::from_str_radix(text, 16).map_err(|_| format!("`{text}` is not a hexadecimal byte"))
        })
        .collect()
}

/// The first field whose bytes differ from the claimed ones, or the length.
pub fn first_difference(encoded: &Encoded, claimed: &[u8]) -> Option<String> {
    if encoded.bytes == claimed {
        return None;
    }
    let differs = |range: &Range<usize>| encoded.bytes.get(range.clone()) != claimed.get(range.clone());
    if let Some((label, _)) = encoded.spans.iter().find(|(_, range)| differs(range)) {
        return Some(format!("field `{label}`"));
    }
    if encoded.bytes.len() != claimed.len() {
        return Some(format!(
            "length: the value writes {} bytes and the example has {}",
            encoded.bytes.len(),
            claimed.len()
        ));
    }
    Some("the header, the code or a byte no field describes".to_owned())
}
