//! Boards of PADS Layout in the text form, written here in the units that are easiest to read.

pub mod support;

use ecad_model::board::{Board, PadKind, PadShape, TextRole, ViaMask};
use ecad_model::geometry::{Dash, HAlign, Point, Shape, VAlign};
use ecad_model::layer::{Layer, LayerSpan, Side, StackMaterial};
use ecad_model::{Design, Severity};
use legacy_pcb_tools::{Error, FileKind, identify, read_any};
use support::{board_texts, has_code, mm, named_layer};

const MM: i64 = 1_000_000;

/// The layer table, with names that say nothing about the use of the layers.
const LAYERS: &str = "\
*MISC*      MISCELLANEOUS PARAMETERS
LAYER DATA
{
LAYER 1
{
LAYER_NAME Component
LAYER_TYPE ROUTING
PLANE NONE
ASSOCIATED_SILK_SCREEN Legend
ASSOCIATED_SOLDER_MASK Resist
COPPER_THICKNESS 0.035
LAYER_THICKNESS 0.2
DIELECTRIC 4.2
}
LAYER 2
{
LAYER_NAME Ground
LAYER_TYPE ROUTING
PLANE CAM
COPPER_THICKNESS 0.018
LAYER_THICKNESS 1.1
DIELECTRIC 4.5
}
LAYER 3
{
LAYER_NAME Solder
LAYER_TYPE ROUTING
PLANE NONE
COPPER_THICKNESS 0.035
}
LAYER 21
{
LAYER_NAME Resist
LAYER_TYPE SOLDER_MASK
}
LAYER 26
{
LAYER_NAME Legend
LAYER_TYPE SILK_SCREEN
}
}
";

/// A board of version 9.5 in millimetres with the given sections.
fn design(copper: u32, sections: &str) -> Design {
    let text = format!(
        "!PADS-POWERPCB-V9.5-METRIC! DESIGN DATABASE ASCII FILE 1.0\n\
         *PCB*        GENERAL PARAMETERS OF THE PCB DESIGN\n\
         MAXIMUMLAYER   {copper}\n{sections}*END*     OF ASCII OUTPUT FILE\n"
    );
    read_any("board.asc", text.as_bytes()).expect("a board")
}

fn board(copper: u32, sections: &str) -> Board {
    design(copper, sections).board.expect("a board")
}

/// A board with one decal. Its terminal is 1 mm right of the origin, and the part is at 10, 20.
fn with_decal(copper: u32, decal: &str, part: &str) -> Board {
    let decal = format!(
        "*PARTDECAL*  ITEMS\n{decal}*PARTTYPE*   ITEMS\nTYPE DUO I UND 0 0 0 0 Y\n*PART*       ITEMS\n{part}\n"
    );
    board(copper, &decal)
}

/// The only pad of a part that has one pin with these rows of a pad stack.
fn pad(copper: u32, rows: &[&str], part: &str) -> ecad_model::board::Pad {
    let stack = rows.join("\n");
    let decal = format!(
        "DUO M 0 0 0 1 1 0 0\nT1 0 1 0 1\nPAD 1 {}\n{stack}\n",
        rows.len()
    );
    let board = with_decal(copper, &decal, part);
    assert_eq!(board.pads.len(), 1);
    board.pads.into_iter().next().expect("a pad")
}

const TOP_PART: &str = "U1 TYPE 10 20 0 U N 0 -1 0 -1 0";

// LG-PPCB-1.1
#[test]
fn a_board_is_known_by_its_first_line() {
    let file = b"!PADS-POWERPCB-V9.5-MILS! DESIGN DATABASE ASCII FILE 1.0\n*END*\n";
    assert_eq!(identify("some.txt", file), Some(FileKind::PadsLayout));
    assert_eq!(identify("some.asc", b"*PADS-LOGIC"), None);
    let design = read_any("some.asc", file).expect("an empty board");
    assert_eq!(design.source.version.as_deref(), Some("9.5"));
    assert_eq!(design.source.generator.as_deref(), Some("PADS Layout"));
    assert!(has_code(&design, "pads.pcb.no-outline"));
}

#[test]
fn the_layout_code_page_applies_to_routed_net_names() {
    // LG-PPCB-1.1, LG-PPCB-1.3, LG-PPCB-5.1
    let bytes = b"\xEF\xBB\xBF\r\n !PADS-POWERPCB-V9.5-METRIC-CP1251! DESIGN\n\
                  *ROUTE*\n*SIGNAL* \xD0\xE5\xE7 0 -2\nU1.1 U2.1\n\
                  0 0 1 0.2 1280\n5 0 65 0.2 1280\n*END*\n";
    assert_eq!(identify("x.asc", bytes), Some(FileKind::PadsLayout));
    let design = read_any("x.asc", bytes).unwrap();
    assert_eq!(design.source.version.as_deref(), Some("9.5"));
    let board = design.board.unwrap();
    assert_eq!(board.nets[0].name, "Рез");
    assert_eq!(board.tracks[0].net, Some(0));
    assert_eq!(board.tracks[0].width, 200_000);
}

#[test]
fn decal_library_version_ignores_preamble_and_encoding() {
    // LG-PPCB-1.1, LG-PPCB-7.1
    let data = b"\r\n *PADS-LIBRARY-PCB-DECALS-V9-CP1252*\n*END*\n";
    let design = read_any("a.d", data).unwrap();
    assert_eq!(design.source.version.as_deref(), Some("9"));
    assert!(design.board.is_none());
}

#[test]
fn an_explicit_encoding_wins_over_a_utf8_guess() {
    // LG-PPCB-1.1, LG-CORE-1.4
    let name = |page| {
        let file = format!("!PADS-POWERPCB-V9.5-MM-CP{page}!\n*NET*\n*SIGNAL* µ\n*END*\n");
        let design = read_any("a.asc", file.as_bytes()).unwrap();
        design.board.unwrap().nets[0].name.clone()
    };
    assert_eq!(name(1252), "Âµ");
    assert_eq!(name(65001), "µ");
}

// LG-PPCB-1.2, LG-PPCB-1.3
#[test]
fn units_come_from_the_first_line() {
    let line = |header: &str| {
        let file = format!(
            "{header}\n*LINES* LINES ITEMS\nL1 LINES 0 0 1 0\nOPEN 2 0 26\n0 0\n38100 0\n*END*\n"
        );
        let board = read_any("a.asc", file.as_bytes())
            .expect("a board")
            .board
            .expect("a board");
        match board.graphics.first().map(|g| &g.shape) {
            Some(Shape::Line { end, .. }) => end.x,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(line("!PADS-POWERPCB-V9.5-BASIC! DESIGN"), 25_400);
    assert_eq!(line("!PADS-POWERPCB-V4.0-MILS! DESIGN"), 967_740_000);
    assert_eq!(line("!PADS-POWERPCB-V2007.0-MILS-CP1250! D"), 967_740_000);
    assert_eq!(line("!PADS-POWERPCB-V5.0-METRIC! DESIGN"), 3_000_000_000);
    let unknown = read_any("a.asc", b"!PADS-POWERPCB-V9.5-ELLS! DESIGN\n");
    assert!(matches!(unknown, Err(Error::Damaged(_))));
}

// LG-PPCB-1.5
#[test]
fn a_line_without_a_meaning_is_reported() {
    let design = design(2, "*LINES* LINES ITEMS\nwhat is this\n");
    let note = design
        .diagnostics
        .iter()
        .find(|d| d.code == "pads.pcb.unknown-line")
        .expect("a note");
    assert_eq!(note.severity, Severity::Warning);
    assert!(note.items.iter().any(|i| i.contains("what is this")));
}

// LG-PPCB-2.1, LG-PPCB-2.2, LG-PPCB-2.3, LG-PPCB-2.4
#[test]
fn layers_have_their_names_uses_and_thickness() {
    let design = design(3, LAYERS);
    let board = design.board.as_ref().expect("a board");
    assert_eq!(named_layer(board, "Component"), Some(Layer::TOP_COPPER));
    assert_eq!(named_layer(board, "Ground"), Some(Layer::Copper(1)));
    assert_eq!(named_layer(board, "Solder"), Some(Layer::BOTTOM_COPPER));
    assert_eq!(
        named_layer(board, "Legend"),
        Some(Layer::Silkscreen(Side::Top))
    );
    assert_eq!(
        named_layer(board, "Resist"),
        Some(Layer::SolderMask(Side::Top))
    );
    assert_eq!(board.copper_layer_count, 3);
    assert_eq!(board.negative_planes, [Layer::Copper(1)]);
    assert!(has_code(&design, "pads.pcb.plane"));
    let copper: Vec<i64> = board
        .stackup
        .iter()
        .filter(|e| e.material == StackMaterial::Copper)
        .map(|e| e.thickness)
        .collect();
    assert_eq!(copper, [35_000, 18_000, 35_000]);
    assert_eq!(board.thickness, 1_388_000);
}

const EDGE: &str = "\
*LINES*      LINES ITEMS
EDGE BOARD 10 0 2 0
CLOSED 5 0.1 0 0
0 0
20 0
20 10 0 900 16 8 20 12
18 12
0 12
CIRCLE 2 0.1 0 0
4 5
6 5
";

// LG-PPCB-3.1
#[test]
fn the_board_has_an_edge_with_an_arc_and_a_round_cutout() {
    let design = design(2, EDGE);
    let board = design.board.as_ref().expect("a board");
    assert_eq!((board.outlines.len(), board.cutouts.len()), (1, 1));
    let bounds = board.outlines[0].bbox();
    assert_eq!((bounds.min, bounds.max), (mm(10.0, 0.0), mm(30.0, 12.0)));
    let hole = board.cutouts[0].bbox();
    assert_eq!((hole.min, hole.max), (mm(14.0, 4.0), mm(16.0, 6.0)));
    assert!(!has_code(&design, "pads.pcb.no-outline"));
}

// LG-PPCB-3.2
#[test]
fn lines_have_a_width_a_style_and_arcs() {
    let board = board(
        2,
        "*LINES* LINES ITEMS\nART LINES 1 1 3 0\nOPEN 3 0.2 1 26\n0 0\n5 0 2700 900 4 0 6 2\n6 1\n\
         CIRCLE 2 0.3 0 26\n-1 0\n1 0\nCLOSED 3 0.1 0 29\n0 0\n2 0\n0 2\n",
    );
    let line = &board.graphics[0];
    assert_eq!(
        (line.layer, line.stroke.width),
        (Layer::Silkscreen(Side::Top), 200_000)
    );
    assert_eq!(line.stroke.dash, Dash::Dash);
    assert!(board.graphics.iter().any(|g| matches!(
        g.shape,
        Shape::Arc { center, radius, .. } if center == mm(6.0, 2.0) && radius == MM
    )));
    assert!(board.graphics.iter().any(
        |g| matches!(g.shape, Shape::Circle { center, radius } if center == mm(1.0, 1.0) && radius == MM)
    ));
    let last = board.graphics.last().expect("a triangle");
    assert_eq!(
        (last.layer, last.filled),
        (Layer::Silkscreen(Side::Bottom), false)
    );
}

// LG-PPCB-3.3
#[test]
fn drawn_copper_has_its_net_and_its_holes() {
    let board = board(
        2,
        "*LINES* LINES ITEMS\nCU COPPER 0 0 2 0 GND\nCOPCLS 5 0.1 0 2\n0 0\n10 0\n10 10\n0 10\n0 0\n\
         COPCUT 5 0.1 0 2\n2 2\n4 2\n4 4\n2 4\n2 2\n",
    );
    let copper = board.graphics.first().expect("copper");
    assert_eq!((copper.layer, copper.filled), (Layer::BOTTOM_COPPER, true));
    assert_eq!(copper.net.map(|n| board.nets[n].name.as_str()), Some("GND"));
    assert!(matches!(&copper.shape, Shape::Polygon(p) if p.holes.len() == 1));
}

// LG-PPCB-3.4
#[test]
fn a_keepout_says_what_it_keeps_out() {
    let design = design(
        2,
        "*LINES* LINES ITEMS\nKO KEEPOUT 5 5 2 0\nKPTCLS 5 0.1 0 1 RVH\n0 0\n3 0\n3 3\n0 3\n0 0\n\
         KPTCIR 2 0.1 0 0 PC\n-1 0\n1 0\n",
    );
    let zones = &design.board.as_ref().expect("a board").zones;
    let (first, second) = (&zones[0], &zones[1]);
    let what = first.keepout.expect("a keep-out");
    assert_eq!(
        (what.tracks, what.vias, what.footprints),
        (true, true, false)
    );
    assert_eq!(first.layer, Layer::TOP_COPPER);
    let what = second.keepout.expect("a keep-out");
    assert_eq!(
        (what.tracks, what.pours, what.footprints),
        (false, true, true)
    );
    assert_eq!(second.layer, Layer::KeepOut);
    assert!(has_code(&design, "pads.pcb.keepout-kind"));
}

// LG-PPCB-3.5
#[test]
fn texts_keep_their_place_size_and_side() {
    let board = board(
        2,
        "*TEXT* FREE TEXT\n1 2 90.000 26 1.5 0.15 N LEFT DOWN 0\nRegular <Romansim Stroke Font>\nREV A\n\
         3 4 0.000 29 1 0.1 M CENTER CENTER 0\nBold Arial\nBACK\n",
    );
    let [front, back] = board.texts.as_slice() else {
        panic!("{:?}", board.texts)
    };
    assert_eq!(
        (front.text.text.as_str(), front.text.position),
        ("REV A", mm(1.0, 2.0))
    );
    assert_eq!(front.layer, Layer::Silkscreen(Side::Top));
    assert_eq!(front.text.rotation, 90.0);
    assert_eq!(
        (front.text.style.h_align, front.text.style.v_align),
        (HAlign::Left, VAlign::Bottom)
    );
    assert_eq!(back.layer, Layer::Silkscreen(Side::Bottom));
    assert!(back.text.style.mirrored && back.text.style.bold);
    assert_eq!(
        (back.text.style.h_align, back.text.style.v_align),
        (HAlign::Center, VAlign::Middle)
    );
}

const DUO: &str = "\
DUO M 0 0 1 2 2 0 0
OPEN 2 0.2 0 1
-3 1
3 1
T-1 0 -1 0 A
T1 0 1 0 K
PAD 0 3
-2 1 R
-1 0 R
0 0 R
PAD 2 3
-2 1 RF 90 3 0.5 0
-1 0 R
0 0 R
";

// LG-PPCB-4.1, LG-PPCB-4.2
#[test]
fn a_part_on_the_bottom_is_mirrored() {
    let part = "U1 TYPE 10 20 90 U N 0 -1 0 -1 0\nU2 TYPE@DUO 30 20 90 U M 0 -1 0 -1 0";
    let board = with_decal(2, DUO, part);
    let [top, bottom] = board.components.as_slice() else {
        panic!("{:?}", board.components)
    };
    assert_eq!((top.side, bottom.side), (Side::Top, Side::Bottom));
    assert_eq!(bottom.footprint, "DUO");
    let at = |component: usize, number: &str| {
        let pad = board
            .pads
            .iter()
            .find(|p| p.component == Some(component) && p.number == number);
        pad.expect("a pad")
    };
    assert_eq!(at(0, "A").position, mm(10.0, 19.0));
    // The land of the second pin is half a millimetre further along its own axis.
    assert_eq!(at(0, "K").position, mm(9.5, 21.0));
    assert_eq!(at(1, "A").position, mm(30.0, 19.0));
    assert_eq!(at(1, "K").position, mm(30.5, 21.0));
    assert_eq!(
        at(1, "K").copper,
        Some(LayerSpan {
            from: Layer::BOTTOM_COPPER,
            to: Layer::BOTTOM_COPPER
        })
    );
    let lines: Vec<Layer> = board.graphics.iter().map(|g| g.layer).collect();
    assert_eq!(
        lines,
        [
            Layer::Silkscreen(Side::Top),
            Layer::Silkscreen(Side::Bottom)
        ]
    );
}

// LG-PPCB-4.1
#[test]
fn a_part_without_a_decal_is_kept_and_reported() {
    let design = design(2, "*PART* ITEMS\nR1 GONE 1 2 0 U N 0 -1 0 -1 0\n");
    assert_eq!(design.board.as_ref().expect("a board").components.len(), 1);
    assert!(has_code(&design, "pads.pcb.missing-decal"));
}

// LG-PPCB-4.3
#[test]
fn every_shape_of_a_land_is_read() {
    let shape = |row: &str| pad(2, &[row, "-1 0 R", "0 0 R"], TOP_PART);
    let round = shape("-2 1.5 R");
    assert_eq!(
        (round.shape, round.size.width),
        (PadShape::Circle, 1_500_000)
    );
    assert_eq!(shape("-2 1.5 S 0").shape, PadShape::Rect);
    assert_eq!(
        shape("-2 1.5 S 0.2").shape,
        PadShape::RoundRect {
            corner_radius: 200_000
        }
    );
    let oval = shape("-2 1 OF 45 2 0");
    assert_eq!(oval.shape, PadShape::Oval);
    assert_eq!(
        (oval.size.width, oval.size.height, oval.rotation),
        (2 * MM, MM, 45.0)
    );
    assert_eq!(shape("-2 1 RF 0 0 2 0").shape, PadShape::Rect);
    assert!(matches!(
        shape("-2 1 RF 0 2 0 -0.1").shape,
        PadShape::Chamfered {
            chamfer: 100_000,
            ..
        }
    ));
    let ring = shape("-2 2 A 1");
    assert!(matches!(ring.shape, PadShape::Custom { polygons } if polygons[0].holes.len() == 1));
}

// LG-PPCB-4.4, LG-PPCB-4.5
#[test]
fn a_through_pad_has_other_lands_on_other_layers() {
    let part = pad(
        4,
        &["-2 2 S 0 1 P", "-1 1.6 R", "0 1.8 R", "3 0 R"],
        TOP_PART,
    );
    assert_eq!(part.kind, PadKind::ThroughHole);
    assert_eq!(part.drill.map(|d| (d.diameter, d.plated)), Some((MM, true)));
    let width = |layer: Layer| part.copper_on(layer).map_or(0, |c| c.size.width);
    assert_eq!(width(Layer::TOP_COPPER), 2 * MM);
    assert_eq!(width(Layer::Copper(1)), 1_600_000);
    assert_eq!(width(Layer::Copper(2)), 0);
    assert_eq!(width(Layer::BOTTOM_COPPER), 1_800_000);
    let flipped = pad(
        4,
        &["-2 2 S 0 1 P", "-1 1.6 R", "0 1.8 R"],
        "U1 TYPE 10 20 0 U M 0 -1 0 -1 0",
    );
    let width = |layer: Layer| flipped.copper_on(layer).map_or(0, |c| c.size.width);
    assert_eq!(
        (width(Layer::TOP_COPPER), width(Layer::BOTTOM_COPPER)),
        (1_800_000, 2 * MM)
    );
}

// LG-PPCB-4.5
#[test]
fn a_slot_and_a_bare_hole_are_read() {
    let slotted = pad(
        2,
        &[
            "-2 1.6 OF 90 3 0 0.8 P 90 2 0",
            "-1 1.6 OF 90 3 0",
            "0 1.6 OF 90 3 0",
        ],
        TOP_PART,
    );
    let slot = slotted.drill.expect("a slot");
    assert_eq!((slot.diameter, slot.slot_length), (800_000, Some(2 * MM)));
    assert_eq!(slotted.rotation + slot.slot_rotation, 90.0);
    let bare = pad(2, &["-2 0 R 3.2 N", "-1 0 R", "0 0 R"], TOP_PART);
    assert_eq!(bare.kind, PadKind::NonPlated);
    assert_eq!(
        bare.drill.map(|d| (d.diameter, d.plated)),
        Some((3_200_000, false))
    );
}

// LG-PPCB-1.2
#[test]
fn an_older_version_has_no_corner_after_a_square() {
    let file = "!PADS-POWERPCB-V4.0-MILS! DESIGN\n*PARTDECAL* ITEMS\nDUO I 0 0 1 1 1 0 0\nOPEN 2 10 1\n0 0\n5 0\n\
                T100 0 100 0\nPAD 0 3\n-2 60 S 35 P\n-1 60 R\n0 60 R\n*PART* ITEMS\nU1 DUO 0 0 0 U N 0 -1 0 -1\n*END*\n";
    let board = read_any("old.asc", file.as_bytes())
        .expect("a board")
        .board
        .expect("a board");
    let pad = board.pads.first().expect("a pad");
    assert_eq!(pad.shape, PadShape::Rect);
    assert_eq!(pad.drill.map(|d| d.diameter), Some(889_000));
    assert_eq!(pad.number, "1");
    assert_eq!(board.graphics[0].layer, Layer::Silkscreen(Side::Top));
}

// LG-PPCB-4.6, LG-PPCB-5.1
#[test]
fn pins_have_the_names_of_the_part_type() {
    let board = board(
        2,
        &format!(
            "*PARTDECAL* ITEMS\n{DUO}*PARTTYPE* ITEMS\nLED DUO I UND 1 0 2 0 Y\nG 0 2\nX1.0.U.ANODE X2.0.U.KATHODE\nX1 X2\n\
             *PART* ITEMS\nD1 LED 0 0 0 U N 0 -1 0 -1 0\n*ROUTE*\n*SIGNAL* ON 0 -2\nD1.X1 D1.X2\n"
        ),
    );
    let pads: Vec<(&str, Option<&str>)> = board
        .pads
        .iter()
        .map(|p| (p.number.as_str(), p.function.as_deref()))
        .collect();
    assert_eq!(pads, [("X1", Some("ANODE")), ("X2", Some("KATHODE"))]);
    assert!(board.pads.iter().all(|p| p.net == Some(0)));
    assert_eq!(board.nets[0].name, "ON");
}

// LG-PPCB-4.7
#[test]
fn copper_of_a_decal_belongs_to_its_pin() {
    let decal = "DUO M 0 0 1 1 1 0 0\nCOPCLS 5 0 0 0 0\n1 0\n5 0\n5 1\n1 1\n1 0\nT1 0 1 0 1\nPAD 0 3\n-2 1 R\n-1 0 R\n0 0 R\n";
    let board = with_decal(2, decal, TOP_PART);
    let pad = board.pads.first().expect("a pad");
    assert!(matches!(&pad.shape, PadShape::Custom { polygons } if polygons.len() == 2));
    assert_eq!(board.graphics.len(), 0);
}

// LG-PPCB-4.8, LG-PPCB-4.9
#[test]
fn labels_show_attributes() {
    let label = "Regular <Romansim Stroke Font>";
    let board = with_decal(
        2,
        DUO,
        &format!(
            "R1 TYPE 5 5 180 U N 0 -1 0 -1 3\n.REUSE. BLOCK1 R7\n\
             VALUE 1 0 0.000 1 1 0.1 N LEFT DOWN ORTHO\n{label}\nRef.Des.\n\
             VALUE 0 0 0.000 1 1 0.1 N LEFT DOWN\n{label}\nValue\n\
             NONE 0 0 0.000 1 1 0.1 N LEFT DOWN\n{label}\nTolerance\n\
             *MISC* MISCELLANEOUS PARAMETERS\nATTRIBUTE VALUES\n{{\nPART R1\n{{\n\"Value\" 4k7\nTolerance 1%\nGeometry.Height 40mil\n}}\n}}\n"
        ),
    );
    let part = &board.components[0];
    assert_eq!((part.value.as_str(), part.height), ("4k7", Some(1_016_000)));
    assert_eq!(
        part.properties.get("Reuse").map(String::as_str),
        Some("BLOCK1")
    );
    let shown: Vec<_> = board
        .texts
        .iter()
        .filter(|t| t.text.visible)
        .map(|t| (t.text.text.as_str(), t.role, t.layer, t.text.rotation))
        .collect();
    assert_eq!(
        shown,
        [
            (
                "R1",
                TextRole::Designator,
                Layer::Silkscreen(Side::Top),
                0.0
            ),
            ("4k7", TextRole::Value, Layer::Fabrication(Side::Top), 180.0),
        ]
    );
    assert_eq!(board.texts[0].text.position, mm(4.0, 5.0));
    let style = &board.texts[0].text.style;
    assert_eq!((style.h_align, style.v_align), (HAlign::Right, VAlign::Top));
}

#[test]
fn a_label_named_like_a_section_keeps_the_following_part() {
    // LG-PPCB-1.6, LG-PPCB-4.8
    for font in ["", "Regular Arial\n"] {
        let parts = format!(
            "R1 TYPE 5 5 0 U N 0 -1 0 -1 1\nNAME 1 0 0 26 1 0.1 N LEFT DOWN\n{font}*NET*\nR2 TYPE 6 5 0 U N 0 -1 0 -1 0"
        );
        let board = with_decal(2, DUO, &parts);
        assert_eq!(board_texts(&board), ["*NET*"]);
        assert_eq!(board.components[1].designator, "R2");
    }
}

// LG-PPCB-4.10
#[test]
fn a_row_on_the_mask_gives_the_opening() {
    let made = pad(
        2,
        &["-2 1 R", "-1 0 R", "0 0 R", "21 1.2 R", "23 0 R"],
        TOP_PART,
    );
    assert_eq!(made.mask, [true, false]);
    assert_eq!(made.mask_margin, Some(100_000));
    assert_eq!(made.paste, [false, false]);
}

const VIAS: &str = "\
*VIA*  ITEMS
THROUGH 0.3 3
-2 0.6 R
-1 0.5 R
0 0.6 R
BLIND 0.1 3 1 2
-2 0.3 R
-1 0.3 R
0 0.3 R
";

// LG-PPCB-5.2, LG-PPCB-5.3, LG-PPCB-5.4
#[test]
fn a_route_is_tracks_arcs_and_vias() {
    let routes = "\
*ROUTE*
*SIGNAL* CLK 0 -2
U1.1 U2.1
0 0 1 0.2 1280 THERMAL
5 0 1 0.3 1792
5 5 1 0.3 1792 CCW
10 5 4 0.4 1792 THROUGH
20 5 0 0.4 1792 BLIND
30 5 65 0.4 768 THERMAL
U1.1 U3.1
0 0 1 0.2 1280
5 0 31 0.2 1792
*SIGNAL* OTHER 0 -2
U2.2 U3.2
0 1 7 0.2 1280
0 9 65 0.2 1280
";
    let design = design(4, &format!("{VIAS}{routes}"));
    let board = design.board.as_ref().expect("a board");
    let tracks: Vec<_> = board.tracks.iter().map(|t| (t.layer, t.width)).collect();
    // The second route repeats the first piece, layer 0 is not routed and layer 7 is not copper.
    assert_eq!(
        tracks,
        [
            (Layer::TOP_COPPER, 200_000),
            (Layer::TOP_COPPER, 300_000),
            (Layer::BOTTOM_COPPER, 400_000)
        ]
    );
    assert!(matches!(
        board.tracks[1].shape,
        Shape::Arc { center, radius, .. } if center == mm(5.0, 5.0) && radius == 5 * MM
    ));
    assert!(has_code(&design, "pads.pcb.track-not-on-copper"));
    let [through, blind] = board.vias.as_slice() else {
        panic!("{:?}", board.vias)
    };
    assert_eq!(
        (through.position, through.diameter, through.drill),
        (mm(10.0, 5.0), 600_000, 300_000)
    );
    assert_eq!(through.layer_diameters.len(), 2);
    assert_eq!(through.mask, [ViaMask::Covered; 2]);
    assert_eq!(
        blind.span,
        LayerSpan {
            from: Layer::TOP_COPPER,
            to: Layer::Copper(1)
        }
    );
    assert!(board.vias.iter().all(|v| v.net == Some(0)));
}

// LG-PPCB-5.2
#[test]
fn a_net_in_two_blocks_is_not_doubled() {
    let block = "*SIGNAL* CLK 0 -2\nU1.1 U2.1\n0 0 1 0.2 1280 THROUGH\n5 0 65 0.2 1792\n";
    let board = board(2, &format!("{VIAS}*ROUTE*\n{block}{block}"));
    assert_eq!(
        (board.nets.len(), board.tracks.len(), board.vias.len()),
        (1, 1, 1)
    );
}

// LG-PPCB-5.5
#[test]
fn a_jumper_is_a_part_with_two_pads() {
    let jumper = "*JUMPER* ITEMS\nJ1 N 5 50 5 0 THROUGH\n";
    let routes = "*ROUTE*\n*SIGNAL* GND 0 -2\nU1.1 U2.1\n0 0 1 0.2 1280\n\
                  5 0 0 0.2 1280 THROUGH JUMPER J1 S\n15 0 1 0.2 1280 THROUGH JUMPER J1 E\n20 0 65 0.2 1280\n";
    let board = board(2, &format!("{VIAS}{jumper}{routes}"));
    let pads = &board.jumpers.first().expect("a jumper").pads;
    let at: Vec<Point> = pads.iter().map(|p| board.pads[*p].position).collect();
    assert_eq!(at, [mm(5.0, 0.0), mm(15.0, 0.0)]);
    assert!(pads.iter().all(|p| board.pads[*p].net == Some(0)));
    assert_eq!(
        (board.components[0].designator.as_str(), board.vias.len()),
        ("J1", 0)
    );
}

// LG-PPCB-5.6
#[test]
fn a_test_point_knows_its_pin() {
    let decal = format!("*PARTDECAL* ITEMS\n{DUO}*PART* ITEMS\nTP1 DUO 0 0 0 U N 0 -1 0 -1 0\n");
    let board = board(
        2,
        &format!("{decal}*TESTPOINT*\nPIN -1 0 1 SENSE DUO\nVIA 9 9 0 .NONE. V\n"),
    );
    let [pin, via] = board.test_points.as_slice() else {
        panic!("{:?}", board.test_points)
    };
    assert_eq!((pin.designator.as_str(), pin.pin.as_str()), ("TP1", "A"));
    assert_eq!(pin.net.map(|n| board.nets[n].name.as_str()), Some("SENSE"));
    assert_eq!(
        (pin.side, via.side, via.net),
        (Some(Side::Top), Some(Side::Bottom), None)
    );
}

// LG-PPCB-5.7
#[test]
fn nets_have_their_class() {
    let board = board(
        2,
        "*ROUTE*\n*SIGNAL* VBUS 0 -2\nU1.1 U2.1\n*MISC* MISCELLANEOUS PARAMETERS\nNET_CLASS DATA\n{\n\
         NET_CLASS POWER\n{\nNET VBUS\nNET ABSENT\n}\n}\n",
    );
    assert_eq!(
        (board.nets.len(), board.nets[0].class.as_deref()),
        (1, Some("POWER"))
    );
}

const POUR: &str = "\
*POUR*       POUR ITEMS
P1 POUROUT 0 0 1 0 P1 GND 0.2 0 3
POLY 5 0 0.2 2
0 0
20 0
20 20
0 20
0 0
H1 HATOUT 0 0 1 0 P1 GND
POLY 5 0 0.2 2
1 1
19 1
19 19
1 19
1 1
V1 VOIDOUT 10 10 1 0 H1 GND
CIRCLE 2 0 0.2 2
-2 0
2 0
T1 PADTHERM 0 0 1 0 P1 1 2
SEG 2 0 0.5 2
10 10
10 12
";

// LG-PPCB-6.1, LG-PPCB-6.2, LG-PPCB-6.3
#[test]
fn a_pour_has_what_was_filled() {
    let board = board(2, POUR);
    let [zone] = board.zones.as_slice() else {
        panic!("{:?}", board.zones)
    };
    assert_eq!((zone.layer, zone.priority), (Layer::BOTTOM_COPPER, -3));
    assert_eq!(zone.net.map(|n| board.nets[n].name.as_str()), Some("GND"));
    assert_eq!(zone.outline.bbox().max, mm(20.0, 20.0));
    let [fill] = zone.fill.as_slice() else {
        panic!("{:?}", zone.fill)
    };
    // The outlines are the middle of a pen, so the copper reaches half a pen further.
    let outer = fill.outline.bbox();
    assert_eq!((outer.min, outer.max), (mm(0.9, 0.9), mm(19.1, 19.1)));
    let [hole] = fill.holes.as_slice() else {
        panic!("{:?}", fill.holes)
    };
    assert_eq!(hole.bbox().max.x, 11_900_000);
    let spoke = board.graphics.first().expect("a spoke");
    assert_eq!(
        (spoke.layer, spoke.net, spoke.stroke.width),
        (zone.layer, zone.net, 500_000)
    );
}

// LG-PPCB-6.4
#[test]
fn a_pour_without_copper_is_reported() {
    let outline = "*POUR* POUR ITEMS\nP1 POUROUT 0 0 1 0 P1 -1\nPOLY 4 0 0.2 1\n0 0\n9 0\n9 9\n0 0\n\
                   V1 VOIDOUT 1 1 1 0 H9 -1\nCIRCLE 2 0 0.2 1\n-1 0\n1 0\n";
    let design = design(2, outline);
    let zone = &design.board.as_ref().expect("a board").zones[0];
    assert!(zone.net.is_none() && zone.fill.is_empty());
    assert!(has_code(&design, "pads.pcb.pour-not-filled"));
    assert!(has_code(&design, "pads.pcb.void-without-fill"));
}

/// Everything above in one file.
fn everything() -> String {
    let parts = format!(
        "*PARTDECAL* ITEMS\n{DUO}*PARTTYPE* ITEMS\nTYPE DUO I UND 0 0 0 0 Y\n*PART* ITEMS\n{TOP_PART}\nU2 TYPE 5 5 45 U M 0 -1 0 -1 0\n"
    );
    format!(
        "!PADS-POWERPCB-V9.5-METRIC! DESIGN\n*PCB* GENERAL\nMAXIMUMLAYER 3\n{EDGE}{VIAS}{parts}*ROUTE*\n\
         *SIGNAL* A 0 -2\nU1.A U2.K\n0 0 1 0.2 1\n5 5 1 0.2 1 CW\n10 5 65 0.2 1 THROUGH\n{POUR}{LAYERS}*END*\n"
    )
}

// LG-PPCB-1.4
#[test]
fn a_file_that_ends_early_never_stops_the_reader() {
    let file = everything();
    let bytes = file.as_bytes();
    let whole = read_any("a.asc", bytes)
        .expect("a board")
        .board
        .expect("a board");
    assert_eq!(
        (whole.pads.len(), whole.vias.len(), whole.zones.len()),
        (4, 1, 1)
    );
    for end in (80..bytes.len()).step_by(3) {
        let cut = read_any("a.asc", &bytes[..end]).expect("a board");
        assert!(cut.board.is_some_and(|b| b.pads.len() <= 4));
    }
}

// LG-PPCB-1.4
#[test]
fn wrong_bytes_never_stop_the_reader() {
    let file = everything();
    let mut bytes = file.as_bytes().to_vec();
    for (step, wrong) in [(7, b'9'), (11, b'\n'), (13, 0xFF), (5, b' '), (17, b'-')] {
        for start in 0..step {
            bytes.copy_from_slice(file.as_bytes());
            for at in (60 + start..bytes.len()).step_by(step * 9) {
                bytes[at] = wrong;
            }
            let read = read_any("a.asc", &bytes);
            assert!(read.is_ok_and(|d| d.board.is_some()));
        }
    }
}

// LG-PPCB-1.4
#[test]
fn huge_numbers_are_held_back() {
    let file = "!PADS-POWERPCB-V9.5-METRIC! D\n*PCB* GENERAL\nMAXIMUMLAYER 2000000000\n*LINES* L\n\
                A LINES 1e300 -1e300 999999999 0\nOPEN 999999999 1e99 0 99999\n1e99 NaN\n1e99 1e99\n-1e99 0 1 1 1 1 1 1\n0 0\n\
                *PART* I\nC{1-999999999} X 0 0 inf U M 9999999999 0 0 0 0\n*END*\n";
    let board = read_any("a.asc", file.as_bytes())
        .expect("a board")
        .board
        .expect("a board");
    assert!(board.copper_layer_count <= 64);
    assert_eq!(board.components.len(), 1025);
    assert_eq!(board.components[0].designator, "C1");
    assert_eq!(board.components[1024].designator, "C1025");
    assert!(board.graphics.iter().all(|g| g.stroke.width <= 3_000 * MM));
}

// LG-PPCB-2.2
#[test]
fn the_table_of_the_layers_can_name_its_unit() {
    let table = LAYERS.replace("LAYER DATA", "LAYER MILS");
    let table = table.replace("COPPER_THICKNESS 0.035", "COPPER_THICKNESS 2");
    let board = board(3, &table);
    assert!(board.layers.iter().any(|l| l.name == "Legend"));
    assert_eq!(board.stackup[0].thickness, 50_800);
}

// LG-PPCB-2.2
#[test]
fn a_named_drill_layer_is_the_drill_layer() {
    let table = LAYERS.replace(
        "LAYER 26\n",
        "LAYER 24\n{\nLAYER_NAME Drill Drawing\nLAYER_TYPE DRILL\n}\nLAYER 26\n",
    );
    let board = board(3, &table);
    let layer = board.layers.iter().find(|l| l.name == "Drill Drawing");
    assert_eq!(layer.map(|l| l.layer), Some(Layer::Drill));
}

// LG-PPCB-1.6
#[test]
fn a_text_can_look_like_a_section() {
    let texts = "*TEXT* FREE TEXT\n1 1 0 26 1 0.1 N\nRegular <Romansim Stroke Font>\n*CONNECT SHIELD TO GND*\n\
                 2 1 0 26 1 0.1 N\nRegular <Romansim Stroke Font>\n*NET*\n3 1 0 26 1 0.1 N\n\
                 Regular <Romansim Stroke Font>\nDefault\n";
    let design = design(2, &format!("{texts}{EDGE}"));
    let board = design.board.as_ref().expect("a board");
    assert_eq!(
        board_texts(board),
        ["*CONNECT SHIELD TO GND*", "*NET*", "Default"]
    );
    assert_eq!(board.outlines.len(), 1);
}

#[test]
fn empty_and_comment_like_texts_preserve_the_next_record() {
    // LG-PPCB-1.6
    let texts = "*TEXT* FREE TEXT\n*REMARK* Columns\n1 1 0 26 1 0.1 N\n\n\
                 2 1 0 26 1 0.1 N\nRegular Arial\n*REMARK* REV A\n\
                 *REMARK* More columns\n3 1 0 26 1 0.1 N\nLast\n";
    let board = board(2, &format!("{texts}{EDGE}"));
    assert_eq!(board_texts(&board), ["", "*REMARK* REV A", "Last"]);
    assert_eq!(board.texts[2].text.position, mm(3.0, 1.0));
    assert_eq!(board.outlines.len(), 1);
}

// LG-PPCB-1.2
#[test]
fn a_version_that_is_a_year_has_no_fonts() {
    let file = "!PADS-POWERPCB-V2005.0-METRIC! D\n*PCB* GENERAL\nMAXIMUMLAYER 2\n*TEXT* FREE TEXT\n\
                1 1 0 26 1 0.1 N\nDefault settings\n2 1 0 26 1 0.1 N\nSecond\n*END*\n";
    let design = read_any("a.asc", file.as_bytes()).expect("a board");
    let board = design.board.expect("a board");
    assert_eq!(board_texts(&board), ["Default settings", "Second"]);
}

// LG-PPCB-3.2
#[test]
fn arcs_that_meet_are_no_circle_unless_they_go_around() {
    let board = board(
        2,
        "*LINES* LINES ITEMS\nART LINES 0 0 3 0\nOPEN 3 0.2 1 26\n0 0 1800 -1800 0 -1 2 1\n2 0 1800 1800 2 -1 4 1\n4 0\n\
         OPEN 2 0.2 1 26\n9 0 0 3600 7 -1 9 1\n9 0\nOPEN 3 0.2 1 26\n9 5 0 1800 7 4 9 6\n7 5 1800 1800 7 4 9 6\n9 5\n",
    );
    let shapes: Vec<&Shape> = board.graphics.iter().map(|g| &g.shape).collect();
    let circle = |y: f64| Shape::Circle {
        center: mm(8.0, y),
        radius: MM,
    };
    assert_eq!(shapes.len(), 4);
    assert!(
        shapes[..2]
            .iter()
            .all(|s| matches!(s, Shape::Arc { radius: MM, .. }))
    );
    assert_eq!(shapes[2..], [&circle(0.0), &circle(5.0)]);
}

// LG-PPCB-4.10
#[test]
fn copper_drawn_for_a_pin_is_open() {
    let decal = "DUO M 0 0 1 1 1 0 0\nCOPCLS 5 0 0 0 0\n1 0\n5 0\n5 1\n1 1\n1 0\nT1 0 1 0 1\nPAD 0 3\n-2 0 R\n-1 0 R\n0 0 R\n";
    let pads = with_decal(2, decal, TOP_PART).pads;
    assert_eq!(
        (pads[0].mask, pads[0].paste),
        ([true, false], [true, false])
    );
    let below = with_decal(2, decal, "U1 TYPE 10 20 0 U M 0 -1 0 -1 0").pads;
    assert_eq!(
        (below[0].mask, below[0].paste),
        ([false, true], [false, true])
    );
}

// LG-PPCB-1.4, LG-PPCB-5.1
#[test]
fn a_range_of_pins_has_a_limit() {
    let nets = "*ROUTE*\n*SIGNAL* A 0 -2\nC{1-2}.{1-2}\n*SIGNAL* B 0 -2\nD{1-9999}.{1-9999}\n";
    let design = design(2, nets);
    let told = design
        .diagnostics
        .iter()
        .find(|d| d.code == "pads.pcb.too-many-pins");
    assert_eq!(
        told.map(|d| d.items.as_slice()),
        Some(&["D{1-9999}.{1-9999}".to_owned()][..])
    );
}

// LG-PPCB-6.1, LG-PPCB-6.2
#[test]
fn a_hole_is_in_the_filled_area_around_it() {
    let square = |[x0, y0, x1, y1]: [i32; 4]| {
        format!("{x0} {y0}\n{x1} {y0}\n{x1} {y1}\n{x0} {y1}\n{x0} {y0}\n")
    };
    // Two areas in one fill, an island in the first of them, a cut-out in the second and a hole in each.
    let pour = format!(
        "*POUR* POUR ITEMS\nP1 POUROUT 0 0 1 0 P1 GND\nPOLY 5 0 0.2 1\n{}H1 HATOUT 0 0 4 0 P1 GND\n\
         POLY 5 0 0.2 1\n{}POLY 5 0 0.2 1\n{}POLY 5 0 0.2 1\n{}CUTOUT 5 0 0.2 1\n{}\
         V1 VOIDOUT 0 0 1 0 H1 GND\nPOLY 5 0 0.2 1\n{}V2 VOIDOUT 0 0 1 0 H1 GND\nPOLY 5 0 0.2 1\n{}",
        square([0, 0, 60, 20]),
        square([0, 0, 20, 20]),
        square([30, 0, 50, 20]),
        square([6, 6, 14, 14]),
        square([32, 2, 36, 6]),
        square([8, 8, 10, 10]),
        square([40, 2, 44, 6]),
    );
    let board = board(2, &pour);
    let holes: Vec<Vec<Point>> = board.zones[0]
        .fill
        .iter()
        .map(|f| f.holes.iter().map(|h| h.bbox().min).collect())
        .collect();
    let expected = [
        vec![],
        vec![mm(32.1, 2.1), mm(40.1, 2.1)],
        vec![mm(8.1, 8.1)],
    ];
    assert_eq!(holes, expected);
}
