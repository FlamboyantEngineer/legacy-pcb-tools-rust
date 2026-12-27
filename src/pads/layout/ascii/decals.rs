//! Decals, which are the footprints, and part types, which name the decals and pins of a part.

use std::collections::BTreeMap;

use super::lines::{Lines, Unit, count, number, words};
use super::shapes::{Style, label, pieces, text};
use super::stacks::rows;
use crate::notes::Notes;
use crate::pads::layout::model::{Decal, PartType, Terminal};
use ecad_model::Point;

/// The first numbers of the versions that write the corner radius of a pad.
const WITH_CORNERS: std::ops::Range<u32> = 9..2000;

/// Whether a version has a column for the corners of a pad.
pub(super) fn has_corners(major: u32) -> bool {
    WITH_CORNERS.contains(&major)
}

/// Reads the section with the decals.
pub(super) fn decals(
    lines: &mut Lines<'_>,
    unit: Unit,
    style: Style,
    corners: bool,
    notes: &mut Notes,
) -> BTreeMap<String, Decal> {
    let mut decals = BTreeMap::new();
    while let Some(line) = lines.take() {
        let head = words(line);
        let (Some(name), Some(letter), true) = (head.first(), head.get(1), head.len() >= 7) else {
            notes.add(super::skipped(), line.trim());
            continue;
        };
        let unit = unit.of_decal(letter);
        let origin = Point::default();
        let mut decal = Decal {
            pieces: pieces(lines, count(head.get(4)), unit, origin, style),
            ..Decal::default()
        };
        for _ in 0..count(head.get(7)) {
            let Some(text) = text(lines, unit, origin, style) else {
                break;
            };
            decal.texts.push(text);
        }
        while let Some(label) = label(lines, unit, style) {
            decal.labels.push(label);
        }
        terminals(lines, &mut decal, unit);
        while let Some(line) = lines.take_if(is_pad) {
            let pad = words(line);
            let stack = rows(lines, count(pad.get(2)), unit, corners);
            decal.stacks.insert(count(pad.get(1)), stack);
        }
        decals.insert((*name).to_owned(), decal);
    }
    decals
}

/// Whether a line starts a pad stack: a decal can also be named `PAD`, but then a unit follows.
pub(in super::super) fn is_pad(line: &str) -> bool {
    let row = words(line);
    row.first() == Some(&"PAD") && number(row.get(1)).is_some() && number(row.get(2)).is_some()
}

/// Reads the terminals: `Tx y`, the place of the number, and since a later version the number itself.
pub(in super::super) fn terminals(lines: &mut Lines<'_>, decal: &mut Decal, unit: Unit) {
    let is_terminal = |line: &str| terminal_words(line).is_some();
    while let Some(line) = lines.take_if(is_terminal) {
        let Some((at, name)) = terminal_words(line).and_then(|w| {
            let name = w.get(4).map(|n| (*n).to_owned());
            Some((unit.point(&w)?, name))
        }) else {
            continue;
        };
        let name = name.unwrap_or_else(|| (decal.terminals.len() + 1).to_string());
        decal.terminals.push(Terminal { at, name });
    }
}

fn terminal_words(line: &str) -> Option<Vec<&str>> {
    let row = words(line.trim_start().strip_prefix('T')?);
    let numbers = (0..4).all(|i| number(row.get(i)).is_some());
    numbers.then_some(row)
}

/// Reads the section with the part types.
pub(super) fn part_types(lines: &mut Lines<'_>, notes: &mut Notes) -> BTreeMap<String, PartType> {
    let mut types = BTreeMap::new();
    while let Some(line) = lines.take() {
        let head = words(line);
        let (Some(name), Some(decals)) = (head.first(), head.get(1)) else {
            notes.add(super::skipped(), line.trim());
            continue;
        };
        let mut kind = PartType {
            decals: decals.split(':').map(str::to_owned).collect(),
            ..PartType::default()
        };
        // A unit letter stands before the family in the older versions.
        let unit = matches!(head.get(2), Some(&("I" | "M"))) && number(head.get(4)).is_some();
        let at = if unit { 4 } else { 3 };
        for _ in 0..count(head.get(at)) {
            if !gate(lines, &mut kind) {
                break;
            }
        }
        while lines.take_if(|l| l.starts_with("SIGPIN")).is_some() {}
        let pins = count(head.get(at + 2));
        names(lines, pins, &mut kind.pins);
        super::blocks::skip(lines);
        types.insert((*name).to_owned(), kind);
    }
    types
}

/// Reads one gate: `G swap pins`, then the pins as `number.swap.type.function`.
fn gate(lines: &mut Lines<'_>, kind: &mut PartType) -> bool {
    let is_gate = |line: &str| {
        let row = words(line);
        matches!(row.first(), Some(&("G" | "S"))) && number(row.get(2)).is_some()
    };
    let Some(line) = lines.take_if(is_gate) else {
        return false;
    };
    let mut pins = Vec::new();
    names(lines, count(words(line).get(2)), &mut pins);
    for pin in pins {
        let mut fields = pin.splitn(4, '.');
        let (Some(number), Some(function)) = (fields.next(), fields.nth(2)) else {
            continue;
        };
        if !function.is_empty() {
            kind.functions
                .insert(number.to_owned(), function.to_owned());
        }
    }
    true
}

/// Reads words over as many lines as they take.
fn names(lines: &mut Lines<'_>, total: usize, read: &mut Vec<String>) {
    while read.len() < total {
        let Some(line) = lines.take() else { break };
        read.extend(words(line).into_iter().map(str::to_owned));
    }
}
