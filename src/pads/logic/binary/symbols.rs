//! Drawings, CAE decals and part types of a sheet.

use super::super::data::{
    Arc, Corner, Decal, Drawing, Gate, GatePin, Label, LabelSpot, PartKind, PartType, Piece,
    PieceKind, Terminal, TextItem, TextPlace, Variant, dash, special_kind,
};
use super::Shared;
use super::pools::{Pool, Record, SheetPools};
use ecad_model::geometry::Point;

/// Tables of a sheet with drawings, decals and part types.
mod pool {
    pub const TEXTS: usize = 0;
    pub const STRINGS: usize = 1;
    pub const DRAWINGS: usize = 2;
    pub const PIECES: usize = 3;
    pub const CORNERS: usize = 4;
    pub const ARCS: usize = 5;
    pub const DECALS: usize = 6;
    pub const TERMINALS: usize = 7;
    pub const PART_TYPES: usize = 8;
    pub const GATES: usize = 9;
    pub const PINS: usize = 10;
    pub const SIGNAL_PINS: usize = 11;
    pub const PIN_NAMES: usize = 13;
}

const TEXT_LEN: usize = 32;
const DRAWING_LEN: usize = 80;
const PIECE_LEN: usize = 6;
const CORNER_LEN: usize = 6;
const ARC_LEN: usize = 14;
const DECAL_LEN: usize = 108;
const TERMINAL_LEN: usize = 26;
const PART_TYPE_LEN: usize = 76;
const GATE_LEN: usize = 12;
const PIN_LEN: usize = 24;
const SIGNAL_PIN_LEN: usize = 64;

/// The class of a drawing that stands on the sheet itself. The others belong to decals.
const ON_SHEET: u8 = 0;
/// Most labels of one decal that are followed.
const MAX_LABELS: usize = 1024;

/// The decals and part types of a sheet, and its texts and drawings.
pub(super) struct Library {
    /// By number. Numbers without a decal have an empty one.
    pub decals: Vec<Decal>,
    pub part_types: Vec<PartType>,
    /// The decals of the gates of each part type, by number, to find which of them a part shows.
    pub gate_decals: Vec<Vec<Vec<Option<usize>>>>,
    pub drawings: Vec<Drawing>,
    pub texts: Vec<TextItem>,
}

impl Library {
    pub fn read(tables: &SheetPools<'_>, design: &Shared<'_>) -> Self {
        let reader = Reader { tables, design };
        let decals = tables.pool(pool::DECALS).records(DECAL_LEN);
        let mut decals: Vec<Decal> = decals.map(|record| reader.decal(record)).collect();
        let names: Vec<String> = decals.iter().map(|decal| decal.name.clone()).collect();
        let records = tables.pool(pool::DECALS).records(DECAL_LEN);
        for (decal, record) in decals.iter_mut().zip(records) {
            decal.terminals = reader.terminals(record, &names);
        }
        let types = tables.pool(pool::PART_TYPES).records(PART_TYPE_LEN);
        let (mut part_types, mut gate_decals) = (Vec::new(), Vec::new());
        for record in types {
            let gates = reader.gates(record);
            part_types.push(reader.part_type(record, &gates, &names));
            gate_decals.push(gates.iter().map(|gate| gate.decals.clone()).collect());
        }
        let drawings = tables.pool(pool::DRAWINGS).records(DRAWING_LEN);
        let drawings = drawings.filter(|record| record.u8(41) == ON_SHEET);
        Self {
            decals,
            part_types,
            gate_decals,
            drawings: drawings.map(|record| reader.drawing(record)).collect(),
            texts: reader.free_texts(),
        }
    }

    /// The decals without the numbers that have none.
    pub fn used_decals(&self) -> Vec<Decal> {
        let used = self.decals.iter().filter(|decal| !decal.name.is_empty());
        used.cloned().collect()
    }
}

/// A gate as stored: for a connector, a supply or an off-page symbol, the first ones are its variants.
struct GateRecord {
    decals: Vec<Option<usize>>,
    pins: Vec<GatePin>,
    swap: u16,
}

struct Reader<'a, 'b> {
    tables: &'b SheetPools<'a>,
    design: &'b Shared<'a>,
}

impl<'a> Reader<'a, '_> {
    fn pool(&self, id: usize) -> Pool<'a> {
        self.tables.pool(id)
    }

    fn text(&self, record: Record<'_>, on_sheet: bool) -> TextItem {
        TextItem {
            place: TextPlace {
                at: if on_sheet {
                    record.place(12)
                } else {
                    record.offset(12)
                },
                upright: record.upright(16),
                justification: record.u8(18),
                height: record.length(22),
                width: record.short_length(30),
                font: self.design.font(record.i16(0)),
            },
            text: self.pool(pool::STRINGS).string(record.u32(8) as usize),
            field: record.u8(31) & 1 != 0,
        }
    }

    /// Texts that belong to nothing: both their links go to themselves.
    fn free_texts(&self) -> Vec<TextItem> {
        let records = self.pool(pool::TEXTS).records(TEXT_LEN).enumerate();
        let free = records.filter(|(index, record)| {
            [24, 26].map(|at| record.short_index(at)) == [Some(*index); 2]
        });
        free.map(|(_, record)| self.text(record, true)).collect()
    }

    /// The texts of a drawing. The record has the last, and each has the one before it. The text file has them in this
    /// order too.
    fn drawing_texts(&self, record: Record<'_>) -> Vec<TextItem> {
        let count = usize::from(record.u16(64)).min(self.pool(pool::TEXTS).count(TEXT_LEN));
        let mut next = record.short_index(66);
        let mut texts = Vec::new();
        while let (true, Some(index)) = (texts.len() < count, next) {
            let Some(text) = self.pool(pool::TEXTS).linked(index, TEXT_LEN) else {
                break;
            };
            texts.push(self.text(text, false));
            next = text.short_index(24);
        }
        texts
    }

    fn drawing(&self, record: Record<'_>) -> Drawing {
        Drawing {
            name: record.text(0, 38),
            at: record.place(60),
            pieces: self.pieces(record),
            texts: self.drawing_texts(record),
        }
    }

    fn pieces(&self, record: Record<'_>) -> Vec<Piece> {
        let (Some(first), Some(mut corner)) = (record.index(48), record.index(52)) else {
            return Vec::new();
        };
        let count = usize::from(record.u16(42));
        let arcs = record.index(56).unwrap_or(0);
        let mut pieces = Vec::new();
        for piece in self.pool(pool::PIECES).slice(first, count, PIECE_LEN) {
            let count = usize::from(piece.u16(2));
            let corners = self.pool(pool::CORNERS).slice(corner, count, CORNER_LEN);
            corner = corner.saturating_add(count);
            pieces.push(Piece {
                kind: match piece.u8(0) {
                    1 => PieceKind::Closed,
                    2 => PieceKind::Circle,
                    4 => PieceKind::Filled,
                    _ => PieceKind::Open,
                },
                width: piece.short_length(4),
                dash: dash(i64::from(piece.u8(1))),
                corners: corners.map(|corner| self.corner(corner, arcs)).collect(),
            });
        }
        pieces
    }

    /// A corner. Its arc is counted from the first arc of the drawing.
    fn corner(&self, record: Record<'_>, arcs: usize) -> Corner {
        let arc = record.short_index(4).map(|arc| arcs.saturating_add(arc));
        let arc = arc.and_then(|arc| self.pool(pool::ARCS).get(arc, ARC_LEN));
        let arc = arc.map(|arc| {
            let (a, b) = (arc.offset(6), arc.offset(10));
            Arc {
                min: Point::new(a.x.min(b.x), a.y.min(b.y)),
                max: Point::new(a.x.max(b.x), a.y.max(b.y)),
                clockwise: arc.i16(2) < 0,
            }
        });
        Corner {
            at: record.offset(0),
            arc,
        }
    }

    /// A decal without its terminals, which name other decals.
    fn decal(&self, record: Record<'_>) -> Decal {
        let name = record.text(0, 40);
        if name.is_empty() {
            return Decal::default();
        }
        let design = self.design;
        let mut labels = vec![
            design.label(record, "REF-DES", 60, [88, 96, 100]),
            design.label(record, "PART-TYPE", 68, [90, 97, 102]),
        ];
        labels.extend(self.more_labels(record.index(52)));
        let drawing = record.index(48);
        let drawing = drawing.and_then(|index| self.pool(pool::DRAWINGS).get(index, DRAWING_LEN));
        Decal {
            name,
            labels,
            pieces: drawing.map(|d| self.pieces(d)).unwrap_or_default(),
            texts: drawing.map(|d| self.drawing_texts(d)).unwrap_or_default(),
            terminals: Vec::new(),
            number_look: design.pin_text(record, [92, 98, 104]),
            name_look: design.pin_text(record, [94, 99, 106]),
            hidden: u32::from(record.u8(41)),
        }
    }

    /// The labels of attributes. Each has the next.
    fn more_labels(&self, first: Option<usize>) -> Vec<Label> {
        let mut labels = Vec::new();
        let mut next = first;
        while let (true, Some(index)) = (labels.len() < MAX_LABELS, next) {
            let Some(record) = self.pool(pool::TEXTS).linked(index, TEXT_LEN) else {
                break;
            };
            let text = self.text(record, false);
            labels.push(Label {
                place: text.place,
                name: text.text,
                hidden: false,
            });
            next = record.short_index(26).filter(|next| *next > index);
        }
        labels
    }

    fn terminals(&self, decal: Record<'_>, names: &[String]) -> Vec<Terminal> {
        let (first, count) = (usize::from(decal.u16(44)), usize::from(decal.u8(42)));
        let records = self.pool(pool::TERMINALS).slice(first, count, TERMINAL_LEN);
        let terminal = |record: Record<'_>| {
            let (side, look) = (record.u16(22), record.u16(24));
            let name = record.short_index(0).and_then(|index| names.get(index));
            Terminal {
                at: record.offset(2),
                turned: side & 1 != 0,
                mirror: (side >> 1 & 3) as u8,
                number: spot(record.offset(6), side >> 8, side >> 12),
                name: spot(record.offset(10), look, look >> 4),
                pin_decal: name.cloned().unwrap_or_default(),
            }
        };
        records.map(terminal).collect()
    }

    fn gates(&self, part_type: Record<'_>) -> Vec<GateRecord> {
        let first = part_type.u32(44) as usize;
        let mut pin = part_type.u32(48) as usize;
        let count = usize::from(part_type.u16(68));
        let names = part_type.u32(60) as usize;
        let mut gates = Vec::new();
        for gate in self.pool(pool::GATES).slice(first, count, GATE_LEN) {
            let count = usize::from(gate.u16(8));
            let pins = self.pool(pool::PINS).slice(pin, count, PIN_LEN);
            pin = pin.saturating_add(count);
            gates.push(GateRecord {
                decals: [0, 2, 4, 6].map(|at| gate.short_index(at)).to_vec(),
                pins: pins.map(|pin| self.pin(pin, names)).collect(),
                swap: gate.u16(10),
            });
        }
        gates
    }

    fn pin(&self, record: Record<'_>, names: usize) -> GatePin {
        let name = record.index(0).map(|at| names.saturating_add(at));
        let name = name.map(|at| self.pool(pool::PIN_NAMES).string(at));
        GatePin {
            number: record.text(4, 16),
            swap: i64::from(record.u8(20)),
            kind: letter(record.u8(21)),
            name: name.unwrap_or_default(),
        }
    }

    fn part_type(&self, record: Record<'_>, gates: &[GateRecord], names: &[String]) -> PartType {
        let name = record.text(0, 44);
        let is_connector = gates.first().is_some_and(|gate| {
            gates.len() > 1 && !gate.pins.is_empty() && gate.decals.iter().all(Option::is_none)
        });
        let kind = special_kind(&name).unwrap_or(if is_connector {
            PartKind::Connector
        } else {
            PartKind::Part
        });
        let decals = |gate: &GateRecord| -> Vec<String> {
            let decals = gate.decals.iter().flatten();
            decals
                .filter_map(|index| names.get(*index))
                .cloned()
                .collect()
        };
        let mut part = PartType {
            name,
            family: record.text(72, 4),
            kind,
            ..PartType::default()
        };
        // Every gate has a letter of its type: that of its pin, or for a connector the number of its swap group.
        let variant = |gate: &GateRecord| Variant {
            decal: decals(gate).first().cloned().unwrap_or_default(),
            kind: match gate.pins.first() {
                Some(pin) => pin.kind,
                None => letter(gate.swap as u8),
            },
        };
        let whole = |gate: &GateRecord| Gate {
            decals: decals(gate),
            pins: gate.pins.clone(),
            swap: i64::from(gate.swap),
        };
        match kind {
            PartKind::Part => part.gates = gates.iter().map(whole).collect(),
            PartKind::Connector => {
                part.gates = gates.iter().take(1).map(whole).collect();
                part.variants = gates.iter().skip(1).map(variant).collect();
            }
            PartKind::Ground | PartKind::Power | PartKind::OffPage => {
                part.variants = gates.iter().map(variant).collect();
            }
        }
        if matches!(kind, PartKind::Part | PartKind::Connector) {
            let (first, count) = (record.u32(52) as usize, usize::from(record.u16(70)));
            let pins = self
                .pool(pool::SIGNAL_PINS)
                .slice(first, count, SIGNAL_PIN_LEN);
            let pins = pins.map(|pin| (pin.text(0, 16), pin.text(16, 48)));
            part.signal_pins = pins.collect();
        }
        part
    }
}

fn letter(byte: u8) -> char {
    let letter = char::from(byte);
    if letter.is_ascii_uppercase() {
        letter
    } else {
        'U'
    }
}

/// The place of a pin number or name: whether it runs upwards in bit 0 of `turned`, and its justification in the four
/// lowest bits of `code`, which name the sides in another order than all other texts.
pub(super) fn spot(at: Point, turned: u16, code: u16) -> LabelSpot {
    // Bit 0 is the centre, bit 1 right, bit 2 the middle and bit 3 the top.
    const LEVEL: [u8; 16] = [0, 4, 1, 5, 8, 12, 9, 13, 2, 6, 3, 7, 10, 14, 11, 15];
    const UPRIGHT: [u8; 16] = [0, 4, 2, 6, 8, 12, 10, 14, 1, 5, 3, 7, 9, 13, 11, 15];
    let upright = turned & 1 != 0;
    let codes = if upright { UPRIGHT } else { LEVEL };
    LabelSpot {
        at,
        upright,
        justification: codes.get(usize::from(code & 15)).copied().unwrap_or(0),
    }
}
