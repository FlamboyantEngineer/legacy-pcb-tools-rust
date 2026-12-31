//! Reads small PADS Logic files written for these tests, as a user of the library does.

pub mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use ecad_model::geometry::{Dash, HAlign, Point, Shape, VAlign, mil};
use ecad_model::schematic::{FieldRole, LabelKind, PinElectrical, SchSymbol, Sheet};
use ecad_model::{Design, Severity};
use legacy_pcb_tools::{FileKind, identify, read_any};
use support::{schematic, sheet};

const BLINKER: &[u8] = include_bytes!("samples/pads-logic/blinker.txt");

fn blinker() -> Design {
    read_any("blinker.txt", BLINKER).unwrap()
}

/// The sample with some of its text changed.
fn changed(changes: &[(&str, &str)]) -> Design {
    let mut text: String = BLINKER.iter().map(|&b| char::from(b)).collect();
    for (old, new) in changes {
        assert!(text.contains(old), "{old}");
        text = text.replace(old, new);
    }
    let bytes: Vec<u8> = text.chars().map(|c| c as u8).collect();
    read_any("changed.txt", &bytes).unwrap()
}

fn symbol<'a>(design: &'a Design, sheet_index: usize, designator: &str) -> &'a SchSymbol {
    let mut symbols = sheet(design, sheet_index).symbols.iter();
    symbols.find(|s| s.designator == designator).unwrap()
}

fn mils(x: i32, y: i32) -> Point {
    Point::new(mil(f64::from(x)), mil(f64::from(y)))
}

fn notes(design: &Design) -> Vec<(&str, &[String])> {
    let notes = design.diagnostics.iter();
    notes
        .map(|d| (d.code.as_ref(), d.items.as_slice()))
        .collect()
}

/// The pins of each net, `U1.3`. Pins and labels are on one net when wires lead from one to the other, end to end.
fn nets(design: &Design) -> BTreeMap<String, Vec<String>> {
    let mut nets = BTreeMap::<String, BTreeSet<String>>::new();
    for sheet in &schematic(design).sheets {
        for symbol in &sheet.symbols {
            for pin in &symbol.pins {
                let name = format!("{}.{}", symbol.designator, pin.number);
                let net = pin
                    .hidden_net
                    .clone()
                    .or_else(|| net_at(sheet, pin.position));
                if let Some(net) = net {
                    nets.entry(net).or_default().insert(name);
                }
            }
        }
    }
    let sorted = |(net, pins): (String, BTreeSet<String>)| (net, pins.into_iter().collect());
    nets.into_iter().map(sorted).collect()
}

fn net_at(sheet: &Sheet, start: Point) -> Option<String> {
    let mut points = BTreeSet::from([start]);
    loop {
        let before = points.len();
        for wire in &sheet.wires {
            let ends = [*wire.points.first()?, *wire.points.last()?];
            if ends.iter().any(|end| points.contains(end)) {
                points.extend(ends);
            }
        }
        if points.len() == before {
            break;
        }
    }
    let mut labels = sheet.labels.iter();
    let label = labels.find(|label| points.contains(&label.text.position))?;
    Some(label.text.text.clone())
}

fn stated(nets: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
    let owned = |pins: &[&str]| pins.iter().map(|&pin| pin.to_owned()).collect();
    nets.iter()
        .map(|&(name, pins)| (name.to_owned(), owned(pins)))
        .collect()
}

#[test]
fn files_are_told_by_their_content() {
    // LG-PSCH-1.1
    let kind = |bytes: &[u8]| identify("file", bytes);
    let logic = Some(FileKind::PadsLogic);
    let library = Some(FileKind::PadsLibrary);
    assert_eq!(kind(BLINKER), logic);
    assert_eq!(kind(b"*PADS-POWERLOGIC-V5.2* DESIGN\r\n"), logic);
    assert_eq!(kind(b"*PADS-LIBRARY-SCH-DECALS-V9*\r\n"), library);
    assert_eq!(kind(b"*PADS-LIBRARY-PART-TYPES-V9*\r\n"), library);
    for other in [
        &b"!PADS-POWERPCB-V9.5-MILS! DESIGN\r\n"[..],
        b"*PADS-LIBRARY-PCB-DECALS-V9*\r\n",
        b"*PADS-LIBRARY-LINE-ITEMS-V9*\r\n",
        b"*PADS2000*\r\n",
        b"\x10\x80\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0",
        b"\0\xFE",
        b"",
    ] {
        assert_ne!(kind(other), logic, "{other:?}");
    }
}

#[test]
fn a_prefixed_header_still_names_the_sheet_encoding() {
    // LG-PSCH-1.1, LG-PSCH-1.3
    let file = b"\xEF\xBB\xBF \r\n\t*PADS-LOGIC-V9.0-CP1251*\r\n\
                 *SHT* 1 \xD0\xE5\xE7 -1 ROOT\r\n*END*\r\n";
    assert_eq!(identify("x.txt", file), Some(FileKind::PadsLogic));
    let design = read_any("x.txt", file).unwrap();
    assert_eq!(design.source.version.as_deref(), Some("V9.0"));
    assert_eq!(sheet(&design, 0).name, "Рез");
}

#[test]
fn a_library_code_page_is_not_its_version() {
    // LG-PSCH-1.1, LG-PSCH-6.1
    let file = DECALS.replace("-V9*", "-V9-CP1252*");
    let design = read_any("a.c", file.as_bytes()).unwrap();
    assert_eq!(design.source.version.as_deref(), Some("V9"));
    assert_eq!(design.symbols[0].lib_id, "TIMER");
}

#[test]
fn the_header_names_version_and_program() {
    // LG-PSCH-1.1
    let source = blinker().source;
    assert_eq!(source.version.as_deref(), Some("V9.0"));
    assert_eq!(source.generator.as_deref(), Some("PADS LOGIC V9.5"));
}

#[test]
fn unknown_sections_and_a_missing_end_are_told() {
    // LG-PSCH-1.4
    let design = changed(&[
        ("*CONNECTION*", "*WEATHER*\nsunny\n"),
        ("*END*     OF ASCII OUTPUT FILE", ""),
    ]);
    let told = notes(&design);
    assert!(
        told.contains(&("pads.sch.section", &["WEATHER".to_owned()])),
        "{told:?}"
    );
    assert!(
        told.iter().any(|note| note.0 == "pads.sch.truncated"),
        "{told:?}"
    );
    assert_eq!(nets(&design), nets(&blinker()));
}

#[test]
fn the_end_mark_in_a_text_or_a_comment_does_not_end_the_file() {
    // LG-PSCH-1.4
    let head = "*PADS-LOGIC-V9.0*\n*SHT* 1 A -1 $$$NONE\n";
    for tail in [
        "*REMARK* No *END* here",
        "*TEXT*\n100 100 0 0 100 10\n*END*",
    ] {
        let text = format!("{head}{tail}\n");
        let design = read_any("a.txt", text.as_bytes()).unwrap();
        assert!(notes(&design).iter().any(|n| n.0 == "pads.sch.truncated"));
        let complete = format!("{text}*END*");
        let design = read_any("a.txt", complete.as_bytes()).unwrap();
        assert!(!notes(&design).iter().any(|n| n.0 == "pads.sch.truncated"));
    }
}

#[test]
fn sheets_have_names_paper_and_title_fields() {
    // LG-PSCH-2.1 LG-PSCH-2.4
    let design = blinker();
    let sheets = &schematic(&design).sheets;
    let names: Vec<&str> = sheets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["INPUT", "OUTPUT"]);
    let paper = sheets[0].paper.unwrap();
    assert_eq!((paper.width, paper.height), (297_000_000, 210_000_000));
    let block = &sheets[1].title_block;
    let field = |name: &str| block.get(name).map(String::as_str);
    assert_eq!(field("title"), Some("Blinker"));
    assert_eq!(field("revision"), Some("B"));
    assert_eq!(field("sheet_number"), Some("2"));
    assert_eq!(field("File Name"), Some("blinker.sch"));
    assert_eq!(schematic(&design).instances.len(), 2);
    assert_eq!(
        notes(&design),
        [("pads.sch.hierarchy", &["OUTPUT below INPUT".to_owned()][..])]
    );
}

#[test]
fn an_unknown_paper_is_told() {
    // LG-PSCH-2.1
    let design = changed(&[("SHEET SIZE   A4", "SHEET SIZE   LETTERHEAD")]);
    assert_eq!(sheet(&design, 0).paper, None);
    assert!(notes(&design).contains(&("pads.sch.paper", &["LETTERHEAD".to_owned()])));
}

#[test]
fn texts_show_the_values_of_title_fields() {
    // LG-PSCH-2.2 LG-PSCH-1.3 LG-PSCH-4.2
    let design = blinker();
    let texts = &sheet(&design, 0).texts;
    let find = |shown: &str| texts.iter().find(|t| t.text == shown).unwrap();
    let title = find("Blinker");
    assert_eq!(title.position, mils(1000, 7400));
    assert_eq!(title.style.font.as_deref(), Some("Arial"));
    // A text of 200 mil in Arial has capitals of 128 mil.
    let capitals = title.style.height as f64 / mil(1.0) as f64;
    assert!((127.0..130.0).contains(&capitals), "{capitals}");
    let clock = find("Clock µs");
    assert_eq!(clock.style.font.as_deref(), Some("Courier New"));
    assert!(clock.style.bold);
    assert_eq!(clock.style.h_align, HAlign::Center);
    assert_eq!(clock.style.v_align, VAlign::Bottom);
    assert_eq!(find("1").position, mils(600, 600));
    let changed = changed(&[("\"Title\" Blinker\n", "")]);
    assert!(!sheet(&changed, 0).texts.iter().any(|t| t.text == "Title"));
}

#[test]
fn drawings_keep_lines_arcs_and_dashes() {
    // LG-PSCH-2.3
    let design = blinker();
    let graphics = &sheet(&design, 0).graphics;
    let [frame, dashed, arc] = graphics.as_slice() else {
        panic!("{graphics:?}");
    };
    assert_eq!(frame.stroke.width, mil(20.0));
    let Shape::Polygon(outline) = &frame.shape else {
        panic!("{:?}", frame.shape);
    };
    assert_eq!(outline.outline.start, mils(500, 500));
    assert_eq!(outline.outline.segments.len(), 4);
    assert_eq!(dashed.stroke.dash, Dash::Dash);
    let points = [mils(500, 1500), mils(10_500, 1500)].to_vec();
    assert_eq!(dashed.shape, Shape::Polyline { points });
    let Shape::Arc {
        center,
        radius,
        start_angle: start,
        sweep,
    } = arc.shape
    else {
        panic!("{:?}", arc.shape);
    };
    assert_eq!((center, radius), (mils(2500, 1000), mil(500.0)));
    // From the top to the right, seen from either end.
    let ends = [start, start + sweep].map(|angle| angle.rem_euclid(360.0).round() as i32);
    assert!(ends == [90, 0] || ends == [0, 90], "{ends:?}");
}

#[test]
fn gates_and_connector_pins_are_units() {
    // LG-PSCH-3.1
    let design = blinker();
    let (a, b) = (symbol(&design, 0, "U1"), symbol(&design, 1, "U1"));
    assert_eq!((a.unit, a.unit_count), (1, 2));
    assert_eq!((b.unit, b.unit_count), (2, 2));
    assert_eq!((a.value.as_str(), a.lib_id.as_str()), ("74HC00", "74HC00"));
    let connector = sheet(&design, 0).symbols.iter();
    let connector: Vec<_> = connector.filter(|s| s.designator == "J1").collect();
    let units: Vec<_> = connector
        .iter()
        .map(|s| (s.unit, s.unit_count, s.pins[0].number.as_str()))
        .collect();
    assert_eq!(units, [(1, 2, "1"), (2, 2, "2")]);
}

#[test]
fn pins_have_places_types_and_names() {
    // LG-PSCH-3.2 LG-PSCH-3.6
    let design = blinker();
    let pins = &symbol(&design, 0, "U1").pins;
    let seen: Vec<_> = pins
        .iter()
        .filter(|pin| !pin.hidden)
        .map(|pin| {
            (
                pin.number.as_str(),
                pin.name.as_str(),
                pin.electrical,
                pin.position,
                pin.direction as i32,
            )
        })
        .collect();
    let (input, output) = (PinElectrical::Input, PinElectrical::Output);
    assert_eq!(
        seen,
        [
            ("1", "A", input, mils(4000, 5100), 0),
            ("2", "~{EN}", input, mils(4000, 4900), 0),
            ("3", "Y", output, mils(4600, 5000), 180),
        ]
    );
    assert_eq!(pins[0].length, mil(100.0));
    // The lead of the inverted pin ends at its circle.
    assert_eq!(pins[1].length, mil(50.0));
    let hidden: Vec<_> = pins
        .iter()
        .filter(|pin| pin.hidden)
        .map(|pin| (pin.number.as_str(), pin.hidden_net.as_deref()))
        .collect();
    assert_eq!(hidden, [("7", Some("GND")), ("14", Some("+5V"))]);
    // They belong to the part and are not repeated for its second gate.
    assert!(symbol(&design, 1, "U1").pins.iter().all(|pin| !pin.hidden));
}

#[test]
fn a_pin_can_stand_for_several_pads() {
    // LG-PSCH-3.2
    let design = changed(&[
        ("3 0 S Y\n", "345 0 S Y\n"),
        ("SIGPIN 7 GND\n", "SIGPIN 7 GND\n3,4,5\n"),
        ("U1-A.3 ", "U1-A.3,4,5 "),
    ]);
    let pin = &symbol(&design, 0, "U1").pins[2];
    assert_eq!(pin.number, "3,4,5");
    assert_eq!(pin.pad_numbers(), ["3", "4", "5"]);
}

#[test]
fn fields_stand_where_the_sheet_shows_them() {
    // LG-PSCH-3.3
    let design = blinker();
    let r1 = symbol(&design, 0, "R1");
    assert_eq!(r1.value, "10k");
    assert_eq!(r1.footprint.as_deref(), Some("0603"));
    let field = |text: &str| r1.fields.iter().find(|f| f.text.text == text).unwrap();
    let designator = field("R1");
    assert_eq!(designator.role, FieldRole::Reference);
    assert_eq!(designator.text.position, mils(3200, 5160));
    assert!(designator.text.visible);
    let value = field("10k");
    assert_eq!(value.role, FieldRole::Value);
    assert_eq!(value.text.position, mils(3200, 5040));
    assert_eq!(value.text.style.v_align, VAlign::Top);
    assert!(!field("RESISTOR").text.visible);
    // The designator of a gate has its letter on the sheet.
    let mut fields = symbol(&design, 1, "U1").fields.iter();
    assert!(fields.any(|f| f.text.text == "U1-B" && f.text.visible));
}

#[test]
fn parts_are_turned_and_mirrored() {
    // LG-PSCH-3.4 LG-PSCH-4.1
    let design = blinker();
    let places = |name| {
        let pins = symbol(&design, 1, name).pins.iter();
        pins.map(|pin| (pin.position, pin.direction as i32))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        places("R2"),
        [(mils(5000, 5000), 90), (mils(5000, 5400), 270)]
    );
    assert_eq!(
        places("R3"),
        [(mils(6000, 5000), 180), (mils(5600, 5000), 0)]
    );
    let designator = |name| symbol(&design, 1, name).fields[0].text.clone();
    let (turned, mirrored) = (designator("R2"), designator("R3"));
    assert_eq!(turned.position, mils(4940, 5200));
    assert_eq!(turned.rotation as i32, 90);
    assert_eq!(mirrored.position, mils(5800, 5060));
    assert_eq!(mirrored.rotation as i32, 0);
}

#[test]
fn a_part_shows_one_of_its_decals() {
    // LG-PSCH-3.5
    let design = blinker();
    let place = |design: &Design| {
        let pins = symbol(design, 0, "R4").pins.iter();
        pins.map(|pin| pin.position).collect::<Vec<_>>()
    };
    let standing = [mils(5000, 5600), mils(5000, 5200)];
    assert_eq!(place(&design), standing);
    // A file that names the lying decal but has wires for the standing one.
    let other = changed(&[(
        "0 0 100 10 100 10 3 1 0 0 1 24",
        "0 0 100 10 100 10 3 1 0 0 0 24",
    )]);
    assert_eq!(place(&other), standing);
    assert!(notes(&other).contains(&("pads.sch.other-decal", &["R4: RES-H RES-V".to_owned()])));
}

#[test]
fn without_a_decal_the_pins_stay_on_the_wires() {
    // LG-PSCH-3.5
    let design = changed(&[("NAND             0 0", "XNAND            0 0")]);
    assert_eq!(nets(&design), nets(&blinker()));
    let told = notes(&design);
    assert!(
        told.contains(&(
            "pads.sch.missing-decal",
            &["U1-A".to_owned(), "U1-B".to_owned()]
        )),
        "{told:?}"
    );
    let mut missing = design.diagnostics.iter();
    let missing = missing.find(|d| d.code == "pads.sch.missing-decal");
    assert_eq!(missing.unwrap().severity, Severity::Warning);
}

#[test]
fn nets_are_those_of_the_file() {
    // LG-PSCH-5.1
    assert_eq!(
        nets(&blinker()),
        stated(&[
            ("+5V", &["R4.1", "U1.14"]),
            ("CLK", &["R4.2", "U1.3", "U1.4"]),
            ("D0", &["R3.1"]),
            ("D1", &["R2.2"]),
            ("GND", &["J1.2", "U1.2", "U1.5", "U1.7"]),
            ("IN", &["R1.2", "U1.1"]),
            ("OUT", &["R2.1", "R3.2", "U1.6"]),
            ("SIG", &["J1.1", "R1.1"]),
        ])
    );
}

#[test]
fn supplies_and_off_page_symbols_name_their_nets() {
    // LG-PSCH-5.2
    let design = blinker();
    let label = |sheet_index, net: &str| {
        let mut labels = sheet(&design, sheet_index).labels.iter();
        labels.find(|label| label.text.text == net).unwrap().clone()
    };
    let (ground, supply, off_page) = (label(0, "GND"), label(0, "+5V"), label(0, "CLK"));
    assert_eq!(ground.kind, LabelKind::Power);
    assert_eq!(supply.kind, LabelKind::Power);
    assert_eq!(off_page.kind, LabelKind::Global);
    for label in [&ground, &supply, &off_page] {
        assert!(label.text.visible && !label.graphics.is_empty());
    }
    assert_eq!(off_page.text.position, mils(5500, 5000));
    // The sheet does not write the name at the mirrored one on the second sheet.
    let mirrored = label(1, "CLK");
    assert!(!mirrored.text.visible && !mirrored.graphics.is_empty());
}

#[test]
fn a_bus_has_its_members() {
    // LG-PSCH-5.3
    let design = blinker();
    let sheet = sheet(&design, 1);
    assert_eq!(sheet.buses[0].points, [mils(7000, 4000), mils(7000, 6000)]);
    assert_eq!(sheet.buses[0].stroke.width, mil(25.0));
    let members: Vec<_> = sheet.bus_aliases.values().collect();
    assert_eq!(members, [&["D0".to_owned(), "D1".to_owned()]]);
    let name = sheet.texts.iter().find(|t| t.text == "D[0:1]").unwrap();
    assert_eq!(name.position, mils(7000, 6050));
}

#[test]
fn a_net_name_above_a_wire_is_its_label() {
    // LG-PSCH-5.4
    let design = blinker();
    let mut labels = sheet(&design, 0).labels.iter();
    let label = labels
        .find(|l| l.text.text == "SIG" && l.text.visible)
        .unwrap();
    assert_eq!(label.text.position, mils(2300, 5100));
    let lost = changed(&[("SIG          R1.1 ", "SIG          R9.1 ")]);
    assert!(notes(&lost).contains(&("pads.sch.loose-name", &["SIG (R9.1)".to_owned()])));
    assert_eq!(nets(&lost), nets(&design));
}

#[test]
fn tie_dots_are_junctions() {
    // LG-PSCH-5.5
    let design = blinker();
    let [dot] = sheet(&design, 0).junctions.as_slice() else {
        panic!("one junction");
    };
    assert_eq!((dot.position, dot.diameter), (mils(5000, 5000), mil(30.0)));
}

#[test]
fn a_wire_that_nearly_reaches_its_pin_is_joined() {
    // LG-PSCH-5.6
    let near = changed(&[("3400   5100\n", "3402   5101\n")]);
    assert_eq!(nets(&near), nets(&blinker()));
    let far = changed(&[("3400   5100\n4000   5100\n", "3450   5100\n4000   5100\n")]);
    assert_eq!(nets(&far)["IN"], ["U1.1"]);
    let told = notes(&far);
    assert!(
        told.contains(&("pads.sch.loose-wire", &["R1.2 (IN)".to_owned()])),
        "{told:?}"
    );
}

/// A library as component search sites write it: with the codes of a board and pin decals that are not in the file.
const DECALS: &str = "*PADS-LIBRARY-SCH-DECALS-V9*

TIMER            0 0 100 10 100 10 1 1 0 3 0
TIMESTAMP 2026.01.01.00.00.00
\"Default Font\"
\"Default Font\"
350 250 0 8 100 10
REF-DES
CLOSED 5 10 0 -1
200 200
800 200
800 -200
200 -200
200 200
T0 0 0 0 140 20 0 2 230 0 0 16 PIN
P-520 0 0 2 -80 0 0 2 0
T1000 0 0 2 140 20 0 2 230 0 0 16 PIN
P-520 0 0 2 -80 0 0 2 0
T500 400 90 4 140 20 0 2 230 0 0 16 PIN
P-520 0 0 2 -80 0 0 2 0

*END*
";

const PART_TYPES: &str = "*PADS-LIBRARY-PART-TYPES-V9*

NE555 SO8:DIP8 I ANA 7 1 0 0 0
TIMESTAMP 2026.01.01.00.00.00
\"Description\" A timer
GATE 1 3 0
TIMER
1 0 G GND
3 0 S OUT
8 0 P VCC

DUAL SO14 I ANA 7 2 0 0 0
TIMESTAMP 2026.01.01.00.00.00
GATE 1 1 0
TIMER
1 0 L A
GATE 1 2 0
OTHER
2 0 L B
3 0 S \\Q\\

*END*
";

#[test]
fn a_library_of_decals_has_symbols() {
    // LG-PSCH-6.1
    let design = read_any("timer.c", DECALS.as_bytes()).unwrap();
    assert_eq!(notes(&design), []);
    let [timer] = design.symbols.as_slice() else {
        panic!("one symbol");
    };
    assert_eq!(timer.lib_id, "TIMER");
    let pins: Vec<_> = timer
        .pins
        .iter()
        .map(|pin| (pin.position, pin.direction as i32, pin.length))
        .collect();
    let lead = mil(200.0);
    assert_eq!(
        pins,
        [
            (mils(0, 0), 0, lead),
            (mils(1000, 0), 180, lead),
            (mils(500, 400), 270, lead),
        ]
    );
    assert_eq!(timer.graphics[0].stroke.dash, Dash::Solid);
}

#[test]
fn a_library_of_part_types_has_units() {
    // LG-PSCH-6.2
    let both = format!("{DECALS}{PART_TYPES}");
    let design = read_any("timer.p", both.as_bytes()).unwrap();
    let [timer, dual] = design.symbols.as_slice() else {
        panic!("two symbols");
    };
    assert_eq!(timer.lib_id, "NE555");
    assert_eq!(timer.footprint.as_deref(), Some("SO8"));
    assert_eq!(timer.alternate_footprints, ["DIP8"]);
    let pins: Vec<_> = timer
        .pins
        .iter()
        .map(|pin| (pin.number.as_str(), pin.name.as_str(), pin.electrical))
        .collect();
    let power = PinElectrical::PowerIn;
    assert_eq!(
        pins,
        [
            ("1", "GND", power),
            ("3", "OUT", PinElectrical::Output),
            ("8", "VCC", power),
        ]
    );
    assert!(timer.pins[1].show_name && timer.pins[1].show_number);
    assert_eq!(dual.unit_count, 2);
    // The second gate names a decal that is not there: its pins stand at a plain box.
    let second = &dual.other_units[0];
    assert_eq!(second.pins.len(), 2);
    assert_eq!(second.pins[1].name, "~{Q}");
    assert_eq!(second.graphics.len(), 1);
    assert_eq!(
        notes(&design),
        [("pads.lib.missing-decal", &["DUAL OTHER".to_owned()][..])]
    );
}

#[test]
fn old_part_types_have_all_pins_on_a_line() {
    // LG-PSCH-6.2
    let old = "*PADS-LIBRARY-PART-TYPES-V5*\n\nLM358 SO8 I ANA 7 2 0 0 0\nG:OPA:OPB 1 3\n\
        1.0.S.OUT 2.1.L.IN- 3.1.L.IN+\nG:OPA 1 3\n7.0.S.OUT 6.1.L.IN-\n5.1.L.IN+\n\n*END*\n";
    let design = read_any("lm358.p", old.as_bytes()).unwrap();
    let symbol = &design.symbols[0];
    let numbers = |pins: &[ecad_model::schematic::Pin]| -> Vec<String> {
        pins.iter().map(|pin| pin.number.clone()).collect()
    };
    assert_eq!(numbers(&symbol.pins), ["1", "2", "3"]);
    assert_eq!(numbers(&symbol.other_units[0].pins), ["7", "6", "5"]);
}

#[test]
fn damaged_text_files_do_not_panic() {
    // LG-PSCH-1.5
    for end in (0..BLINKER.len()).step_by(61) {
        if let Ok(design) = read_any("cut.txt", &BLINKER[..end]) {
            assert!(schematic(&design).sheets.len() <= 2);
        }
    }
    let mut bytes = BLINKER.to_vec();
    for at in (100..bytes.len()).step_by(37) {
        let end = (at + 3).min(bytes.len());
        bytes[at..end].copy_from_slice(&b"9-*"[..end - at]);
        assert!(read_any("hit.txt", &bytes).is_ok(), "{at}");
        bytes[at..end].copy_from_slice(&BLINKER[at..end]);
    }
}

#[test]
fn absurd_numbers_do_no_harm() {
    // LG-PSCH-1.5
    let design = changed(&[
        ("5000   5000", "99999999999999999999   -1e300"),
        ("CLOSED 5 ", "CLOSED 4000000000 "),
        ("GATE 1 3 1", "GATE 99999999 88888888 1"),
        ("4600   5000", "NaN   inf"),
    ]);
    assert_eq!(schematic(&design).sheets.len(), 2);
}

#[test]
fn a_decal_that_is_placed_too_often_is_left_out() {
    // LG-PSCH-3.7
    let mut text = String::from("*PADS-LOGIC-V9.0*\n*SHT* 1 A -1 $$$NONE\n*CAEDECAL*\n\n");
    text.push_str("BIG 0 0 100 10 100 10 0 1 0 0 0\nOPEN 50000 10 255\n");
    text.push_str(&"0 0\n10 10\n".repeat(25_000));
    text.push_str("\n*PART*\n\n");
    for index in 0..200 {
        writeln!(text, "X{index} BIG 0 0 0 0 100 10 100 10 0 0 0 0 0 0\n").unwrap();
    }
    text.push_str("*END*\n");
    let design = read_any("big.txt", text.as_bytes()).unwrap();
    let symbols = &sheet(&design, 0).symbols;
    assert_eq!(symbols.len(), 200);
    let drawn = symbols.iter().filter(|s| !s.graphics.is_empty()).count();
    assert_eq!(drawn, 79);
    assert_eq!(
        notes(&design).last(),
        Some(&("pads.sch.too-large", &["BIG".to_owned()][..]))
    );
}

#[test]
fn a_text_can_look_like_a_section() {
    // LG-PSCH-1.4
    let text = "*PADS-LOGIC-V9.0*\n*SHT* 1 A -1 $$$NONE\n*TEXT*\n100 100 0 0 100 10\n*DNP*\n\
        100 300 0 0 100 10\nSecond\n*END*\n";
    let design = read_any("a.txt", text.as_bytes()).unwrap();
    let texts = sheet(&design, 0).texts.iter();
    let shown: Vec<_> = texts.map(|t| t.text.as_str()).collect();
    assert_eq!(shown, ["*DNP*", "Second"]);
    assert_eq!(
        notes(&design).len(),
        1,
        "only the paper: {:?}",
        notes(&design)
    );
}

#[test]
fn remarks_are_comments_only_between_records() {
    // LG-PSCH-1.4
    let text = b"*PADS-LOGIC-V9.0*\r\n*SHT* 1 A -1 $$$NONE\r\n*TEXT*\r\n\
        *REMARK* Columns\r\n100 100 0 0 100 10\r\nFirst\r\n\
        *REMARK* More columns\r\n100 300 0 0 100 10\r\n*REMARK* REV A\r\n*END*\r\n";
    let design = read_any("a.txt", text).unwrap();
    let texts = &sheet(&design, 0).texts;
    assert_eq!(texts.len(), 2);
    assert_eq!(texts[0].text, "First");
    assert_eq!(texts[1].text, "*REMARK* REV A");
    assert_eq!(texts[1].position, mils(100, 300));
    assert!(!support::has_code(&design, "pads.sch.truncated"));
    assert!(!support::has_code(&design, "pads.sch.section"));
}

#[test]
fn names_of_sheets_can_have_spaces_and_numbers() {
    // LG-PSCH-2.1, LG-PSCH-2.4
    let titles = [
        "1 Main 1 Board -1 $$$NONE",
        "2 PWR 3 1 Main 1 Board",
        "3 IO 2 PWR 3",
        "4 Lost Sheet 9 Not Here",
        "5 $$$ONE 0",
        "6 Plain",
    ];
    let sheets = titles.join("\n*SHT* ");
    let text = format!("*PADS-LOGIC-V9.0*\n*SHT* {sheets}\n*END*\n");
    let design = read_any("a.txt", text.as_bytes()).unwrap();
    let names: Vec<_> = schematic(&design)
        .sheets
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    let expected = [
        "Main 1 Board",
        "PWR 3",
        "IO",
        "Lost Sheet",
        "Sheet 5",
        "Plain",
    ];
    assert_eq!(names, expected);
    let below = [
        "PWR 3 below Main 1 Board",
        "IO below PWR 3",
        "Lost Sheet below 9",
    ];
    let told = notes(&design)
        .into_iter()
        .find(|(code, _)| *code == "pads.sch.hierarchy");
    assert_eq!(told.unwrap().1, below);
}

#[test]
fn a_net_name_is_a_label_on_a_wire_that_was_moved() {
    // LG-PSCH-5.4, LG-PSCH-5.6
    let near = changed(&[("2000   5100\n3000   5100\n", "2003   5103\n3003   5103\n")]);
    let labels = |design: &Design| -> Vec<Point> {
        let labels = sheet(design, 0).labels.iter();
        let shown = labels.filter(|l| l.text.text == "SIG" && l.text.visible);
        shown.map(|l| l.text.position).collect()
    };
    assert_eq!(labels(&near), labels(&blinker()));
}

#[test]
fn a_net_name_can_stand_beside_a_tie_dot() {
    // LG-PSCH-5.4
    let named = |dot: &str| {
        changed(&[(
            "CLK          @@@O2        250 ",
            &format!("CLK          {dot}        250 "),
        )])
    };
    let design = named("@@@D0");
    let mut labels = sheet(&design, 0).labels.iter();
    let label = labels.find(|l| l.text.text == "CLK" && l.text.visible);
    assert_eq!(label.map(|l| l.text.position), Some(mils(5250, 5000)));
    assert_eq!(nets(&design), nets(&blinker()));
    let lost = named("@@@D7");
    assert!(notes(&lost).contains(&("pads.sch.loose-name", &["CLK (@@@D7)".to_owned()])));
}

#[test]
fn old_decals_start_with_any_piece_or_a_terminal() {
    // LG-PSCH-6.1
    let decal = |name: &str, counts: &str, rest: &str| {
        format!("{name} 0 0 100 10 100 10 0 {counts} 0\n{rest}\n")
    };
    let line = "COPOPN 2 10 0\n0 0\n100 0\n";
    let circle = "COPCIR 2 10 0\n0 0\n100 0\n";
    let pin = "T0 0 0 0 0 0 0 0 0 0 0 0 PIN\n";
    let decals = [
        decal("LINE", "1 0 0", line),
        decal("ROUND", "1 0 0", circle),
        decal("PINS", "0 0 1", pin),
    ];
    let text = format!("*PADS-LIBRARY-SCH-DECALS-V5*\n\n{}*END*\n", decals.concat());
    let design = read_any("old.c", text.as_bytes()).unwrap();
    let found: Vec<_> = design
        .symbols
        .iter()
        .map(|s| (s.graphics.len(), s.pins.len()))
        .collect();
    assert_eq!(found, [(1, 0), (1, 0), (0, 1)]);
}

#[test]
fn each_pin_of_a_connector_is_a_unit() {
    // LG-PSCH-6.2
    let text = "*PADS-LIBRARY-PART-TYPES-V9*\n\nHEADER HDR3 I CON 1 1 0 0 1\nTIMESTAMP 2026.01.01.00.00.00\n\
        CONN 2 3\nPINL L\nPINS S\n1 0 L IN\n2 0 S OUT\n3 0 L\n\n*END*\n\
        *PADS-LIBRARY-SCH-DECALS-V9*\n\nPINL 0 0 100 10 100 10 0 0 0 1 0\n\"Default Font\"\n\"Default Font\"\n\
        T0 0 0 0 0 0 0 0 0 0 0 0 PIN\n\nPINS 0 0 100 10 100 10 0 0 0 1 0\n\"Default Font\"\n\"Default Font\"\n\
        T50 0 0 0 0 0 0 0 0 0 0 0 PIN\n\n*END*\n";
    let design = read_any("header.p", text.as_bytes()).unwrap();
    assert_eq!(notes(&design), []);
    let [header] = design.symbols.as_slice() else {
        panic!("one symbol");
    };
    assert_eq!(header.unit_count, 3);
    let units = std::iter::once(&header.pins).chain(header.other_units.iter().map(|u| &u.pins));
    let pins: Vec<_> = units
        .flatten()
        .map(|p| (p.number.as_str(), p.name.as_str(), p.position))
        .collect();
    let expected = [
        ("1", "IN", mils(0, 0)),
        ("2", "OUT", mils(50, 0)),
        ("3", "", mils(0, 0)),
    ];
    assert_eq!(pins, expected);
}
