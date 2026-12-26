//! The pages: one per message, and an index per profile.

use std::fmt::Write as _;

use crate::check::Loaded;
use crate::model::{Direction, Field, FieldKind, Message, Profile, Status};
use crate::names::kebab;

pub fn file_name(message: &Message) -> String {
    format!("{}.md", kebab(&message.message))
}

fn direction(message: &Message) -> &'static str {
    match message.direction {
        Direction::ClientToServer => "cliente a servidor",
        Direction::ServerToClient => "servidor a cliente",
    }
}

fn status(message: &Message) -> &'static str {
    match message.status {
        Status::Verified => "comprobado",
        Status::Inferred => "deducido",
    }
}

fn code_of(message: &Message) -> String {
    match message.subcode {
        Some(subcode) => format!("{} {:02X} {subcode:02X}", message.header.name(), message.code),
        None => format!("{} {:02X}", message.header.name(), message.code),
    }
}

pub fn message_page(file: &str, message: &Message) -> String {
    let mut out = format!("# {}\n\n", message.message);
    let _ = writeln!(
        out,
        "> Generado por `protocol-gen` desde `{file}`. No se edita a mano: se cambia el archivo y se vuelve a generar.\n"
    );
    out.push_str("| | |\n|---|---|\n");
    let _ = writeln!(out, "| Sentido | {} |", direction(message));
    if message.encrypted {
        out.push_str("| Cifrado | sí: viaja como C3 o C4 |\n");
    }
    if message.manual {
        out.push_str("| Código | escrito a mano; el archivo da la página y los ejemplos |\n");
    }
    let _ = writeln!(out, "| Cabecera y código | `{}` |", code_of(message));
    let _ = writeln!(out, "| Estado | {} |", status(message));
    let _ = writeln!(out, "| Se manda cuando | {} |", message.sent_when);
    let _ = writeln!(out, "| Qué provoca | {} |", message.effect);
    let evidence: Vec<String> = message.evidence.iter().map(|item| format!("`{item}`")).collect();
    let _ = writeln!(out, "| Evidencia | {} |\n", evidence.join(", "));
    out.push_str(&fields_table(message));
    out.push_str(&examples(message));
    out
}

fn fields_table(message: &Message) -> String {
    let mut out = String::from("## Campos\n\nLa posición cuenta desde el primer byte del paquete.\n\n");
    out.push_str("| Posición | Tipo | Nombre | Detalle |\n|---|---|---|---|\n");
    for field in &message.field {
        out.push_str(&field_row(field, ""));
        for entry in &field.each {
            out.push_str(&field_row(entry, "cada entrada, "));
        }
    }
    out
}

fn field_row(field: &Field, prefix: &str) -> String {
    let name = field
        .name
        .as_deref()
        .map_or_else(String::new, |name| format!("`{name}`"));
    let detail = match field.kind {
        FieldKind::Text if field.terminated == Some(false) => {
            format!("{} bytes, con ceros hasta completar", field.length.unwrap_or(1))
        }
        FieldKind::Text => format!("{} bytes, con un cero al final", field.length.unwrap_or(1)),
        FieldKind::Secret if field.plain => format!(
            "{} bytes con ceros hasta completar, sin XOR de campo; el texto nunca se registra",
            field.length.unwrap_or(1)
        ),
        FieldKind::Secret => format!(
            "{} bytes con XOR `FC CF AB` desde el primero; el texto nunca se escribe",
            field.length.unwrap_or(1)
        ),
        FieldKind::Bytes => format!("{} bytes sin interpretar", field.length.unwrap_or(1)),
        FieldKind::NibbleHigh => "el número va en los 4 bits de arriba".to_owned(),
        FieldKind::Hole => format!("{} bytes sin leer, en cero al escribir", field.length.unwrap_or(1)),
        FieldKind::Const => format!("siempre {}", field.value.unwrap_or(0)),
        FieldKind::List => format!(
            "cuenta en `{}`, {} por entrada",
            field.count.as_deref().unwrap_or_default(),
            entry_size(field.stride.unwrap_or(0))
        ),
        _ => String::new(),
    };
    let encoding = if !matches!(field.kind, FieldKind::Text | FieldKind::Secret) {
        ""
    } else if field.charset.is_some() {
        ", codificación del servidor"
    } else {
        ", ASCII"
    };
    format!(
        "| {prefix}{} | {} | {name} | {detail}{encoding} |\n",
        field.at,
        field.kind.name()
    )
}

fn entry_size(stride: usize) -> String {
    match stride {
        1 => "1 byte".to_owned(),
        _ => format!("{stride} bytes"),
    }
}

fn examples(message: &Message) -> String {
    let mut out = String::new();
    for (index, example) in message.example.iter().enumerate() {
        let _ = writeln!(out, "\n## Ejemplo {}\n", index + 1);
        let _ = writeln!(
            out,
            "Bytes sin cifrar, de `{}`:\n\n```text\n{}\n```",
            example.source,
            example.bytes.trim()
        );
    }
    out
}

pub fn index_page(profile: &Profile, types: &[(String, Vec<Loaded>)]) -> String {
    let all: Vec<&Loaded> = types.iter().flat_map(|(_, loaded)| loaded).collect();
    let verified = all
        .iter()
        .filter(|loaded| loaded.message.status == Status::Verified)
        .count();
    let mut out = format!("# Perfil `{}`\n\n{}\n\n", profile.profile, profile.description);
    let _ = writeln!(
        out,
        "> Generado por `protocol-gen` desde `protocols/{}/`. No se edita a mano.\n",
        profile.profile
    );
    let _ = writeln!(
        out,
        "El código de mundo más alto que el cliente sabe mostrar: **{}** ({}).\n",
        profile.highest_world_code,
        match profile.world_code_status {
            Status::Verified => "comprobado",
            Status::Inferred => "deducido, sin medir en el `main.exe`",
        }
    );
    let _ = writeln!(out, "**{} mensajes descritos · {verified} comprobados.**\n", all.len());
    for (name, loaded) in types {
        let _ = writeln!(out, "## {name}\n");
        out.push_str("| Código | Mensaje | Sentido | Estado |\n|---|---|---|---|\n");
        for item in loaded {
            let message = &item.message;
            let _ = writeln!(
                out,
                "| `{}` | [{}]({name}/{}) | {} | {} |",
                code_of(message),
                message.message,
                file_name(message),
                direction(message),
                status(message)
            );
        }
        out.push('\n');
    }
    out
}
