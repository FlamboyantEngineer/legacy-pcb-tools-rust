//! Parts and nets of a sheet.

use std::collections::BTreeSet;

use ecad_model::geometry::Point;

use super::super::data::{
    Bus, Label, NetName, Part, PartKind, Reference, ReferenceKind, Sheet, Signal, TextPlace, Wire,
};
use super::super::map;
use super::Shared;
use super::pools::{Pool, Record, SheetPools};
use super::symbols::{Library, spot};

/// Tables of a sheet with parts and nets.
mod pool {
    pub const PARTS: usize = 14;
    pub const PLACED_PINS: usize = 15;
    pub const LABELS: usize = 16;
    pub const BUSES: usize = 17;
    pub const DOTS: usize = 18;
    pub const REFERENCES: usize = 19;
    pub const CONNECTIONS: usize = 20;
    pub const CORNERS: usize = 21;
    pub const NET_NAMES: usize = 22;
}

const PART_LEN: usize = 136;
const PLACED_PIN_LEN: usize = 12;
const LABEL_LEN: usize = 24;
const BUS_LEN: usize = 44;
const DOT_LEN: usize = 12;
const REFERENCE_LEN: usize = 32;
const CONNECTION_LEN: usize = 40;
const CORNER_LEN: usize = 8;
const NET_NAME_LEN: usize = 48;

/// The variant of a wire end without a symbol, and of a bus entry.
const WIRE_END: u8 = 254;
const BUS_ENTRY: u8 = 255;

/// What a number with a class in its upper four bits refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Handle {
    Part(usize),
    Reference(usize),
    Dot(usize),
    Bus(usize),
}

impl Handle {
    fn new(word: u16) -> Self {
        let index = usize::from(word & 0x0FFF);
        match word >> 12 {
            2 => Self::Reference(index),
            3 => Self::Dot(index),
            4 => Self::Bus(index),
            _ => Self::Part(usize::from(word)),
        }
    }
}

/// Fills in all but the decals and part types.
pub(super) fn fill(
    sheet: &mut Sheet,
    tables: &SheetPools<'_>,
    design: &Shared<'_>,
    library: &Library,
) {
    sheet.texts.clone_from(&library.texts);
    sheet.drawings.clone_from(&library.drawings);
    let reader = Reader {
        tables,
        design,
        library,
        starts: starts(tables),
    };
    sheet.parts = reader.parts();
    let buses = tables.pool(pool::BUSES).records(BUS_LEN).enumerate();
    sheet.buses = buses.map(|(i, record)| reader.bus(i, record)).collect();
    sheet.references = reader.references();
    let dots = tables.pool(pool::DOTS).records(DOT_LEN).enumerate();
    let dots = dots.map(|(index, record)| (format!("@@@D{index}"), record.place(4)));
    sheet.dots = dots.collect();
    sheet.signals = reader.signals(&sheet.parts);
    let names = tables.pool(pool::NET_NAMES).records(NET_NAME_LEN);
    let names = names.filter_map(|record| reader.net_name(record, &sheet.parts));
    sheet.net_names = names.collect();
}

/// Where the corners of each bus and each connection start. They share one table and only the start is stored.
fn starts(tables: &SheetPools<'_>) -> BTreeSet<usize> {
    let buses = tables.pool(pool::BUSES).records(BUS_LEN);
    let connections = tables.pool(pool::CONNECTIONS).records(CONNECTION_LEN);
    let end = tables.pool(pool::CORNERS).count(CORNER_LEN);
    let starts = buses
        .chain(connections)
        .filter_map(|record| record.index(4));
    starts.chain([end]).collect()
}

struct Reader<'a, 'b> {
    tables: &'b SheetPools<'a>,
    design: &'b Shared<'a>,
    library: &'b Library,
    starts: BTreeSet<usize>,
}

impl<'a> Reader<'a, '_> {
    fn pool(&self, id: usize) -> Pool<'a> {
        self.tables.pool(id)
    }

    fn parts(&self) -> Vec<Part> {
        let records = self.pool(pool::PARTS).records(PART_LEN);
        let mut labels = 0;
        let mut parts = Vec::new();
        for record in records {
            let count = usize::from(record.u16(78));
            parts.push(self.part(record, labels, count));
            labels = labels.saturating_add(count);
        }
        parts
    }

    fn part(&self, record: Record<'_>, first_label: usize, label_count: usize) -> Part {
        let attributes = record.index(28).map(|group| self.design.attributes(group));
        let attributes = attributes.unwrap_or_default();
        let design = self.design;
        let mut labels = vec![
            design.label(record, "REF-DES", 40, [80, 88, 0]),
            design.label(record, "PART-TYPE", 48, [82, 89, 2]),
        ];
        let more = self
            .pool(pool::LABELS)
            .slice(first_label, label_count, LABEL_LEN);
        labels.extend(more.map(|record| self.label(record, &attributes)));
        let index = usize::from(record.u16(66));
        let part_type = self.library.part_types.get(index);
        let pins = self.pool(pool::PLACED_PINS).slice(
            record.u32(20) as usize,
            usize::from(record.u16(76)),
            PLACED_PIN_LEN,
        );
        Part {
            reference: record.text(94, 40),
            type_name: part_type.map(|t| t.name.clone()).unwrap_or_default(),
            at: record.place(32),
            rotation: record.angle(36),
            mirror: (record.u16(38) & 3) as u8,
            labels,
            attributes: attributes.into_iter().flatten().collect(),
            number_look: design.pin_text(record, [84, 90, 4]),
            name_look: design.pin_text(record, [86, 91, 6]),
            numbers: pins
                .map(|pin| {
                    let look = pin.u16(10);
                    (
                        usize::from(pin.u16(4)),
                        spot(pin.offset(6), look, look >> 4),
                    )
                })
                .collect(),
            alternate: self.alternate(index, usize::from(record.u16(74)), record.short_index(68)),
            hidden: u32::from(record.u8(135)),
        }
    }

    /// Which of the decals of its gate a part shows.
    fn alternate(&self, part_type: usize, gate: usize, decal: Option<usize>) -> usize {
        let Some(gates) = self.library.gate_decals.get(part_type) else {
            return 0;
        };
        let kind = self.library.part_types.get(part_type).map(|t| t.kind);
        let found = if kind == Some(PartKind::Connector) {
            let variants = gates.iter().skip(1);
            variants
                .map(|gate| gate.first().copied().flatten())
                .position(|d| d == decal)
        } else {
            gates
                .get(gate)
                .and_then(|decals| decals.iter().position(|d| *d == decal))
        };
        found.unwrap_or(0)
    }

    fn label(&self, record: Record<'_>, attributes: &[Option<(String, String)>]) -> Label {
        let attribute = record
            .short_index(16)
            .and_then(|index| attributes.get(index));
        let name = attribute.and_then(Option::as_ref).map(|(name, _)| name);
        Label {
            place: TextPlace {
                at: record.offset(8),
                upright: record.upright(12),
                justification: record.u8(14),
                height: record.length(18),
                width: record.short_length(20),
                font: self.design.font(record.i16(0)),
            },
            name: name.cloned().unwrap_or_else(|| "*".to_owned()),
            hidden: record.u8(21) & 8 != 0,
        }
    }

    /// The corners from a start to the next start.
    fn corners(&self, start: Option<usize>) -> Vec<Point> {
        let Some(start) = start else {
            return Vec::new();
        };
        let mut after = self.starts.range(start.saturating_add(1)..);
        let count = after.next().map_or(0, |end| end - start);
        let corners = self.pool(pool::CORNERS).slice(start, count, CORNER_LEN);
        corners.map(|record| record.place(4)).collect()
    }

    fn bus(&self, index: usize, record: Record<'_>) -> Bus {
        Bus {
            id: format!("@@@B{index}"),
            net: self.design.net_name(record.u32(8) as usize),
            corners: self.corners(record.index(4)),
        }
    }

    fn references(&self) -> Vec<Reference> {
        let records: Vec<Record<'_>> = self.pool(pool::REFERENCES).records(REFERENCE_LEN).collect();
        let reference = |(index, record): (usize, &Record<'_>)| {
            let connection = record.short_index(8);
            let connection = connection
                .and_then(|index| self.pool(pool::CONNECTIONS).get(index, CONNECTION_LEN));
            let net = connection.map(|c| self.design.net_name(c.u32(8) as usize));
            let bus = (record.u8(30) == BUS_ENTRY).then(|| bus_of(&records, *record));
            let kind = match record.u8(30) {
                WIRE_END => ReferenceKind::End,
                BUS_ENTRY => ReferenceKind::BusEntry,
                variant => {
                    let part_type = self.library.part_types.get(usize::from(record.u16(6)));
                    let name = part_type.map(|t| t.name.clone()).unwrap_or_default();
                    ReferenceKind::Symbol(name, usize::from(variant))
                }
            };
            Reference {
                id: format!("@@@O{index}"),
                net: net.unwrap_or_default(),
                kind,
                bus: bus.flatten(),
                at: record.place(22),
                rotation: record.angle(26),
                mirror: (record.u16(28) & 3) as u8,
            }
        };
        records.iter().enumerate().map(reference).collect()
    }

    /// The nets with a connection or a bus on this sheet, in the order of the design.
    fn signals(&self, parts: &[Part]) -> Vec<Signal> {
        let mut signals = std::collections::BTreeMap::<usize, Signal>::new();
        let new = |net: usize| Signal {
            name: self.design.net_name(net),
            members: self.design.members(net),
            wires: Vec::new(),
        };
        for bus in self.pool(pool::BUSES).records(BUS_LEN) {
            let net = bus.u32(8) as usize;
            signals.entry(net).or_insert_with(|| new(net));
        }
        for record in self.pool(pool::CONNECTIONS).records(CONNECTION_LEN) {
            let net = record.u32(8) as usize;
            let mut corners = self.corners(record.index(4));
            // A pin on another item has a connection of one point, which the text file writes twice.
            if let &[only] = corners.as_slice() {
                corners.push(only);
            }
            let ends = [(12, corners.first()), (14, corners.last())];
            let [from, to] = ends.map(|(at, corner)| {
                end_name(
                    Handle::new(record.u16(at)),
                    corner.copied(),
                    parts,
                    self.library,
                )
            });
            let signal = signals.entry(net).or_insert_with(|| new(net));
            signal.wires.push(Wire { from, to, corners });
        }
        signals.into_values().collect()
    }

    fn net_name(&self, record: Record<'_>, parts: &[Part]) -> Option<NetName> {
        let owner = match Handle::new(record.u16(38)) {
            Handle::Reference(index) => format!("@@@O{index}"),
            Handle::Bus(index) => format!("@@@B{index}"),
            Handle::Dot(index) => format!("@@@D{index}"),
            Handle::Part(index) => {
                let part = parts.get(index)?;
                let pin = usize::from(record.u16(40));
                let (_, number) = pins_of(part, self.library).nth(pin)?;
                format!("{}.{number}", part.reference)
            }
        };
        Some(NetName {
            net: self.design.net_name(record.u32(16) as usize),
            owner,
            place: TextPlace {
                at: record.offset(20),
                upright: record.upright(24),
                justification: record.u8(26),
                height: record.length(2),
                width: 0,
                font: self.design.font(record.i16(0)),
            },
        })
    }
}

/// The bus of an entry. The entries of a bus are a chain, and the first of them refers to the bus: such a link is the
/// bitwise complement of a handle.
fn bus_of(records: &[Record<'_>], entry: Record<'_>) -> Option<String> {
    let mut link = entry.u16(4);
    for _ in 0..=records.len() {
        if let Handle::Bus(index) = Handle::new(!link) {
            return Some(format!("@@@B{index}"));
        }
        let Handle::Reference(index) = Handle::new(link) else {
            return None;
        };
        link = records.get(index)?.u16(4);
    }
    None
}

/// The places of the pins of a part with their numbers.
fn pins_of(part: &Part, library: &Library) -> impl Iterator<Item = (Point, String)> {
    let part_type = library.part_types.iter().find(|t| t.name == part.type_name);
    part_type
        .map(|part_type| map::pin_places(part, part_type, &library.decals))
        .into_iter()
        .flatten()
}

/// The name of the end of a wire, such as `U1-A.3` or `@@@O0`. The pin of a part is the one at the end.
fn end_name(handle: Handle, corner: Option<Point>, parts: &[Part], library: &Library) -> String {
    let index = match handle {
        Handle::Reference(index) => return format!("@@@O{index}"),
        Handle::Dot(index) => return format!("@@@D{index}"),
        Handle::Bus(index) => return format!("@@@B{index}"),
        Handle::Part(index) => index,
    };
    let Some(part) = parts.get(index) else {
        return String::new();
    };
    let mut pins = pins_of(part, library);
    let pin = pins.find(|(place, _)| corner.is_some_and(|end| map::meets(*place, end)));
    pin.map_or_else(
        || part.reference.clone(),
        |(_, number)| format!("{}.{number}", part.reference),
    )
}
