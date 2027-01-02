//! Binary boards of PADS Layout: one that is put together here, and a real one next to its export as text.

pub mod support;

use std::collections::BTreeMap;

use ecad_model::board::{Board, PadKind, PadShape, TextRole};
use ecad_model::geometry::{Point, Shape};
use ecad_model::layer::{Layer, LayerSpan, Side};
use legacy_pcb_tools::{Error, FileKind, identify, read_any};
use support::{Record as Row, codes, has_code, named_layer, read_with_byte};

const REAL: &[u8] = include_bytes!("samples/pads-layout/arcs.pcb");
const REAL_TEXT: &[u8] = include_bytes!("samples/pads-layout/arcs.asc");

const MM: i64 = 1_000_000;
/// One millimetre in the units of the file.
const UNIT: i32 = 1_500_000;
/// One degree in the units of the file.
const DEGREE: i32 = 1_800_000;
/// Where the user has the origin.
const ORIGIN: (i32, i32) = (100 * UNIT, 50 * UNIT);
/// The tables in the order in which they follow each other. Those that are written page by page are empty.
const ORDER: [usize; 47] = [
    2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27,
    28, 29, 49, 51, 50, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 67, 68, 69,
];

impl Row {
    fn ints(self, at: usize, values: &[i32]) -> Self {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.bytes(at, &bytes)
    }

    /// A place as the user sees it, which the file counts from another origin.
    fn place(self, at: usize, x: i32, y: i32) -> Self {
        self.ints(at, &[ORIGIN.0 + x * UNIT, ORIGIN.1 + y * UNIT])
    }
}

/// The tables of a file.
#[derive(Default)]
struct File(BTreeMap<usize, Vec<Row>>);

impl File {
    fn table(&mut self, number: usize, rows: Vec<Row>) {
        self.0.insert(number, rows);
    }

    fn bytes(&self, version: u16) -> Vec<u8> {
        const SLOTS: usize = 73;
        let mut file = vec![0_u8; 6 + SLOTS * 16];
        let mut set = |at: usize, value: usize| {
            let value = u32::try_from(value).expect("a small number");
            file[at..at + 4].copy_from_slice(&value.to_le_bytes());
        };
        for (number, rows) in &self.0 {
            set(6 + number * 16 + 4, rows.len());
            set(6 + number * 16 + 8, rows.iter().map(|r| r.0.len()).sum());
        }
        set(26, SLOTS);
        file[..2].copy_from_slice(&[0x00, 0xFF]);
        file[2..4].copy_from_slice(&version.to_le_bytes());
        for number in ORDER {
            if number == 69 {
                file.extend([0; 12]);
            }
            for row in self.0.get(&number).into_iter().flatten() {
                file.extend(&row.0);
            }
        }
        file
    }
}

fn words(values: &[i32]) -> Vec<Row> {
    values.iter().map(|v| Row::new(4).ints(0, &[*v])).collect()
}

/// The layers: two of copper, and the silkscreen that belongs to the first.
fn layers(file: &mut File) {
    // The type of a layer is the last word of the record before it.
    let layer = |name: &str, along_x: i32, next: i32| {
        Row::new(120)
            .bytes(0, name.as_bytes())
            .ints(32, &[along_x])
            .ints(116, &[next])
    };
    let front = layer("Front", 1, 1)
        .ints(36, &[3])
        .ints(52, &[UNIT, UNIT / 20]);
    let back = layer("Back", 0, 3).ints(56, &[UNIT / 20]);
    file.table(
        69,
        vec![layer("All", 0, 1), front, back, layer("Print", 0, 0)],
    );
    file.table(2, vec![Row::new(12)]);
    let setup = Row::new(60).ints(4, &[2]).ints(48, &[ORIGIN.0, ORIGIN.1]);
    file.table(3, vec![setup]);
}

/// Two decals: one with a rounded and a drilled pin, and one that is a via.
fn decals(file: &mut File) {
    let land = |size: i32, level: u8| Row::new(24).ints(0, &[size]).bytes(20, &[level, 2]);
    // A rounded rectangle on its side, a round plated land, a square with a slot that is not plated.
    let finger = Row::new(56)
        .ints(0, &[UNIT, 0, 2 * UNIT, 0, UNIT / 4, 90 * DEGREE, 0])
        .bytes(28, &[0xFE, 1, 2]);
    let via = Row::new(56)
        .ints(0, &[UNIT, UNIT / 2])
        .ints(24, &[2])
        .bytes(28, &[0xFE, 2, 2, 1, 2]);
    let slot = Row::new(56)
        .ints(0, &[2 * UNIT, UNIT])
        .ints(24, &[2])
        .bytes(28, &[0xFE, 3, 2])
        .ints(36, &[2 | 8])
        .ints(44, &[3 * UNIT / 2]);
    file.table(4, vec![finger, via, slot]);
    file.table(
        5,
        vec![land(0, 0xFF), land(0, 2), land(UNIT, 0xFF), land(UNIT, 2)],
    );
    let decal = |name: &str, pairs: [i32; 2], pins: [i32; 2], drawing: i32| {
        Row::new(92)
            .bytes(0, name.as_bytes())
            .ints(44, &pairs[..1])
            .ints(68, &[pins[0], pins[1], drawing, -1])
            .ints(88, &pairs[1..])
    };
    file.table(
        14,
        vec![
            decal("DUO", [0, 2], [0, 2], 1),
            decal("VIA", [2, 1], [2, 0], -1),
        ],
    );
    let pin = |x: i32, name: &str| {
        Row::new(36)
            .ints(0, &[x * UNIT, 0])
            .bytes(20, name.as_bytes())
    };
    file.table(15, vec![pin(-1, "A"), pin(1, "K")]);
    let pair = |terminal: i32, stack: i32| Row::new(8).ints(0, &[terminal, stack]);
    file.table(16, vec![pair(0, 0), pair(2, 2), pair(0, 1)]);
    let mut kind = Row::new(196).bytes(0, b"LED").ints(52, &[0]);
    for slot in 1..16 {
        kind = kind.ints(52 + 8 * slot, &[-1]);
    }
    file.table(17, vec![kind]);
}

/// The edge of the board with an arc, and the picture of the decal.
fn drawings(file: &mut File) {
    let drawing = |name: &str, kind: i32, first: [i32; 3]| {
        Row::new(100)
            .bytes(0, name.as_bytes())
            .ints(72, &[-1, first[0], first[1], first[2]])
            .ints(92, &[1, kind])
    };
    file.table(
        10,
        vec![
            drawing("EDGE", 1, [0, 0, 0]).place(44, 0, 0),
            drawing("DUO", 2, [1, 5, 1]),
        ],
    );
    let piece = |corners: i32, kind: u8, level: u8| {
        Row::new(16)
            .ints(0, &[UNIT / 10, corners])
            .bytes(8, &[kind, level])
    };
    file.table(11, vec![piece(5, 1, 0), piece(2, 0, 1)]);
    let corner = |x: i32, y: i32, arc: i32| Row::new(12).ints(0, &[x * UNIT, y * UNIT, arc]);
    file.table(
        12,
        vec![
            corner(0, 0, -1),
            corner(20, 0, 0),
            corner(20, 10, -1),
            corner(0, 10, -1),
            corner(0, 0, -1),
            corner(-2, 0, -1),
            corner(2, 0, -1),
        ],
    );
    // Half a circle around 20, 5.
    let arc = Row::new(20)
        .ints(0, &[15 * UNIT, 0, 25 * UNIT, 10 * UNIT])
        .bytes(16, &(-900_i16).to_le_bytes())
        .bytes(18, &1800_i16.to_le_bytes());
    file.table(13, vec![arc]);
}

fn parts(file: &mut File) {
    let part = |name: &str, x: i32, bottom: i32, label: i32| {
        Row::new(92)
            .bytes(0, name.as_bytes())
            .place(16, x, 5)
            .ints(24, &[90 * DEGREE, bottom])
            .ints(52, &[label])
    };
    file.table(22, vec![part("D1", 5, 0, 1), part("D2", 15, 1, -1)]);
    let text = |kind: u8, layer: u8| {
        Row::new(72)
            .ints(0, &[UNIT, UNIT / 10])
            .bytes(40, &[0xFE, 0xFF])
            .bytes(60, &[layer, 0, kind, 0x11])
    };
    file.table(
        8,
        vec![
            text(0, 3).place(8, 7, 8),
            text(0x22, 1).ints(44, &[-1, 0x1600_0000]),
        ],
    );
    file.table(9, b"REV A\0".iter().map(|b| Row(vec![*b])).collect());
}

/// One net from the first pin of one part over a via to that of the other.
fn routes(file: &mut File) {
    let net = |name: &str, edges: i32| {
        Row::new(80)
            .ints(16, &[edges, 0, 1, 0])
            .bytes(32, name.as_bytes())
    };
    file.table(23, vec![net("___Unassigned_Obstacles_", 0), net("GND", 1)]);
    file.table(
        24,
        vec![Row::new(52).ints(24, &[0, 1, 1, 1]).ints(48, &[-1])],
    );
    let junction = |x: i32, y: i32, kind: [u8; 2]| {
        Row::new(36)
            .place(0, x, y)
            .ints(8, &[NODES])
            .bytes(24, &[1, 0, 0, kind[0], 1, 0, 0, kind[1], 2])
    };
    file.table(
        60,
        vec![
            junction(5, 4, [0x0C, 0]),
            junction(10, 4, [0x0E, 0x17]),
            junction(10, 8, [0x0E, 0]),
        ],
    );
    // The junctions of the net, each without connections, then none of its connections.
    file.table(49, words(&[3, 0, 0, 1, 0, 2, 0, 0]));
    // Two nodes are tracks, one on each layer.
    file.table(61, vec![Row::new(12).ints(8, &[0x0080_0000]); 2]);
    file.table(
        25,
        words(&{
            let mut groups = [0; 47];
            groups[46] = 1 << 16;
            groups
        }),
    );
    file.table(26, words(&[NODES, 0, 0]));
    file.table(27, words(&[1, 1]));
    file.table(29, words(&[NODES, NODES + 56]));
    file.table(63, vec![Row(vec![0, 0]), Row(vec![1, 0])]);
    let track = |corners: i32| Row::new(24).ints(4, &[UNIT / 20]).ints(20, &[corners]);
    file.table(62, vec![track(1), track(1)]);
    // The first is along X on the front, the second along Y on the back.
    let line = |from: i32, across: i32, to: i32| Row::new(12).ints(0, &[from, across, to]);
    file.table(
        64,
        vec![
            line(
                ORIGIN.0 + 5 * UNIT,
                ORIGIN.1 + 4 * UNIT,
                ORIGIN.0 + 10 * UNIT,
            ),
            line(
                ORIGIN.1 + 4 * UNIT,
                ORIGIN.0 + 10 * UNIT,
                ORIGIN.1 + 8 * UNIT,
            ),
        ],
    );
}

/// The address of the first node in the memory of the program.
const NODES: i32 = 0x0100_0000;

/// A poured area with a fill that has a round hole.
fn pours(file: &mut File) {
    let pour = |first: [i32; 3], links: [i32; 3], kind: u8| {
        Row::new(88)
            .ints(
                0,
                &[first[0], first[1], first[2], links[0], links[1], links[2]],
            )
            .place(24, 0, 0)
            .ints(64, &[1])
            .bytes(69, &[3])
            .bytes(87, &[kind])
    };
    file.table(
        52,
        vec![
            pour([0, 0, 0], [1, -1, -1], 50),
            pour([1, 5, 0], [-1, -1, -1], 51),
            pour([2, 10, 0], [-2, -1, -1], 52),
        ],
    );
    let piece = |corners: i32, kind: u8| {
        Row::new(16)
            .ints(0, &[corners, 0, UNIT / 5])
            .bytes(12, &[kind, 2])
    };
    file.table(53, vec![piece(5, 50), piece(5, 50), piece(2, 51)]);
    let corner = |(x, y): (i32, i32)| Row::new(8).ints(0, &[x * UNIT, y * UNIT]);
    let square = |low: i32, high: i32| {
        [
            (low, low),
            (high, low),
            (high, high),
            (low, high),
            (low, low),
        ]
    };
    let corners = square(0, 9)
        .into_iter()
        .chain(square(1, 8))
        .chain([(3, 5), (5, 5)]);
    file.table(54, corners.map(corner).collect());
}

fn built() -> Vec<u8> {
    let mut file = File::default();
    layers(&mut file);
    decals(&mut file);
    drawings(&mut file);
    parts(&mut file);
    routes(&mut file);
    pours(&mut file);
    file.bytes(0x2026)
}

fn board(bytes: &[u8]) -> Board {
    read_any("board.pcb", bytes)
        .expect("a file")
        .board
        .expect("a board")
}

fn mm(x: i64, y: i64) -> Point {
    Point::new(x * MM, y * MM)
}

// LG-PPCB-1.1, LG-PPCB-8.1
#[test]
fn a_binary_board_is_known_by_its_directory() {
    let file = built();
    assert_eq!(identify("board.bin", &file), Some(FileKind::PadsLayout));
    assert_eq!(identify("board.pcb", &file[..100]), None);
    let design = read_any("board.pcb", &file).expect("a board");
    assert_eq!(design.source.version.as_deref(), Some("2026"));
    assert_eq!(codes(&design), ["pads.pcb.binary"]);
    let board = design.board.expect("a board");
    assert_eq!(named_layer(&board, "Front"), Some(Layer::TOP_COPPER));
    assert_eq!(named_layer(&board, "Back"), Some(Layer::BOTTOM_COPPER));
    assert_eq!(
        named_layer(&board, "Print"),
        Some(Layer::Silkscreen(Side::Top))
    );
    assert_eq!(board.outlines.len(), 1);
    assert_eq!(board.outlines[0].bbox().max, mm(25, 10));
}

// LG-PPCB-2.5
#[test]
fn inner_layers_without_copper_are_named_as_possible_planes() {
    let layer = |name: &str, next: i32| {
        Row::new(120)
            .bytes(0, name.as_bytes())
            .ints(56, &[UNIT / 20])
            .ints(116, &[next])
    };
    let mut file = File::default();
    layers(&mut file);
    drawings(&mut file);
    let names = [
        ("All", 1),
        ("Front", 1),
        ("Plane: GND", 1),
        ("Power", 1),
        ("Back", 0),
    ];
    file.table(69, names.map(|(name, next)| layer(name, next)).into());
    let setup = Row::new(60).ints(4, &[4]).ints(48, &[ORIGIN.0, ORIGIN.1]);
    file.table(3, vec![setup]);
    let design = read_any("board.pcb", &file.bytes(0x2026)).expect("a board");
    let note = design
        .diagnostics
        .iter()
        .find(|d| d.code == "pads.pcb.plane-unread");
    let note = &note.expect("a note about planes").message;
    assert!(note.ends_with("areas: Plane: GND, Power."), "{note}");
}

// LG-PPCB-8.2
#[test]
fn an_unknown_version_is_refused_or_reported() {
    let mut file = built();
    file[2] = 0x30;
    assert!(matches!(read_any("a.pcb", &file), Err(Error::UnsupportedVersion(v)) if v == "2030"));
    file[2] = 0x23;
    let design = read_any("a.pcb", &file).expect("a board");
    assert!(has_code(&design, "pads.pcb.version"));
    file[2] = 0x26;
    // One table that is longer than the directory says moves the names of the layers.
    file.splice(1200..1200, [7; 20]);
    assert!(matches!(read_any("a.pcb", &file), Err(Error::Damaged(_))));
}

// LG-PPCB-8.3
#[test]
fn parts_have_their_pads_and_labels() {
    let board = board(&built());
    let names: Vec<_> = board
        .components
        .iter()
        .map(|c| {
            (
                c.designator.as_str(),
                c.footprint.as_str(),
                c.value.as_str(),
                c.side,
            )
        })
        .collect();
    assert_eq!(
        names,
        [
            ("D1", "DUO", "LED", Side::Top),
            ("D2", "DUO", "LED", Side::Bottom)
        ]
    );
    let [a, k, far, _] = board.pads.as_slice() else {
        panic!("four pads")
    };
    assert_eq!(
        (a.number.as_str(), a.position, a.kind),
        ("A", mm(5, 4), PadKind::Smd)
    );
    assert_eq!(
        (a.size.width, a.size.height, a.rotation),
        (2 * MM, MM, 180.0)
    );
    assert_eq!(
        a.shape,
        PadShape::RoundRect {
            corner_radius: 250_000
        }
    );
    assert_eq!(
        (k.kind, k.shape.clone()),
        (PadKind::NonPlated, PadShape::Rect)
    );
    assert_eq!(
        k.drill.map(|d| (d.diameter, d.slot_length)),
        Some((MM, Some(1_500_000)))
    );
    assert_eq!(far.copper.map(|s| s.from), Some(Layer::BOTTOM_COPPER));
    let texts: Vec<_> = board
        .texts
        .iter()
        .map(|t| (t.text.text.as_str(), t.role, t.layer, t.text.position))
        .collect();
    let silkscreen = Layer::Silkscreen(Side::Top);
    assert!(texts.contains(&("D1", TextRole::Designator, silkscreen, mm(5, 5))));
    assert!(texts.contains(&("REV A", TextRole::Plain, silkscreen, mm(7, 8))));
}

// LG-PPCB-8.4
#[test]
fn tracks_and_vias_find_their_net() {
    let board = board(&built());
    let names: Vec<&str> = board.nets.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["GND"]);
    let tracks: Vec<_> = board
        .tracks
        .iter()
        .map(|t| (t.layer, t.width, t.net, t.shape.clone()))
        .collect();
    let line = |start: Point, end: Point| Shape::Line { start, end };
    assert_eq!(
        tracks,
        [
            (
                Layer::TOP_COPPER,
                200_000,
                Some(0),
                line(mm(5, 4), mm(10, 4))
            ),
            (
                Layer::BOTTOM_COPPER,
                200_000,
                Some(0),
                line(mm(10, 4), mm(10, 8))
            ),
        ]
    );
    let [via] = board.vias.as_slice() else {
        panic!("{:?}", board.vias)
    };
    assert_eq!(
        (via.position, via.diameter, via.drill),
        (mm(10, 4), MM, MM / 2)
    );
    assert_eq!((via.span, via.net), (LayerSpan::THROUGH, Some(0)));
    let connected: Vec<&str> = board
        .pads
        .iter()
        .filter(|p| p.net == Some(0))
        .map(|p| p.number.as_str())
        .collect();
    assert_eq!(connected, ["A", "A"]);
}

// LG-PPCB-8.5
#[test]
fn a_pour_has_its_fill_and_its_hole() {
    let board = board(&built());
    let [zone] = board.zones.as_slice() else {
        panic!("{:?}", board.zones)
    };
    assert_eq!((zone.layer, zone.priority), (Layer::BOTTOM_COPPER, -3));
    assert_eq!(zone.outline.bbox().max, mm(9, 9));
    let [fill] = zone.fill.as_slice() else {
        panic!("{:?}", zone.fill)
    };
    assert_eq!(fill.outline.bbox().max, Point::new(8_100_000, 8_100_000));
    assert_eq!(fill.holes.len(), 1);
    assert_eq!(fill.holes[0].bbox().max.x, 4_900_000);
}

// LG-PPCB-8.3
#[test]
fn a_real_board_is_the_same_in_both_forms() {
    let binary = board(REAL);
    let text = board(REAL_TEXT);
    assert_eq!(
        (
            binary.components.len(),
            binary.pads.len(),
            binary.graphics.len()
        ),
        (1, 3, 8)
    );
    let pads = |board: &Board| -> Vec<_> {
        let pads = board.pads.iter();
        pads.map(|p| {
            (
                p.number.clone(),
                p.position,
                p.size,
                p.shape.clone(),
                p.drill,
            )
        })
        .collect()
    };
    assert_eq!(pads(&binary), pads(&text));
    let drawn = |board: &Board| -> Vec<_> {
        let graphics = board.graphics.iter();
        graphics
            .map(|g| (g.layer, g.stroke.width, g.shape.clone()))
            .collect()
    };
    assert_eq!(drawn(&binary), drawn(&text));
    assert!(
        binary
            .graphics
            .iter()
            .any(|g| matches!(g.shape, Shape::Arc { .. } | Shape::Polygon(_)))
    );
    let texts = |board: &Board| -> Vec<_> {
        let texts = board.texts.iter();
        texts
            .map(|t| (t.text.text.clone(), t.layer, t.text.position))
            .collect()
    };
    assert_eq!(texts(&binary), texts(&text));
}

// LG-PPCB-1.4
#[test]
fn a_table_must_fit_in_the_file() {
    let mut file = built();
    let size = 6 + 2 * 16 + 8;
    file[size..size + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(identify("x.pcb", &file), Some(FileKind::PadsLayout));
    assert!(matches!(read_any("x.pcb", &file), Err(Error::Damaged(_))));
}

// LG-PPCB-1.4
#[test]
fn a_binary_file_that_ends_early_never_stops_the_reader() {
    let file = built();
    for end in 0..file.len() {
        let read = read_any("a.pcb", &file[..end]);
        assert!(read.is_err(), "board cut at {end} of {}", file.len());
    }
    for end in (0..REAL.len()).step_by(997) {
        // The layers come after everything else that is read, so what can be opened is complete.
        let read = read_any("a.pcb", &REAL[..end]);
        assert!(read.map_or(true, |d| d.board.is_some_and(|b| b.pads.len() == 3)));
    }
}

// LG-PPCB-1.4
#[test]
fn wrong_bytes_in_a_binary_file_never_stop_the_reader() {
    let mut file = built();
    let mut read = 0;
    for at in 4..file.len() {
        for wrong in [0x7F, 0xFF] {
            if let Ok(design) = read_with_byte("a.pcb", &mut file, at, |_| wrong) {
                read += 1;
                let board = design.board.expect("a board");
                // A record has at least one byte, and the table of the parts has 184.
                assert!(board.components.len() <= 184 && board.copper_layer_count <= 64);
            }
        }
    }
    assert!(read > file.len() / 2);
}
