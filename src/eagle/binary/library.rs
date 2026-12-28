//! Libraries: packages, symbols and device sets.

use std::collections::BTreeMap;

use super::records::{Kind, Record, TECHNOLOGIES};
use super::shapes::{
    at_position, description, drawing, item, millimetres, named, rotation, unique_names,
};
use crate::eagle::tree::Node;

/// The most technologies that one device has names for here.
const MOST_TECHNOLOGIES: usize = 256;

/// A library of a schematic or a library file.
pub(super) fn library(record: &Record<'_>, name: &str) -> Node {
    let (sets, symbols, packages) = (record.group(0), record.group(1), record.group(2));
    let packages: Vec<_> = packages.iter().flat_map(|s| s.all(Kind::Package)).collect();
    let symbols: Vec<_> = symbols.iter().flat_map(|s| s.all(Kind::Symbol)).collect();
    let sets = sets.iter().flat_map(|s| s.all(Kind::DeviceSet));
    let parts = Parts {
        packages: &packages,
        symbols: &symbols,
    };
    let about = record.group(2).first().map_or("", |s| s.text(10));
    Node::new("library")
        .with("name", name)
        .with_children(described(about))
        .with_child(
            Node::new("packages").with_children(packages.iter().map(|p| package(p, p.text(18)))),
        )
        .with_child(Node::new("symbols").with_children(symbols.iter().map(|s| symbol(s))))
        .with_child(Node::new("devicesets").with_children(sets.map(|s| parts.device_set(s))))
}

/// The packages of a library of a board, with names that are there only once.
pub(super) fn board_library(record: &Record<'_>, name: &str) -> Node {
    let packages: Vec<_> = record.all(Kind::Package).collect();
    let names = package_names(&packages);
    let packages = packages.iter().zip(&names).map(|(p, n)| package(p, n));
    Node::new("library")
        .with("name", name)
        .with_children(described(record.text(10)))
        .with_child(Node::new("packages").with_children(packages))
}

pub(super) fn package_names(packages: &[&Record<'_>]) -> Vec<String> {
    unique_names(packages.iter().map(|p| p.text(18)), "PACKAGE")
}

fn described(text: &str) -> Option<Node> {
    (!text.is_empty()).then(|| description(text))
}

fn package(record: &Record<'_>, name: &str) -> Node {
    let shape = |r: &Record<'_>| match r.kind? {
        Kind::Pad => Some(pad(r)),
        Kind::Smd => Some(smd(r)),
        _ => drawing(r),
    };
    Node::new("package")
        .with("name", name)
        .with_children(described(record.text(13)))
        .with_children(record.group(0).iter().filter_map(shape))
}

/// Pads and SMDs have their name in one of two places, by the version.
pub(super) fn pad_name<'r>(record: &'r Record<'_>) -> &'r str {
    match record.text(19) {
        "" => record.text(16),
        name => name,
    }
}

/// Files of version 3 have the name where the rotation and the flags are later.
fn turn_and_flags(record: &Record<'_>) -> (Option<String>, u8) {
    if record.text(16).is_empty() {
        (rotation(record.u16_at(16)), record.byte(18))
    } else {
        (None, 0)
    }
}

fn pad(record: &Record<'_>) -> Node {
    let shapes = ["square", "round", "octagon", "long", "offset"];
    let diameter = record.doubled(14);
    let (turn, flags) = turn_and_flags(record);
    at_position(Node::new("pad").with("name", pad_name(record)), record)
        .with("drill", millimetres(record.doubled(12)))
        .with_some("diameter", (diameter != 0).then(|| millimetres(diameter)))
        .with_some("shape", named(&shapes, record.byte(2), "round"))
        .with_some("rot", turn)
        .with_some("stop", (flags & 1 != 0).then_some("no"))
        .with_some("thermals", (flags & 4 != 0).then_some("no"))
        .with_some("first", (flags & 8 != 0).then_some("yes"))
}

fn smd(record: &Record<'_>) -> Node {
    let roundness = record.byte(2);
    let (turn, flags) = turn_and_flags(record);
    at_position(Node::new("smd").with("name", pad_name(record)), record)
        .with("dx", millimetres(record.doubled(12)))
        .with("dy", millimetres(record.doubled(14)))
        .with("layer", record.byte(3))
        .with_some("roundness", (roundness != 0).then_some(roundness))
        .with_some("rot", turn)
        .with_some("stop", (flags & 1 != 0).then_some("no"))
        .with_some("cream", (flags & 2 != 0).then_some("no"))
        .with_some("thermals", (flags & 4 != 0).then_some("no"))
}

fn symbol(record: &Record<'_>) -> Node {
    let shape = |r: &Record<'_>| match r.kind? {
        Kind::Pin => Some(pin(r)),
        _ => drawing(r),
    };
    Node::new("symbol")
        .with("name", record.text(16))
        .with_children(record.group(0).iter().filter_map(shape))
}

fn pin(record: &Record<'_>) -> Node {
    let visible = ["off", "pad", "pin", "both"];
    let lengths = ["point", "short", "middle", "long"];
    let directions = ["nc", "in", "out", "io", "oc", "pwr", "pas", "hiz", "sup"];
    let functions = ["none", "dot", "clk", "dotclk"];
    let (look, kind, swap) = (record.byte(2), record.byte(12), record.byte(13));
    at_position(Node::new("pin").with("name", record.text(14)), record)
        .with_some("visible", named(&visible, look >> 6, "both"))
        .with_some("length", named(&lengths, kind >> 4 & 3, "long"))
        .with_some("direction", named(&directions, kind & 15, "io"))
        .with_some("function", named(&functions, look & 3, "none"))
        .with_some("swaplevel", (swap != 0).then_some(swap))
        .with_some("rot", rotation(u16::from(kind >> 6) << 10))
}

/// What device sets refer to by number.
struct Parts<'r, 'a> {
    packages: &'r [&'r Record<'a>],
    symbols: &'r [&'r Record<'a>],
}

/// A gate with the names of the pins of its symbol.
struct Gate<'r> {
    name: &'r str,
    pins: Vec<&'r str>,
}

impl Parts<'_, '_> {
    fn device_set(&self, record: &Record<'_>) -> Node {
        let prefix = record.text(8);
        let gates: Vec<_> = record.all(Kind::Gate).collect();
        let pins: Vec<_> = gates.iter().map(|g| self.pins(g)).collect();
        // The low bits say how many bits of a connection are for the pin. The high one says that it has one byte.
        let layout = record.byte(7);
        let devices = record.all(Kind::Device);
        let devices = devices.map(|d| self.device(d, &pins, layout));
        Node::new("deviceset")
            .with("name", record.text(18))
            .with_some("prefix", (!prefix.is_empty()).then_some(prefix))
            .with_some("uservalue", (record.byte(6) & 1 != 0).then_some("yes"))
            .with_children(described(record.text(13)))
            .with_child(Node::new("gates").with_children(gates.iter().map(|g| self.gate(g))))
            .with_child(Node::new("devices").with_children(devices))
    }

    fn pins<'r>(&'r self, gate: &'r Record<'_>) -> Gate<'r> {
        let symbol = item(self.symbols, gate.u16_at(14));
        let pins = symbol.into_iter().flat_map(|s| s.all(Kind::Pin));
        Gate {
            name: gate.text(16),
            pins: pins.map(|p| p.text(14)).collect(),
        }
    }

    fn gate(&self, record: &Record<'_>) -> Node {
        let levels = ["must", "can", "next", "request", "always"];
        let swap = record.byte(13);
        let symbol = item(self.symbols, record.u16_at(14));
        let node = Node::new("gate")
            .with("name", record.text(16))
            .with("symbol", symbol.map_or("", |s| s.text(16)));
        at_position(node, record)
            .with_some("addlevel", named(&levels, record.byte(12), "next"))
            .with_some("swaplevel", (swap != 0).then_some(swap))
    }

    fn device(&self, record: &Record<'_>, gates: &[Gate<'_>], layout: u8) -> Node {
        let package = item(self.packages, record.u16_at(4));
        let mut node = Node::new("device")
            .with("name", device_name(record))
            .with_some("package", package.map(|p| p.text(18)));
        if let Some(package) = package {
            let bytes: Vec<_> = record
                .all(Kind::Connections)
                .flat_map(|c| c.rest(2))
                .copied()
                .collect();
            let connects = connections(&bytes, layout, package, gates);
            if !connects.is_empty() {
                node.children
                    .push(Node::new("connects").with_children(connects));
            }
        }
        let technologies = technologies(record);
        node.with_child(
            Node::new("technologies").with_children(technologies.iter().map(Technology::node)),
        )
    }
}

/// The name of a device. One without a name has two apostrophes instead.
pub(super) fn device_name<'r>(record: &'r Record<'_>) -> &'r str {
    match record.text(19) {
        "''" => "",
        name => name,
    }
}

/// A technology of a device.
pub(super) struct Technology {
    pub name: String,
    /// Names and values.
    attributes: Vec<(String, String)>,
}

/// The name of a library, which each of its lists has.
pub(super) fn name_of<'r>(record: &'r Record<'_>) -> &'r str {
    let sections = [0, 1, 2].into_iter().flat_map(|i| record.group(i));
    let name = sections.map(|s| s.text(16)).find(|n| !n.is_empty());
    name.unwrap_or_default()
}

/// The technologies of a device. Their names follow each other, and the last letter of each has its highest bit set. A
/// name without letters is a byte with this bit alone.
///
/// With attributes it is another list: 0x01 before the name of each attribute, 0x04 before the technology, and 0x02
/// before each of its values.
pub(super) fn technologies(device: &Record<'_>) -> Vec<Technology> {
    let text = device.text(TECHNOLOGIES);
    if let Some((names, technologies)) = text.split_once('\u{4}') {
        let names: Vec<_> = names.split('\u{1}').skip(1).collect();
        let technologies = technologies.split('\u{4}').take(MOST_TECHNOLOGIES);
        return technologies.map(|t| with_values(t, &names)).collect();
    }
    let mut names = Vec::new();
    let mut name = String::new();
    for letter in text.chars() {
        name.extend(without_mark(letter));
        if u32::from(letter) & 0x80 != 0 {
            names.push(std::mem::take(&mut name));
        }
        if names.len() >= MOST_TECHNOLOGIES {
            break;
        }
    }
    if names.is_empty() {
        names.push(name);
    }
    let technology = |name| Technology {
        name,
        attributes: Vec::new(),
    };
    names.into_iter().map(technology).collect()
}

fn with_values(text: &str, names: &[&str]) -> Technology {
    let mut parts = text.split('\u{2}');
    let name = parts.next().unwrap_or_default();
    let values = names.iter().zip(parts);
    Technology {
        name: name.chars().filter_map(without_mark).collect(),
        attributes: values
            .map(|(name, value)| (letters(name), letters(value)))
            .collect(),
    }
}

/// A text of the list, whose bytes were kept as they are.
fn letters(text: &str) -> String {
    let bytes = text.chars().map(|c| u8::try_from(c).unwrap_or(b'?'));
    crate::text::decode(&bytes.collect::<Vec<u8>>())
}

fn without_mark(letter: char) -> Option<char> {
    char::from_u32(u32::from(letter) & 0x7F).filter(|c| *c != '\0')
}

impl Technology {
    fn node(&self) -> Node {
        let attribute = |(name, value): &(String, String)| {
            let node = Node::new("attribute").with("name", name);
            node.with("value", value).with("constant", "no")
        };
        Node::new("technology")
            .with("name", &self.name)
            .with_children(self.attributes.iter().map(attribute))
    }
}

/// Which pad has which pin: an entry for each pad and SMD, with the number of the gate above that of the pin.
fn connections(bytes: &[u8], layout: u8, package: &Record<'_>, gates: &[Gate<'_>]) -> Vec<Node> {
    let pin_bits = u32::from(layout & 15);
    let entries: Vec<u16> = if layout & 0x80 == 0 {
        let words = bytes.as_chunks::<2>().0;
        words.iter().map(|w| u16::from_le_bytes(*w)).collect()
    } else {
        bytes.iter().map(|b| u16::from(*b)).collect()
    };
    let is_pad = |r: &&Record<'_>| matches!(r.kind, Some(Kind::Pad | Kind::Smd));
    let pads = package.group(0).iter().filter(is_pad);
    let mut joined: BTreeMap<(usize, usize), Vec<&str>> = BTreeMap::new();
    for (pad, entry) in pads.zip(entries) {
        let gate = usize::from(entry.checked_shr(pin_bits).unwrap_or_default());
        let pin = usize::from(entry) & ((1 << pin_bits) - 1);
        if item(gates, gate).is_some_and(|g| item(&g.pins, pin).is_some()) {
            joined.entry((gate, pin)).or_default().push(pad_name(pad));
        }
    }
    let connect = |((gate, pin), pads): ((usize, usize), Vec<&str>)| {
        let gate = item(gates, gate)?;
        Some(
            Node::new("connect")
                .with("gate", gate.name)
                .with("pin", item(&gate.pins, pin)?)
                .with("pad", pads.join(" ")),
        )
    };
    joined.into_iter().filter_map(connect).collect()
}
