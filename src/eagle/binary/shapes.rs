//! Wires, texts and the other single items, which are the same in boards, sheets, packages and symbols.
//!
//! An attribute is left out where it has the value that a missing one stands for, as EAGLE does in the XML.

use super::records::{Kind, Record};
use crate::eagle::tree::Node;

/// A length in millimetres, from tenths of a micrometre, exact and without zeros at the end.
pub(super) fn millimetres(tenths: i64) -> String {
    let sign = if tenths < 0 { "-" } else { "" };
    let (whole, part) = (
        tenths.unsigned_abs() / 10_000,
        tenths.unsigned_abs() % 10_000,
    );
    let text = format!("{sign}{whole}.{part:04}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// A position or another pair of coordinates.
fn place(node: Node, record: &Record<'_>, x: &str, y: &str, at: usize) -> Node {
    node.with(x, millimetres(record.i32_at(at)))
        .with(y, millimetres(record.i32_at(at + 4)))
}

pub(super) fn at_position(node: Node, record: &Record<'_>) -> Node {
    place(node, record, "x", "y", 4)
}

/// The angle with its marks for mirrored and spin. A full turn is 4096.
pub(super) fn rotation(word: u16) -> Option<String> {
    let (spin, mirrored, angle) = (word & 0x4000 != 0, word & 0x1000 != 0, word & 0x0FFF);
    if !spin && !mirrored && angle == 0 {
        return None;
    }
    let tenths = (f64::from(angle) * 3600.0 / 4096.0).round();
    let marks = [if spin { "S" } else { "" }, if mirrored { "M" } else { "" }];
    Some(format!("{}R{}", marks.concat(), tenths / 10.0))
}

/// The name for a number, if it is not the one that a missing attribute stands for.
pub(super) fn named(names: &[&'static str], number: u8, usual: &str) -> Option<&'static str> {
    let name = names.get(usize::from(number)).copied();
    name.filter(|n| *n != usual)
}

/// Drawings of all kinds. None for a record that is something else.
pub(super) fn drawing(record: &Record<'_>) -> Option<Node> {
    Some(match record.kind? {
        Kind::Wire => wire(record),
        Kind::Circle => at_position(Node::new("circle"), record)
            .with("radius", millimetres(record.i32_at(12)))
            .with("width", millimetres(record.i32_at(20) * 2))
            .with("layer", record.byte(3)),
        Kind::Rectangle => {
            let corners = corners(Node::new("rectangle"), record);
            corners
                .with("layer", record.byte(3))
                .with_some("rot", rotation(record.u16_at(20)))
        }
        Kind::Hole => {
            at_position(Node::new("hole"), record).with("drill", millimetres(record.doubled(12)))
        }
        Kind::Text => text(Node::new("text"), record).with_text(record.text(18)),
        Kind::Label => text(Node::new("label"), record),
        Kind::Junction => at_position(Node::new("junction"), record),
        Kind::Polygon => polygon(record),
        Kind::Frame => frame(record),
        _ => return None,
    })
}

fn corners(node: Node, record: &Record<'_>) -> Node {
    place(place(node, record, "x1", "y1", 4), record, "x2", "y2", 12)
}

/// A wire. Its last byte says how it is bent: 0 not at all, 0x78 to 0x7B by a quarter and 0x7C to 0x7F by half of a
/// circle, and 0x81 as [`Arc`] tells.
fn wire(record: &Record<'_>) -> Node {
    let flags = record.byte(22);
    let turn = |angle: &str| {
        let sign = if flags & 0x20 == 0 { "-" } else { "" };
        Some(format!("{sign}{angle}"))
    };
    let (node, curve) = match record.byte(23) {
        0x78..=0x7B => (corners(Node::new("wire"), record), turn("90")),
        0x7C..=0x7F => (corners(Node::new("wire"), record), turn("180")),
        0x81 => {
            let arc = Arc::of(record);
            let node = Node::new("wire")
                .with("x1", millimetres(arc.start[0]))
                .with("y1", millimetres(arc.start[1]))
                .with("x2", millimetres(arc.end[0]))
                .with("y2", millimetres(arc.end[1]));
            (node, arc.curve(flags & 0x20 != 0).map(|c| c.to_string()))
        }
        _ => (corners(Node::new("wire"), record), None),
    };
    let styles = ["continuous", "longdash", "shortdash", "dashdot"];
    node.with("width", millimetres(record.doubled(20)))
        .with("layer", record.byte(3))
        .with_some("curve", curve)
        .with_some("style", named(&styles, flags & 3, "continuous"))
        .with_some("cap", (flags & 0x10 != 0).then_some("flat"))
}

/// An arc of any angle. Its coordinates have only three bytes each, which leaves room for one of the centre: X where
/// the chord is steep and Y where it is flat. The other one follows from the ends. The signs are in one more byte.
struct Arc {
    start: [i64; 2],
    end: [i64; 2],
    centre: i64,
}

impl Arc {
    fn of(record: &Record<'_>) -> Self {
        let signs = record.byte(19);
        let signed = |[a, b, c]: [u8; 3], sign: u8| {
            let value = i64::from(u32::from_le_bytes([a, b, c, 0]));
            value - if signs & sign == 0 { 0 } else { 1 << 24 }
        };
        let coordinate = |at: usize, sign: u8| {
            signed(
                [record.byte(at), record.byte(at + 1), record.byte(at + 2)],
                sign,
            )
        };
        let centre = [record.byte(7), record.byte(11), record.byte(15)];
        Self {
            start: [coordinate(4, 2), coordinate(8, 4)],
            end: [coordinate(12, 8), coordinate(16, 16)],
            centre: signed(centre, 1),
        }
    }

    /// The angle from the start to the end, positive for counter-clockwise. None when the ends are the same.
    fn curve(&self, counter_clockwise: bool) -> Option<f64> {
        let [x1, y1, x2, y2] = [self.start[0], self.start[1], self.end[0], self.end[1]];
        let (dx, dy) = ((x2 - x1) as f64, (y2 - y1) as f64);
        if dx == 0.0 && dy == 0.0 {
            return None;
        }
        // From here on the start is the origin. The centre is on the line that halves the chord at a right angle.
        let half = dx.mul_add(dx, dy * dy) / 2.0;
        let (cx, cy) = if dx.abs() < dy.abs() {
            let cx = (self.centre - x1) as f64;
            (cx, (half - cx * dx) / dy)
        } else {
            let cy = (self.centre - y1) as f64;
            ((half - cy * dy) / dx, cy)
        };
        let sweep = (dy - cy).atan2(dx - cx) - (-cy).atan2(-cx);
        let degrees = sweep.to_degrees().rem_euclid(360.0);
        let turned = if counter_clockwise {
            degrees
        } else {
            degrees - 360.0
        };
        Some((turned * 1e6).round() / 1e6)
    }
}

/// The description of a drawing item, with its language as an attribute. The files have it as a tag in front.
pub(super) fn description(text: &str) -> Node {
    let node = Node::new("description");
    let tagged = text.strip_prefix("<language ");
    match tagged.and_then(|t| t.split_once('>')) {
        Some((language, rest)) => node.with("language", language).with_text(rest),
        None => node.with_text(text),
    }
}

/// The attributes that every text has.
pub(super) fn text(node: Node, record: &Record<'_>) -> Node {
    let ratio = record.u16_at(14) >> 2 & 0x1F;
    let fonts = ["vector", "proportional", "fixed"];
    at_position(node, record)
        .with("size", millimetres(record.doubled(12)))
        .with("layer", record.byte(3))
        .with_some("font", named(&fonts, record.byte(2) & 3, "proportional"))
        .with_some("ratio", (ratio != 8).then_some(ratio))
        .with_some("rot", rotation(record.u16_at(16)))
}

/// The distance of hatch lines that a missing one stands for, in tenths of a micrometre.
const USUAL_SPACING: i64 = 12_700;

/// A polygon. Its corners are the starts of the wires inside.
fn polygon(record: &Record<'_>) -> Node {
    let flags = record.byte(19);
    let rank = flags >> 1 & 7;
    let (spacing, isolate) = (record.doubled(14), record.doubled(16));
    let hatched = flags & 1 != 0;
    let mut node = Node::new("polygon")
        .with("width", millimetres(record.doubled(12)))
        .with("layer", record.byte(18))
        .with_some(
            "spacing",
            (spacing != USUAL_SPACING).then(|| millimetres(spacing)),
        )
        .with_some("pour", hatched.then_some("hatch"))
        .with_some("isolate", (isolate != 0).then(|| millimetres(isolate)))
        .with_some("orphans", (flags & 0x40 != 0).then_some("yes"))
        .with_some("thermals", (flags & 0x80 == 0).then_some("no"))
        // A polygon in a package has 7, which is no rank, and 1 is the usual one.
        .with_some("rank", (2..=6).contains(&rank).then_some(rank));
    for corner in record.all(Kind::Wire).map(wire) {
        let vertex = Node::new("vertex")
            .with_some("x", corner.attr("x1"))
            .with_some("y", corner.attr("y1"))
            .with_some("curve", corner.attr("curve"));
        node.children.push(vertex);
    }
    node
}

fn frame(record: &Record<'_>) -> Node {
    let borders = record.byte(22);
    let absent = |bit: u8| (borders & bit == 0).then_some("no");
    corners(Node::new("frame"), record)
        .with("columns", record.byte(20))
        .with("rows", record.byte(21))
        .with("layer", record.byte(3))
        .with_some("border-bottom", absent(1))
        .with_some("border-right", absent(2))
        .with_some("border-top", absent(4))
        .with_some("border-left", absent(8))
}

/// An attribute with its place: its name and value are one text, such as `MPN!BSS138`. A `#` before the mark says that
/// the value can be changed.
pub(super) fn name_and_value(text: &str) -> (&str, &str) {
    let (name, value) = text.split_once('!').unwrap_or((text, ""));
    (name.strip_suffix('#').unwrap_or(name), value)
}

/// The texts of a part that was smashed, as the attributes that they are in the XML.
pub(super) fn part_texts(owner: &Record<'_>) -> impl Iterator<Item = Node> {
    owner.group(0).iter().filter_map(|r| {
        let name = match r.kind? {
            Kind::NameText => "NAME",
            Kind::ValueText => "VALUE",
            Kind::PartText => "PART",
            Kind::GateText => "GATE",
            Kind::XrefText => "XREF",
            Kind::PlacedAttribute => {
                let (name, value) = name_and_value(r.text(18));
                // EAGLE puts an attribute that is not shown where the part is. The record has no other mark for it.
                let hidden = r.rest(4).get(..8) == owner.rest(4).get(..8);
                let node = Node::new("attribute")
                    .with("name", name)
                    .with("value", value);
                return Some(text(node, r).with_some("display", hidden.then_some("off")));
            }
            _ => return None,
        };
        Some(text(Node::new("attribute").with("name", name), r))
    })
}

/// Whether a part was smashed: it says so, or, in older files, it has texts of its own.
pub(super) fn is_smashed(owner: &Record<'_>) -> bool {
    let texts = [
        Kind::NameText,
        Kind::ValueText,
        Kind::PartText,
        Kind::GateText,
    ];
    let has_text = |r: &Record<'_>| r.kind.is_some_and(|k| texts.contains(&k));
    owner.byte(18) & 1 != 0 || owner.group(0).iter().any(has_text)
}

/// Names of a list, each only once: one that comes again gets a number, so that references by name find it.
pub(super) fn unique_names<'r>(
    names: impl Iterator<Item = &'r str>,
    without_name: &str,
) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut unique = Vec::new();
    for (index, name) in names.enumerate() {
        let mut name = if name.is_empty() {
            format!("{without_name}{}", index + 1)
        } else {
            name.to_owned()
        };
        let mut number = index + 1;
        let first = name.clone();
        while !seen.insert(name.clone()) {
            name = format!("{first}_{number}");
            number += 1;
        }
        unique.push(name);
    }
    unique
}

/// What a reference by number means. The first item of a list is 1.
pub(super) fn item<T>(list: &[T], number: impl Into<usize>) -> Option<&T> {
    list.get(number.into().checked_sub(1)?)
}
