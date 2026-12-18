use crate::terminal::{COLUMNS, ROWS};

const ALTERNATE_SCREEN: &str = "\x1b[?1049h";

pub(super) fn panel_text(output: &str) -> Option<String> {
    let (_, changes) = output.rsplit_once(ALTERNATE_SCREEN)?;
    let mut screen = vec![vec![' '; usize::from(COLUMNS)]; usize::from(ROWS)];
    let (mut row, mut column) = (0, 0);
    for change in changes.split('\x1b').filter_map(paint_command) {
        if let Some(position) = change.position {
            (row, column) = position;
        }
        let Some(line) = screen.get_mut(row) else { continue };
        for (cell, character) in line.iter_mut().skip(column).zip(change.text.chars()) {
            *cell = character;
            column += 1;
        }
    }
    Some(
        screen
            .iter()
            .map(|line| line.iter().collect::<String>())
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

struct PaintCommand<'a> {
    position: Option<(usize, usize)>,
    text: &'a str,
}

fn paint_command(escape: &str) -> Option<PaintCommand<'_>> {
    let csi = escape.strip_prefix('[')?;
    let end = csi.find(|character| ('@'..='~').contains(&character))?;
    let (parameters, command) = csi.split_at(end);
    let position = command.starts_with('H').then(|| cursor_position(parameters)).flatten();
    Some(PaintCommand {
        position,
        text: command.get(1..)?,
    })
}

fn cursor_position(parameters: &str) -> Option<(usize, usize)> {
    let (row, column) = parameters.split_once(';')?;
    Some((
        row.parse::<usize>().ok()?.checked_sub(1)?,
        column.parse::<usize>().ok()?.checked_sub(1)?,
    ))
}
