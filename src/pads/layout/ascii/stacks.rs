//! Pad stacks of vias and terminals.

use ecad_model::Coord;

use super::lines::{Lines, Unit, count, integer, number, words};
use crate::pads::layout::model::{Finger, Form, Hole, Land, Stack};

/// Reads the rows of one pad stack: the lands and the hole that one of them may name.
pub(super) fn rows(lines: &mut Lines<'_>, total: usize, unit: Unit, corners: bool) -> Stack {
    let mut stack = Stack::default();
    for _ in 0..total {
        let Some(row) = lines.numbers() else { break };
        let Some(read) = row_of(&row, unit, corners) else {
            continue;
        };
        if let Some(land) = read.land {
            stack.lands.push(land);
        }
        stack.drill = stack.drill.or(read.drill);
    }
    stack
}

/// The section with the vias.
pub(super) fn vias(lines: &mut Lines<'_>, unit: Unit) -> Vec<(String, Stack)> {
    let mut vias = Vec::new();
    while let Some(line) = lines.take() {
        let head = words(line);
        let Some((name, rest)) = head.split_first() else {
            continue;
        };
        let mut stack = rows(lines, count(rest.get(1)), unit, true);
        let diameter = unit.read(rest.first());
        stack.drill = (diameter > 0).then_some(Hole {
            diameter,
            plated: true,
            slot: None,
        });
        stack.span = integer(rest.get(2)).zip(integer(rest.get(3)));
        vias.push(((*name).to_owned(), stack));
    }
    vias
}

struct Row {
    land: Option<Land>,
    drill: Option<Hole>,
}

/// One row: `level size shape`, the numbers of the shape, then on the mounted side the hole.
fn row_of(row: &[&str], unit: Unit, corners: bool) -> Option<Row> {
    let level = integer(row.first())?;
    let size = unit.read(row.get(1)).max(0);
    let word = *row.get(2)?;
    let rest = row.get(3..).unwrap_or_default();
    let (form, used) = match word {
        "R" | "RC" => (Some(Form::Round), 0),
        "S" | "SC" => {
            // The corner came with a later version. Before it, a second number is the hole.
            let corner = if corners { unit.read(rest.first()) } else { 0 };
            (Some(Form::Square(corner)), usize::from(corners))
        }
        "A" => (Some(Form::Annular(unit.read(rest.first()).max(0))), 1),
        "OF" => (Some(Form::Oval(finger(rest, unit))), 3),
        "RF" => {
            let corner = if corners { unit.read(rest.get(3)) } else { 0 };
            let form = Form::Rectangle(finger(rest, unit), corner);
            (Some(form), 3 + usize::from(corners))
        }
        "O" | "OC" => (Some(Form::Odd), 0),
        // Thermal reliefs and clearances of planes are no lands.
        _ => (None, usize::MAX),
    };
    Some(Row {
        land: form.map(|form| Land { level, size, form }),
        drill: rest.get(used..).and_then(|r| hole(r, unit)),
    })
}

fn finger(row: &[&str], unit: Unit) -> Finger {
    Finger {
        rotation: number(row.first()).unwrap_or(0.0),
        length: unit.read(row.get(1)).max(0),
        offset: unit.read(row.get(2)),
    }
}

/// `diameter [P|N [rotation length offset]]`.
fn hole(row: &[&str], unit: Unit) -> Option<Hole> {
    let diameter = unit.read(row.first());
    let slot = row.get(2..).map(|r| finger(r, unit));
    (diameter > 0).then_some(Hole {
        diameter,
        plated: row.get(1).is_none_or(|w| *w != "N"),
        slot: slot.filter(|s| s.length > diameter),
    })
}

/// A pad stack of a library: the hole is in the line before the rows, and a corner is before the turn.
pub(in super::super) fn library_stack(lines: &mut Lines<'_>, head: &[&str], unit: Unit) -> Stack {
    let mut stack = Stack::default();
    for _ in 0..count(head.get(2)) {
        let Some(row) = lines.numbers() else { break };
        let corner = |at: usize| -> Coord { unit.read(row.get(at)) };
        let form = match row.get(2).copied() {
            Some("RF") if row.len() >= 7 => {
                Form::Rectangle(finger(row.get(4..).unwrap_or_default(), unit), corner(3))
            }
            Some("R" | "S" | "A" | "OF" | "RF" | "O") => match row_of(&row, unit, false) {
                Some(Row {
                    land: Some(Land { form, .. }),
                    ..
                }) => match form {
                    Form::Square(_) => Form::Square(corner(3)),
                    Form::Round
                    | Form::Annular(_)
                    | Form::Oval(_)
                    | Form::Rectangle(..)
                    | Form::Odd => form,
                },
                _ => continue,
            },
            _ => continue,
        };
        stack.lands.push(Land {
            level: integer(row.first()).unwrap_or(0),
            size: corner(1).max(0),
            form,
        });
    }
    let slot = head.get(5..).unwrap_or_default();
    let row: Vec<&str> = [4, 3]
        .iter()
        .filter_map(|&i| head.get(i).copied())
        .chain(slot.iter().copied())
        .collect();
    stack.drill = hole(&row, unit);
    stack
}
