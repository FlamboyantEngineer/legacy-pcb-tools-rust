//! The parts on the board, the jumpers and the test points.

use std::collections::BTreeMap;

use super::lines::{Lines, Unit, count, integer, number, words};
use super::shapes::{Style, label};
use crate::notes::Notes;
use crate::pads::layout::model::{JumperKind, Part, TestPoint};

/// A line such as `C{1-99}` stands for at most this many parts.
pub(super) const MOST_IN_RANGE: u32 = 1024;

/// Reads the section with the parts.
pub(super) fn parts(
    lines: &mut Lines<'_>,
    unit: Unit,
    style: Style,
    notes: &mut Notes,
) -> Vec<Part> {
    let mut parts = Vec::new();
    while let Some(line) = lines.take() {
        let head = words(line);
        let (Some(names), Some(kind)) = (head.first(), head.get(1)) else {
            notes.add(super::skipped(), line.trim());
            continue;
        };
        let (kind, decal) = match kind.split_once('@') {
            Some((kind, decal)) => (kind, Some(decal.to_owned())),
            None => (*kind, None),
        };
        let mut part = Part {
            kind: kind.to_owned(),
            decal,
            alternate: count(head.get(7)),
            at: head.get(2..).and_then(|w| unit.point(w)),
            rotation: number(head.get(4)).unwrap_or(0.0),
            bottom: head.get(6) == Some(&"M"),
            ..Part::default()
        };
        if let Some(line) = lines.take_if(is_reuse) {
            part.reuse = words(line).get(1).map(|w| (*w).to_owned());
        }
        while let Some(label) = label(lines, unit, style) {
            part.labels.push(label);
        }
        super::blocks::skip(lines);
        // A single part can take its labels and attributes without copying them.
        let mut names = range(names);
        if let Some(last) = names.next_back() {
            parts.extend(names.map(|name| Part {
                name,
                ..part.clone()
            }));
            part.name = last;
            parts.push(part);
        }
    }
    parts
}

fn is_reuse(line: &str) -> bool {
    line.trim_start().starts_with(".REUSE.")
}

/// The names that `C{2-5}` stands for, or the word itself.
pub(super) fn range(
    word: &str,
) -> impl DoubleEndedIterator<Item = String> + ExactSizeIterator + Clone + '_ {
    let inner = word.split_once('{').and_then(|(prefix, rest)| {
        let (range, suffix) = rest.split_once('}')?;
        let (first, last) = range.split_once('-')?;
        let first: u32 = first.trim().parse().ok()?;
        let last: u32 = last.trim().parse().ok()?;
        let last = last.min(first.saturating_add(MOST_IN_RANGE));
        let count = if first > last { 0 } else { last - first + 1 };
        Some((prefix, suffix, first, count))
    });
    let count = inner.map_or(1, |(_, _, _, count)| count);
    (0..count).map(move |offset| match inner {
        Some((prefix, suffix, first, _)) => format!("{prefix}{}{suffix}", first + offset),
        None => word.to_owned(),
    })
}

/// Reads the kinds of jumpers: `name flags min max step labels padstack [end padstack]`.
pub(super) fn jumpers(
    lines: &mut Lines<'_>,
    unit: Unit,
    style: Style,
) -> BTreeMap<String, JumperKind> {
    let mut jumpers = BTreeMap::new();
    while let Some(line) = lines.take() {
        let head = words(line);
        let (Some(name), Some(start)) = (head.first(), head.get(6)) else {
            continue;
        };
        let mut jumper = JumperKind {
            start: (*start).to_owned(),
            end: (*head.get(7).unwrap_or(start)).to_owned(),
            labels: Vec::new(),
        };
        while let Some(label) = label(lines, unit, style) {
            jumper.labels.push(label);
        }
        jumpers.insert((*name).to_owned(), jumper);
    }
    jumpers
}

/// Reads the test points: `VIA|PIN x y side net name`.
pub(super) fn test_points(lines: &mut Lines<'_>, unit: Unit) -> Vec<TestPoint> {
    let mut points = Vec::new();
    while let Some(line) = lines.take() {
        let row = words(line);
        let Some(at) = row.get(1..).and_then(|w| unit.point(w)) else {
            continue;
        };
        points.push(TestPoint {
            at,
            bottom: integer(row.get(3)) == Some(0),
            net: row.get(4).map(|n| (*n).to_owned()),
        });
    }
    points
}
