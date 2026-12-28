//! Decal libraries in the text form (`.d`).

use std::collections::BTreeMap;

use ecad_model::Point;
use ecad_model::geometry::{HAlign, VAlign};

use super::ascii::{Columns, Lines, Style, Unit};
use super::ascii::{count, font, integer, number, words};
use super::ascii::{is_pad, library_stack, pieces, terminals};
use super::model::{Decal, Label, Layout, Text};

/// The first word of a library of decals.
const HEADER: &str = "*PADS-LIBRARY-PCB-DECALS";

/// Whether the bytes start like a library of decals.
pub(super) fn is_library(bytes: &[u8]) -> bool {
    crate::text::start(bytes).starts_with(HEADER.as_bytes())
}

/// Reads the decals of a library.
pub(super) fn read(bytes: &[u8]) -> Layout {
    let mut notes = crate::notes::Notes::default();
    let text = crate::pads::codepage::text(bytes, "pads.pcb.code-page", &mut notes);
    let all: Vec<&str> = text.lines().collect();
    let (head, rest) = all.split_first().unwrap_or((&"", &[]));
    let version = head.trim().trim_matches('*');
    let version = version.strip_prefix(HEADER.trim_matches('*'));
    let mut lines = Lines::new(rest);
    let mut decals = BTreeMap::new();
    while let Some(line) = lines.take() {
        if line.starts_with("*END*") {
            break;
        }
        if let Some((name, decal)) = decal(&words(line), &mut lines) {
            decals.insert(name, decal);
        }
    }
    Layout {
        version: version
            .unwrap_or_default()
            .trim_start_matches(['-', 'V'])
            .split('-')
            .next()
            .unwrap_or_default()
            .to_owned(),
        program: "PADS Layout".to_owned(),
        copper: 2,
        decals,
        notes,
        ..Layout::default()
    }
}

/// `name unit x y attributes labels pieces texts terminals stacks layers`.
fn decal(head: &[&str], lines: &mut Lines<'_>) -> Option<(String, Decal)> {
    let name = (*head.first()?).to_owned();
    let unit = match *head.get(1)? {
        "I" => Unit::MIL,
        "M" => Unit::MM,
        _ => return None,
    };
    let total = |at: usize| count(head.get(at));
    // When the decal was changed is not in the model.
    let _ = lines.take_if(|l| l.starts_with("TIMESTAMP"));
    let mut decal = Decal::default();
    for _ in 0..total(4) {
        let Some(line) = lines.take_if(|l| l.trim_start().starts_with('"')) else {
            break;
        };
        let (key, value) = line.trim().trim_start_matches('"').split_once('"')?;
        let value = value.trim().to_owned();
        decal.attributes.insert(key.to_owned(), value);
    }
    for _ in 0..total(5) {
        let Some(label) = label(lines, unit) else {
            break;
        };
        decal.labels.push(label);
    }
    let style = Style {
        columns: Columns::LevelStyle,
        fonts: false,
    };
    decal.pieces = pieces(lines, total(6), unit, Point::ZERO, style);
    for _ in 0..total(7) {
        let Some(text) = text(lines, unit) else { break };
        decal.texts.push(text);
    }
    terminals(lines, &mut decal, unit);
    while let Some(line) = lines.take_if(is_pad) {
        let pad = words(line);
        let stack = library_stack(lines, &pad, unit);
        decal.stacks.insert(count(pad.get(1)), stack);
    }
    Some((name, decal))
}

/// `x y rotation mirror height width layer just flags "font"`, then the name of the attribute.
fn label(lines: &mut Lines<'_>, unit: Unit) -> Option<Label> {
    let line = lines.take_if(is_row)?;
    let row = words(line);
    let flags = integer(row.get(8)).unwrap_or(0);
    let mut text = placed(&row, unit, [3, 4, 5, 6])?;
    justify(&mut text, integer(row.get(7)).unwrap_or(0));
    text.font = font(quoted(line));
    text.content = lines.content().unwrap_or_default().trim().to_owned();
    Some(Label {
        text,
        value: flags & 0x20 != 0,
        name: flags & 0xC0 != 0,
        upright: flags & 0x18 != 0,
    })
}

/// `x y rotation layer height width mirror just number field "font"`, then the text.
fn text(lines: &mut Lines<'_>, unit: Unit) -> Option<Text> {
    let line = lines.take_if(is_row)?;
    let row = words(line);
    let mut text = placed(&row, unit, [6, 4, 5, 3])?;
    justify(&mut text, integer(row.get(7)).unwrap_or(0));
    text.font = font(quoted(line));
    text.content = lines.content().unwrap_or_default().trim().to_owned();
    Some(text)
}

fn is_row(line: &str) -> bool {
    let row = words(line);
    (0..7).all(|i| number(row.get(i)).is_some())
}

/// The part of a line in quotation marks.
fn quoted(line: &str) -> &str {
    line.split('"').nth(1).unwrap_or_default()
}

/// A text without its content. The numbers of the mirror, the height, the pen and the layer are at `at`.
fn placed(row: &[&str], unit: Unit, at: [usize; 4]) -> Option<Text> {
    let [mirror, height, pen, layer] = at;
    Some(Text {
        at: unit.point(row)?,
        rotation: number(row.get(2)).unwrap_or(0.0),
        level: integer(row.get(layer)).unwrap_or(0),
        height: unit.read(row.get(height)).max(0),
        pen: unit.read(row.get(pen)).max(0),
        mirrored: integer(row.get(mirror)) == Some(1),
        ..Text::default()
    })
}

/// The justification as a number: the low four bits across, the next four bits up.
fn justify(text: &mut Text, just: i32) {
    text.h_align = match just & 15 {
        1 => HAlign::Center,
        2 => HAlign::Right,
        _ => HAlign::Left,
    };
    text.v_align = match (just >> 4) & 15 {
        1 => VAlign::Middle,
        2 => VAlign::Top,
        _ => VAlign::Bottom,
    };
}
