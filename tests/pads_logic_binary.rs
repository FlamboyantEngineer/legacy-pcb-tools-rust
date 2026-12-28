//! Builds a small binary PADS Logic file, record by record, and reads it as a user of the library does. The design is
//! the second sheet of the text sample.

use ecad_model::Design;
use ecad_model::schematic::Sheet;
use legacy_pcb_tools::{Error, FileKind, identify, read_any};

/// A place in mils.
type Place = (i32, i32);
/// Kind, width and corners.
type Piece = (u8, u8, &'static [Place]);
/// The net, the two ends and the corners.
type Connection = (u32, u16, u16, &'static [Place]);

/// A record of a fixed length whose fields are set by their places.
#[derive(Clone)]
struct Record(Vec<u8>);

impl Record {
    fn new(len: usize) -> Self {
        Self(vec![0; len])
    }

    fn bytes(mut self, at: usize, bytes: &[u8]) -> Self {
        self.0[at..at + bytes.len()].copy_from_slice(bytes);
        self
    }

    fn byte(self, at: usize, value: u8) -> Self {
        self.bytes(at, &[value])
    }

    fn half(self, at: usize, value: u16) -> Self {
        self.bytes(at, &value.to_le_bytes())
    }

    fn word(self, at: usize, value: u32) -> Self {
        self.bytes(at, &value.to_le_bytes())
    }

    /// No other record.
    fn none(self, at: usize) -> Self {
        self.word(at, u32::MAX)
    }

    fn text(self, at: usize, text: &str) -> Self {
        self.bytes(at, text.as_bytes())
    }

    /// Two lengths in mils.
    fn offset(self, at: usize, (x, y): Place) -> Self {
        let halved = |value: i32| ((value / 2) as i16).to_le_bytes();
        self.bytes(at, &halved(x)).bytes(at + 2, &halved(y))
    }

    /// A place on the sheet.
    fn place(self, at: usize, (x, y): Place) -> Self {
        self.offset(at, (x - 32000, y - 32000))
    }
}

/// The tables of one level by their numbers, and how many records each has.
struct Tables(Vec<(usize, Vec<u8>)>);

impl Tables {
    fn new(count: usize) -> Self {
        Self(vec![(0, Vec::new()); count])
    }

    fn records(&mut self, table: usize, records: Vec<Record>) {
        let (count, bytes) = &mut self.0[table];
        *count += records.len();
        bytes.extend(records.into_iter().flat_map(|record| record.0));
    }

    /// Descriptors, a mark and the tables. The number of bytes stands behind the number of records.
    fn write(&self, file: &mut Vec<u8>, count_at: usize, mark: &[u8]) {
        for (count, bytes) in &self.0 {
            let record = Record::new(28).word(count_at, *count as u32);
            file.extend(record.word(count_at + 4, bytes.len() as u32).0);
        }
        file.extend(mark);
        for (_, bytes) in &self.0 {
            file.extend(bytes);
        }
    }
}

const NETS: [&str; 6] = ["CLK", "OUT", "D0", "D1", "GND", "D[0:1]"];
const REFERENCE: u16 = 0x2000;
const BUS: u16 = 0x4000;

fn design_tables() -> Tables {
    let mut tables = Tables::new(20);
    let strings = "D0\0D1\0Field\nTitle\u{1}Blinker\0Field\nRevision\u{1}B\0";
    tables.records(1, vec![Record::new(strings.len()).text(0, strings)]);
    tables.records(3, vec![Record::new(48).half(8, 1).text(14, "OUTPUT")]);
    let settings = Record::new(200)
        .half(16, 25)
        .half(56, 30)
        .half(72, 90)
        .word(80, 5)
        .text(100, "blinker.sch");
    tables.records(5, vec![settings]);
    let net = |name: &&str| {
        let members = u16::from(name.ends_with(']')) * 2;
        Record::new(88).half(18, members).text(24, name)
    };
    tables.records(8, NETS.iter().map(net).collect());
    tables.records(19, vec![Record::new(36).text(4, "Arial")]);
    tables
}

/// A decal: its name, what it hides, its pieces and its terminals.
struct Decal {
    name: &'static str,
    hidden: u8,
    /// The first corner of the NAND outline starts an arc.
    pieces: &'static [Piece],
    /// Place, sides in bits 0 (turned) and 1 (mirrored), and the number of the pin decal.
    terminals: &'static [(Place, u16, u16)],
}

const OPEN: u8 = 0;
const CLOSED: u8 = 1;
const CIRCLE: u8 = 2;
const NAND: usize = 3;

const DECALS: [Decal; 6] = [
    Decal {
        name: "LEAD",
        hidden: 0,
        pieces: &[(OPEN, 10, &[(0, 0), (100, 0)])],
        terminals: &[],
    },
    Decal {
        name: "LEADB",
        hidden: 0,
        pieces: &[
            (OPEN, 10, &[(0, 0), (50, 0)]),
            (CIRCLE, 10, &[(50, 0), (100, 0)]),
        ],
        terminals: &[],
    },
    Decal {
        name: "RES-H",
        hidden: 24,
        pieces: &[(
            CLOSED,
            10,
            &[(100, 40), (300, 40), (300, -40), (100, -40), (100, 40)],
        )],
        terminals: &[((0, 0), 0, 0), ((400, 0), 2, 0)],
    },
    Decal {
        name: "NAND",
        hidden: 0,
        pieces: &[(
            CLOSED,
            10,
            &[
                (300, -200),
                (300, 200),
                (100, 200),
                (100, -200),
                (300, -200),
            ],
        )],
        terminals: &[((0, 100), 0, 0), ((0, -100), 0, 1), ((600, 0), 2, 0)],
    },
    Decal {
        name: "GND",
        hidden: 0,
        pieces: &[
            (OPEN, 10, &[(0, 0), (0, -100)]),
            (OPEN, 20, &[(-80, -100), (80, -100)]),
        ],
        terminals: &[],
    },
    Decal {
        name: "FLAG",
        hidden: 0,
        pieces: &[(
            CLOSED,
            10,
            &[(0, 0), (50, 40), (200, 40), (200, -40), (50, -40), (0, 0)],
        )],
        terminals: &[],
    },
];

fn add_decals(tables: &mut Tables) {
    let and = Record::new(32)
        .offset(12, (250, 0))
        .byte(18, 12)
        .half(22, 100)
        .none(24)
        .byte(30, 10);
    tables.records(0, vec![and]);
    tables.records(1, vec![Record::new(2).text(0, "&")]);
    let arc = Record::new(14)
        .half(2, 1800)
        .offset(6, (100, -200))
        .offset(10, (500, 200));
    tables.records(5, vec![arc]);
    for (index, decal) in DECALS.iter().enumerate() {
        let [pieces, corners, terminals] = [3, 4, 7].map(|table| tables.0[table].0 as u32);
        let has_text = u16::from(index == NAND);
        let drawing = Record::new(80)
            .text(0, decal.name)
            .byte(41, 1)
            .half(42, decal.pieces.len() as u16)
            .word(48, pieces)
            .word(52, corners)
            .word(56, 0)
            .half(64, has_text)
            .half(66, if has_text == 1 { 0 } else { u16::MAX });
        tables.records(2, vec![drawing]);
        for (kind, width, corners) in decal.pieces {
            let piece = Record::new(6).byte(0, *kind).byte(1, 255).byte(4, *width);
            tables.records(3, vec![piece.half(2, corners.len() as u16)]);
            let corner = |(at, place): (usize, &Place)| {
                let arc = if (index, at) == (NAND, 0) {
                    0
                } else {
                    u16::MAX
                };
                Record::new(6).offset(0, *place).half(4, arc)
            };
            tables.records(4, corners.iter().enumerate().map(corner).collect());
        }
        let terminal = |&(place, side, pin_decal): &(Place, u16, u16)| {
            // The number is justified to the right, the name to the middle.
            Record::new(26)
                .half(0, pin_decal)
                .offset(2, place)
                .offset(6, (60, 20))
                .offset(10, (120, 0))
                .half(22, side | 2 << 12)
                .half(24, 4 << 4)
        };
        tables.records(7, decal.terminals.iter().map(terminal).collect());
        let record = Record::new(108)
            .text(0, decal.name)
            .byte(41, decal.hidden)
            .byte(42, decal.terminals.len() as u8)
            .half(44, terminals as u16)
            .word(48, index as u32)
            .none(52);
        tables.records(6, vec![record]);
    }
}

/// A part type: its name, its family, and its gates with their decal and their pins `number swap type name`.
type PartType = (
    &'static str,
    &'static str,
    &'static [(u16, u16, &'static [(&'static str, u8, u8, &'static str)])],
);

const PART_TYPES: [PartType; 4] = [
    ("$OSR_SYMS", "UND", &[(5, 0, &[("", 0, b'S', "")])]),
    ("$GND_SYMS", "UND", &[(4, 0, &[("", 0, b'G', "")])]),
    (
        "RESISTOR",
        "RES",
        &[(2, 0, &[("1", 1, b'Z', ""), ("2", 1, b'Z', "")])],
    ),
    (
        "74HC00",
        "CMO",
        &[
            (
                3,
                1,
                &[
                    ("1", 1, b'L', "A"),
                    ("2", 1, b'L', "\\EN\\"),
                    ("3", 0, b'S', "Y"),
                ],
            ),
            (
                3,
                1,
                &[
                    ("4", 1, b'L', "A"),
                    ("5", 1, b'L', "\\EN\\"),
                    ("6", 0, b'S', "Y"),
                ],
            ),
        ],
    ),
];

fn add_part_types(tables: &mut Tables) {
    for (name, family, gates) in PART_TYPES {
        let [first_gate, first_pin] = [9, 10].map(|table| tables.0[table].0 as u32);
        let names = tables.0[13].1.len() as u32;
        for (decal, swap, pins) in gates {
            let gate = Record::new(12).half(0, *decal).none(2).half(6, u16::MAX);
            tables.records(9, vec![gate.half(8, pins.len() as u16).half(10, *swap)]);
            for (number, swap, kind, name) in *pins {
                let at = tables.0[13].1.len() as u32 - names;
                let pin = Record::new(24).text(4, number).byte(20, *swap);
                let pin = pin.byte(21, *kind);
                if name.is_empty() {
                    tables.records(10, vec![pin.none(0)]);
                } else {
                    tables.records(10, vec![pin.word(0, at)]);
                    tables.records(13, vec![Record::new(name.len() + 1).text(0, name)]);
                }
            }
        }
        let record = Record::new(76)
            .text(0, name)
            .word(44, first_gate)
            .word(48, first_pin)
            .word(60, names)
            .half(68, gates.len() as u16)
            .text(72, family);
        tables.records(8, vec![record]);
    }
}

fn add_parts(tables: &mut Tables) {
    let part = |reference: &str, part_type: u16, decal: u16, at: Place| {
        Record::new(136)
            .none(28)
            .place(32, at)
            .half(66, part_type)
            .half(68, decal)
            .bytes(80, &[100, 0, 100, 0, 100, 0, 100, 0, 10, 10, 10, 10])
            .text(94, reference)
    };
    let gate = part("U1-B", 3, 3, (4000, 5000)).half(74, 1);
    let gate = gate.offset(40, (300, 220)).byte(46, 4);
    let resistor = |reference, at| {
        let part = part(reference, 2, 2, at).byte(135, 26);
        let part = part.offset(40, (200, 60)).byte(46, 4);
        part.offset(48, (200, 160)).byte(54, 4)
    };
    let parts = vec![
        gate.offset(48, (300, -220)).byte(54, 6),
        resistor("R2", (5000, 5000)).half(36, 900),
        resistor("R3", (6000, 5000)).half(38, 1),
    ];
    tables.records(14, parts);
}

fn add_nets(tables: &mut Tables) {
    let bus = Record::new(44).word(4, 0).word(8, 5);
    tables.records(17, vec![bus]);
    let reference = |link: u16, connection: u16, at, variant| {
        let record = Record::new(32).half(4, link).half(8, connection);
        record.place(22, at).byte(30, variant)
    };
    // The entries of a bus are a chain whose first link is the bus.
    let references = vec![
        reference(0, 0, (3000, 5100), 0).half(28, 1),
        reference(!BUS, 3, (7000, 5000), 255),
        reference(REFERENCE | 1, 4, (7000, 5400), 255),
        reference(0, 5, (3700, 4500), 0).half(6, 1),
    ];
    tables.records(19, references);
    let corners = |places: &[Place]| {
        let corner = |place: &Place| Record::new(8).place(4, *place);
        places.iter().map(corner).collect::<Vec<_>>()
    };
    tables.records(21, corners(&[(7000, 4000), (7000, 6000)]));
    let connections: [Connection; 6] = [
        (0, REFERENCE, 0, &[(3000, 5100), (4000, 5100)]),
        (1, 0, 1, &[(4600, 5000), (5000, 5000)]),
        (1, 1, 2, &[(5000, 5000), (5600, 5000)]),
        (2, 2, REFERENCE | 1, &[(6000, 5000), (7000, 5000)]),
        (3, 1, REFERENCE | 2, &[(5000, 5400), (7000, 5400)]),
        (
            4,
            0,
            REFERENCE | 3,
            &[(4000, 4900), (3700, 4900), (3700, 4500)],
        ),
    ];
    for (net, from, to, places) in connections {
        let start = tables.0[21].0 as u32;
        let connection = Record::new(40).word(4, start).word(8, net);
        tables.records(20, vec![connection.half(12, from).half(14, to)]);
        tables.records(21, corners(places));
    }
    let name = Record::new(48).half(2, 100).word(16, 5);
    let name = name.offset(20, (0, 2050)).byte(26, 4).half(38, BUS);
    tables.records(22, vec![name]);
}

/// The file. `objects` is what follows the tables.
fn file(version: u8, objects: &[u8]) -> Vec<u8> {
    file_with(version, objects, |_| {})
}

/// The file with more in the tables of its sheet.
fn file_with(version: u8, objects: &[u8], more: impl Fn(&mut Tables)) -> Vec<u8> {
    let mut file = vec![0; 32];
    file[..4].copy_from_slice(&[0x00, 0xFE, version, 0x00]);
    design_tables().write(&mut file, 8, &0x24_u32.to_le_bytes());
    for word in [20_u32, 5, 20, 1, 0] {
        file.extend(word.to_le_bytes());
    }
    let mut sheet = Tables::new(24);
    add_decals(&mut sheet);
    add_part_types(&mut sheet);
    add_parts(&mut sheet);
    add_nets(&mut sheet);
    more(&mut sheet);
    sheet.write(&mut file, 12, &[]);
    file.extend(objects);
    file
}

fn read(bytes: &[u8]) -> Design {
    read_any("blinker.sch", bytes).unwrap()
}

fn sheet(design: &Design, index: usize) -> &Sheet {
    &design.schematic.as_ref().unwrap().sheets[index]
}

#[test]
fn the_binary_file_gives_the_sheet_of_the_text_file() {
    // LG-PSCH-7.1
    let bytes = file(13, &[0; 4]);
    assert_eq!(identify("blinker.sch", &bytes), Some(FileKind::PadsLogic));
    let binary = read(&bytes);
    assert_eq!(binary.diagnostics, []);
    let text = include_bytes!("samples/pads-logic/blinker.txt");
    let text = read_any("blinker.txt", text).unwrap();
    let (found, wanted) = (sheet(&binary, 0), sheet(&text, 1));
    assert_eq!(found.symbols.len(), wanted.symbols.len());
    for (found, wanted) in found.symbols.iter().zip(&wanted.symbols) {
        assert_eq!(found, wanted, "{}", wanted.designator);
    }
    assert_eq!(found.wires, wanted.wires);
    assert_eq!(found.buses, wanted.buses);
    assert_eq!(found.bus_aliases, wanted.bus_aliases);
    assert_eq!(found.labels, wanted.labels);
    assert_eq!(found.texts, wanted.texts);
    assert_eq!((&found.name, found.paper), (&wanted.name, wanted.paper));
    let title = |sheet: &Sheet| sheet.title_block.get("title").cloned();
    assert_eq!(title(found), title(wanted));
    assert_eq!(binary.source.version.as_deref(), Some("13"));
}

#[test]
fn other_versions_are_refused() {
    // LG-PSCH-1.2
    let error = read_any("old.sch", &file(12, &[0; 4])).unwrap_err();
    assert!(matches!(error, Error::UnsupportedVersion(_)), "{error:?}");
    let bytes = file(13, &[]);
    let error = read_any("cut.sch", &bytes[..bytes.len() / 2]).unwrap_err();
    assert!(matches!(error, Error::Damaged(_)), "{error:?}");
}

#[test]
fn a_damaged_object_is_told() {
    // LG-PSCH-2.5
    let design = read(&file(13, &[1, 0, 0, 0, 9, 9, 9]));
    assert_eq!(design.diagnostics[0].code, "pads.sch.object");
    assert_eq!(sheet(&design, 0).symbols.len(), 3);
}

#[test]
fn damaged_binary_files_do_not_panic() {
    // LG-PSCH-1.5
    let bytes = file(13, &[1, 0, 0, 0]);
    for end in (0..bytes.len()).step_by(17) {
        let cut = read_any("cut.sch", &bytes[..end]);
        assert!(cut.is_err(), "{end}");
    }
    let pins = |design: &Design| -> usize {
        let symbols = design.schematic.iter().flat_map(|s| &s.sheets);
        let symbols = symbols.flat_map(|sheet| &sheet.symbols);
        symbols.map(|symbol| symbol.pins.len()).sum()
    };
    for at in 32..bytes.len() {
        let mut bytes = bytes.clone();
        bytes[at] ^= 0xFF;
        if let Ok(design) = read_any("hit.sch", &bytes) {
            assert!(pins(&design) < 1000, "{at}");
        }
    }
}

#[test]
fn texts_that_many_drawings_share_have_a_limit() {
    // LG-PSCH-1.5
    let bytes = file_with(13, &[0; 4], |sheet| {
        let first = sheet.0[0].0 as u16;
        let text = |at: u16| {
            let next = if at == 0 { u16::MAX } else { first + at - 1 };
            Record::new(32)
                .half(22, 100)
                .byte(30, 10)
                .half(24, next)
                .none(26)
        };
        sheet.records(0, (0..2_000).map(text).collect());
        let drawing = Record::new(80).none(48).none(52).half(64, 2_000);
        let drawings = (0..200).map(|_| drawing.clone().half(66, first + 1_999));
        sheet.records(2, drawings.collect());
    });
    let design = read(&bytes);
    let [note] = design.diagnostics.as_slice() else {
        panic!("{:?}", design.diagnostics);
    };
    assert_eq!(note.code, "pads.sch.too-large");
    let texts = sheet(&design, 0).texts.len();
    assert!((200_000..=250_000).contains(&texts), "{texts}");
}
