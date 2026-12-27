//! Schematics: parts refer to device sets by number, and nets to parts, gates and pins.

use super::board::attribute;
use super::library::{device_name, library, technologies};
use super::records::{Kind, Record};
use super::shapes::{at_position, drawing, is_smashed, item, part_texts, rotation};
use super::trailer::Trailer;
use crate::eagle::tree::Node;

/// What parts and pins refer to by number.
struct Tables<'r, 'a> {
    libraries: Vec<Library<'r, 'a>>,
    /// The parts of all sheets, in the order of the file.
    parts: Vec<&'r Record<'a>>,
}

struct Library<'r, 'a> {
    name: &'r str,
    symbols: Vec<&'r Record<'a>>,
    sets: Vec<&'r Record<'a>>,
}

/// The element `schematic`.
pub(super) fn schematic(record: &Record<'_>, trailer: &Trailer<'_>) -> Node {
    let sheets: Vec<_> = record.all(Kind::Sheet).collect();
    let tables = Tables {
        libraries: record.all(Kind::Library).map(tables_of).collect(),
        parts: sheets.iter().flat_map(|s| s.all(Kind::Part)).collect(),
    };
    let attributes = || record.all(Kind::Attribute);
    // An asterisk stands for the whole drawing. The other attributes name their part.
    let global = attributes().filter(|a| a.text(2) == "*");
    let mut parts: Vec<Node> = Vec::new();
    let mut known = std::collections::HashSet::new();
    for part in &tables.parts {
        let name = part.text(11);
        // A part with gates on several sheets is there once for each of them.
        if known.insert(name) {
            let own = attributes().filter(|a| a.text(2) == name);
            parts.push(tables.part(part).with_children(own.map(attribute)));
        }
    }
    Node::new("schematic")
        .with_child(Node::new("libraries").with_children(record.all(Kind::Library).map(library)))
        .with_child(Node::new("attributes").with_children(global.map(attribute)))
        .with_child(Node::new("classes").with_children(trailer.classes.iter().cloned()))
        .with_child(Node::new("parts").with_children(parts))
        .with_child(Node::new("sheets").with_children(sheets.iter().map(|s| tables.sheet(s))))
}

fn tables_of<'r, 'a>(record: &'r Record<'a>) -> Library<'r, 'a> {
    let sections = || [0, 1, 2].into_iter().flat_map(|i| record.group(i));
    let name = sections().map(|s| s.text(16)).find(|n| !n.is_empty());
    Library {
        name: name.unwrap_or_default(),
        symbols: sections().flat_map(|s| s.all(Kind::Symbol)).collect(),
        sets: sections().flat_map(|s| s.all(Kind::DeviceSet)).collect(),
    }
}

/// The name of a device with its variant and technology, which is the value of a part that has none of its own. Marks in
/// the name say where the two go: `?` and `*`. They are at the end without them.
fn full_name(set: &str, device: &str, technology: &str) -> String {
    let mut name = set.to_owned();
    for (mark, part) in [('?', device), ('*', technology)] {
        if name.contains(mark) {
            name = name.replace(mark, part);
        } else {
            name.push_str(part);
        }
    }
    name
}

impl<'r, 'a> Tables<'r, 'a> {
    fn device_set(&self, part: &Record<'_>) -> Option<(&Library<'r, 'a>, &'r Record<'a>)> {
        let library = item(&self.libraries, part.u16_at(4))?;
        let set = item(&library.sets, part.u16_at(6))?;
        Some((library, set))
    }

    fn part(&self, record: &Record<'_>) -> Node {
        let found = self.device_set(record);
        let device = found.and_then(|(_, set)| {
            let number = usize::from(record.byte(8)).checked_sub(1)?;
            set.all(Kind::Device).nth(number)
        });
        let technologies = device.map(technologies).unwrap_or_default();
        let technology = item(&technologies, record.u16_at(9)).map_or("", |t| t.name.as_str());
        let set = found.map_or("", |(_, set)| set.text(18));
        let device = device.map_or("", device_name);
        let value = record.text(16);
        let usual = full_name(set, device, technology);
        Node::new("part")
            .with("name", record.text(11))
            .with("library", found.map_or("", |(library, _)| library.name))
            .with("deviceset", set)
            .with("device", device)
            .with_some("technology", (!technology.is_empty()).then_some(technology))
            .with_some(
                "value",
                (!value.is_empty() && value != usual).then_some(value),
            )
    }

    fn gate(&self, part: &Record<'_>, number: u16) -> Option<&'r Record<'a>> {
        let (_, set) = self.device_set(part)?;
        set.all(Kind::Gate).nth(usize::from(number).checked_sub(1)?)
    }

    fn sheet(&self, record: &Record<'_>) -> Node {
        let list = |name: &str, nodes: Vec<Node>| Node::new(name).with_children(nodes);
        let instances = record.all(Kind::Part).flat_map(|part| {
            let placed = part.all(Kind::Instance);
            placed.map(|i| self.instance(part, i))
        });
        let buses = record.all(Kind::Bus).map(|bus| {
            let node = Node::new("bus").with("name", bus.text(4));
            node.with_children(bus.all(Kind::Segment).map(|s| self.segment(s)))
        });
        let plain = record.group(0).iter().filter_map(drawing);
        Node::new("sheet")
            .with_child(list("plain", plain.collect()))
            .with_child(list("instances", instances.collect()))
            .with_child(list("busses", buses.collect()))
            .with_child(list(
                "nets",
                record.all(Kind::Net).map(|n| self.net(n)).collect(),
            ))
    }

    fn instance(&self, part: &Record<'_>, record: &Record<'_>) -> Node {
        let gate = self.gate(part, record.u16_at(14));
        let node = Node::new("instance")
            .with("part", part.text(11))
            .with("gate", gate.map_or("", |g| g.text(16)));
        at_position(node, record)
            .with_some("smashed", is_smashed(record).then_some("yes"))
            .with_some("rot", rotation(record.u16_at(16)))
            .with_children(part_texts(record))
    }

    fn net(&self, record: &Record<'_>) -> Node {
        Node::new("net")
            .with("name", record.text(16))
            .with("class", record.byte(13) & 15)
            .with_children(record.all(Kind::Segment).map(|s| self.segment(s)))
    }

    fn segment(&self, record: &Record<'_>) -> Node {
        let inside = record.group(0).iter().filter_map(|r| match r.kind? {
            Kind::PinRef => self.pin(r),
            _ => drawing(r),
        });
        Node::new("segment").with_children(inside)
    }

    fn pin(&self, record: &Record<'_>) -> Option<Node> {
        let part = item(&self.parts, record.u16_at(4))?;
        let gate = self.gate(part, record.u16_at(6))?;
        let (library, _) = self.device_set(part)?;
        let symbol = item(&library.symbols, gate.u16_at(14))?;
        let number = usize::from(record.u16_at(8)).checked_sub(1)?;
        Some(
            Node::new("pinref")
                .with("part", part.text(11))
                .with("gate", gate.text(16))
                .with("pin", symbol.all(Kind::Pin).nth(number)?.text(14)),
        )
    }
}
