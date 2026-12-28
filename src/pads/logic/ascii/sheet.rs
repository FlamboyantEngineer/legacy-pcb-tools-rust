//! Parts and nets of a sheet.

use super::super::data::{
    Bus, Label, NetName, Part, Reference, ReferenceKind, Signal, TextPlace, Wire, special_kind,
};
use super::cursor::{Fields, Lines, font, starts_with_numbers};
use super::items::{points, text_place};
use super::symbols::{attribute, font_lines, label_spot, pin_text};
use ecad_model::geometry::Point;

/// The parts of a sheet. A supply symbol among them goes to `references`.
pub(super) fn parts(lines: &mut Lines<'_>, references: &mut Vec<Reference>) -> Vec<Part> {
    let mut parts = Vec::new();
    while let Some(line) = lines.next_filled() {
        let mut words = line.split_whitespace();
        let third = words.nth(2).unwrap_or_default();
        if special_kind(third).is_some() {
            references.push(reference(line));
        } else if starts_with_numbers(third, 1) {
            parts.push(part(line, lines));
        }
    }
    parts
}

/// `reference type x y rotation mirror number_height number_width name_height name_width labels attributes pins 0
/// alternate hidden`, then the labels, the attributes and the places of the pin numbers.
fn part(line: &str, lines: &mut Lines<'_>) -> Part {
    let mut fields = Fields::new(line);
    let mut part = Part {
        reference: fields.word().to_owned(),
        type_name: fields.word().to_owned(),
        at: fields.point(),
        rotation: fields.number(),
        mirror: fields.integer() as u8 & 3,
        ..Part::default()
    };
    part.number_look = pin_text(&mut fields);
    part.name_look = pin_text(&mut fields);
    let [labels, attributes, pins] = [(); 3].map(|()| fields.count());
    fields.word();
    part.alternate = fields.count();
    part.hidden = fields.integer() as u32;
    font_lines(lines, [&mut part.number_look, &mut part.name_look]);
    while part.labels.len() < labels {
        let Some(line) = lines.next_if(|line| starts_with_numbers(line, 6)) else {
            break;
        };
        let (place, flag) = text_place(line);
        part.labels.push(Label {
            place,
            name: lines.next().unwrap_or_default().trim().to_owned(),
            hidden: flag & 8 != 0,
        });
    }
    while part.attributes.len() < attributes {
        let Some(line) = lines.next_if(|line| line.starts_with('"')) else {
            break;
        };
        let (name, mut value) = attribute(line);
        // The value of some programs goes on over several lines.
        let goes_on = |line: &str| {
            !line.trim().is_empty() && !line.starts_with('"') && !starts_with_numbers(line, 5)
        };
        while let Some(more) = lines.next_if(goes_on) {
            value.push('\n');
            value.push_str(more.trim());
        }
        part.attributes.push((name, value));
    }
    while part.numbers.len() < pins {
        let Some(line) = lines.next_if(|line| starts_with_numbers(line, 5)) else {
            break;
        };
        let mut fields = Fields::new(line);
        part.numbers.push((fields.count(), label_spot(&mut fields)));
    }
    part
}

/// `@@@B0 net corners`, then the corners.
pub(super) fn buses(lines: &mut Lines<'_>) -> Vec<Bus> {
    let mut buses = Vec::new();
    while let Some(line) = lines.next_filled() {
        let mut fields = Fields::new(line);
        let id = fields.word();
        if !id.starts_with("@@@B") {
            continue;
        }
        let net = fields.word().to_owned();
        let count = fields.count();
        buses.push(Bus {
            id: id.to_owned(),
            net,
            corners: points(lines, count),
        });
    }
    buses
}

pub(super) fn references(lines: &mut Lines<'_>) -> Vec<Reference> {
    let mut references = Vec::new();
    while let Some(line) = lines.next_filled() {
        if line.starts_with("@@@O") {
            references.push(reference(line));
        }
    }
    references
}

/// `@@@O0 net symbol x y rotation mirror variant`. The symbol is a bus for a bus entry, and `@TERM` for a wire end.
fn reference(line: &str) -> Reference {
    let mut fields = Fields::new(line);
    let (id, net, symbol) = (fields.word(), fields.word(), fields.word());
    let at = fields.point();
    let rotation = fields.number();
    let mirror = fields.integer() as u8 & 3;
    let variant = fields.integer();
    let kind = if symbol.starts_with("@@@B") {
        ReferenceKind::BusEntry
    } else if symbol.starts_with('@') {
        ReferenceKind::End
    } else {
        ReferenceKind::Symbol(symbol.to_owned(), usize::try_from(variant).unwrap_or(0))
    };
    Reference {
        id: id.to_owned(),
        net: net.to_owned(),
        bus: (kind == ReferenceKind::BusEntry).then(|| symbol.to_owned()),
        kind,
        at,
        rotation,
        mirror,
    }
}

/// `@@@D0 x y`.
pub(super) fn dots(lines: &mut Lines<'_>) -> Vec<(String, Point)> {
    let mut dots = Vec::new();
    while let Some(line) = lines.next_filled() {
        let mut fields = Fields::new(line);
        let id = fields.word();
        if id.starts_with("@@@D") && starts_with_numbers(fields.rest(), 2) {
            dots.push((id.to_owned(), fields.point()));
        }
    }
    dots
}

/// A net from its line `*SIGNAL* name flags members`: the members of a bus, then its connections.
pub(super) fn signal(line: &str, lines: &mut Lines<'_>) -> Signal {
    let mut fields = Fields::new(line);
    fields.word();
    let mut signal = Signal {
        name: fields.word().to_owned(),
        ..Signal::default()
    };
    while let Some(line) = lines.next_filled() {
        let mut fields = Fields::new(line);
        if line.starts_with('"') {
            signal.members.push(fields.quoted().to_owned());
            continue;
        }
        let (from, to) = (fields.word().to_owned(), fields.word().to_owned());
        if !fields.is_number() {
            continue;
        }
        let count = fields.count();
        signal.wires.push(Wire {
            from,
            to,
            corners: points(lines, count),
        });
    }
    signal
}

/// `net owner x y rotation justification x y rotation flags -1 width height font`.
pub(super) fn net_names(lines: &mut Lines<'_>) -> Vec<NetName> {
    let mut names = Vec::new();
    while let Some(line) = lines.next_filled() {
        let mut fields = Fields::new(line);
        let (net, owner) = (fields.word(), fields.word());
        if !starts_with_numbers(fields.rest(), 4) {
            continue;
        }
        let spot = label_spot(&mut fields);
        let mut numbers = Vec::new();
        while fields.is_number() {
            numbers.push(fields.length());
        }
        let place = TextPlace {
            at: spot.at,
            upright: spot.upright,
            justification: spot.justification,
            height: numbers.last().copied().unwrap_or(0),
            width: 0,
            font: font(fields.rest()),
        };
        names.push(NetName {
            net: net.to_owned(),
            owner: owner.to_owned(),
            place,
        });
    }
    names
}
