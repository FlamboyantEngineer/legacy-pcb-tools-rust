//! Reads Capture designs and libraries and compares them with what their projects say about them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use ecad_model::geometry::{Dash, Fill, Point, Shape, mil};
use ecad_model::schematic::{FieldRole, LabelKind, Pin, SchSymbol, Sheet};
use ecad_model::{Design, Severity};
use legacy_pcb_tools::{Error, FileKind, identify, read_any};

fn bytes(name: &str) -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples/capture");
    std::fs::read(folder.join(name)).unwrap()
}

fn read(name: &str) -> Design {
    read_any(name, &bytes(name)).unwrap()
}

fn sheet(design: &Design) -> &Sheet {
    let schematic = design.schematic.as_ref().unwrap();
    schematic.sheets.first().unwrap()
}

fn part<'a>(symbols: &'a [SchSymbol], name: &str) -> &'a SchSymbol {
    symbols.iter().find(|s| s.lib_id == name).unwrap()
}

/// A point in units of a hundredth of an inch, Y up.
fn at(x: i64, y: i64) -> Point {
    Point::new(x * mil(10.0), y * mil(10.0))
}

#[test]
fn a_file_is_known_by_its_content() {
    // LG-CAPTURE-1.1
    let data = bytes("0000.OLB");
    assert_eq!(identify("any.name", &data), Some(FileKind::CaptureDesign));
    let design = read("0000.OLB");
    assert_eq!(design.source.generator.as_deref(), Some("OrCAD Capture"));
    assert_eq!(design.source.version.as_deref(), Some("3.2"));
}

#[test]
fn drawings_have_the_points_and_the_lines_of_the_library() {
    // LG-CAPTURE-3.1, LG-CAPTURE-3.2: the numbers are those of the XML files beside the libraries.
    let shape = |name: &str| {
        let design = read(name);
        let symbol = design.symbols.first().unwrap().clone();
        symbol.graphics.first().unwrap().clone()
    };
    let line = shape("0000.OLB");
    let (start, end) = (at(10, -20), at(20, -40));
    assert_eq!(line.shape, Shape::Line { start, end });
    assert_eq!(line.stroke.dash, Dash::DashDot);
    let rectangle = shape("0002.OLB");
    let (min, max) = (at(20, -62), at(30, -12));
    let corner_radius = 0;
    let expected = Shape::Rect {
        min,
        max,
        corner_radius,
    };
    assert_eq!(rectangle.shape, expected);
    assert_eq!(rectangle.stroke.dash, Dash::Dash);
    let ellipse = shape("0003.OLB");
    let expected = Shape::Ellipse {
        center: at(25, -25),
        radius_x: mil(150.0),
        radius_y: mil(50.0),
        rotation: 0.0,
    };
    assert_eq!(ellipse.shape, expected);
    assert_eq!(ellipse.fill, Fill::Outline);
    let curve = shape("0005.OLB");
    let points = [at(10, -10), at(30, -20), at(40, -10), at(60, 0)];
    assert_eq!(curve.shape, Shape::Bezier { points });
    let corners = shape("0006.OLB");
    let points = vec![at(10, -10), at(20, -10), at(20, -20), at(30, -20)];
    assert_eq!(corners.shape, Shape::Polyline { points });
}

#[test]
fn an_arc_runs_from_its_start_to_its_end() {
    // LG-CAPTURE-3.1
    let design = read("0004.OLB");
    let graphic = &design.symbols[0].graphics[0];
    let Shape::Polyline { points } = &graphic.shape else {
        panic!("an arc of an ellipse is a chain of lines");
    };
    assert_eq!(points.first(), Some(&at(60, -20)));
    // The end is given by its direction from the centre.
    assert_eq!(points.last(), Some(&at(120, -30)));
}

#[test]
fn a_text_keeps_its_lines_and_its_font() {
    // LG-CAPTURE-3.3
    let design = read("0001.OLB");
    let texts = design.symbols[0].fields.iter();
    let mut own = texts.filter(|f| f.role == FieldRole::Other);
    let text = &own.next().unwrap().text;
    assert_eq!(text.text, "Example text\nwith line break!");
    assert_eq!(text.style.font.as_deref(), Some("Courier New"));
    assert_eq!(text.position.x, mil(280.0));
}

#[test]
fn a_bitmap_becomes_a_file_that_viewers_know() {
    // LG-CAPTURE-3.4
    let design = read("0007.OLB");
    let image = &design.symbols[0].images[0];
    assert_eq!(image.mime, "image/bmp");
    assert!(image.data.starts_with(b"BM"));
    assert_eq!((image.min, image.max), (at(20, -50), at(40, -10)));
}

#[test]
fn a_library_gives_its_parts_with_pins_and_footprints() {
    // LG-CAPTURE-2.1, LG-CAPTURE-2.2
    let design = read("avalon-parts.OLB");
    assert_eq!(design.symbols.len(), 14);
    assert!(design.schematic.is_none());
    let regulator = part(&design.symbols, "AP1117IE33G-13");
    let pins = regulator.pins.iter();
    let pins: Vec<_> = pins.map(|p| (p.number.as_str(), p.name.as_str())).collect();
    assert_eq!(
        pins,
        [("3", "VIN"), ("2", "VOUT"), ("1", "GND"), ("4", "VOUT2")]
    );
    assert_eq!(regulator.footprint.as_deref(), Some("sot224"));
    assert_eq!(regulator.designator, "U?");
    let input = &regulator.pins[0];
    assert_eq!((input.position, input.length), (at(-30, -10), mil(300.0)));
    assert!(input.direction.abs() < 1e-9);
}

#[test]
fn a_pin_without_a_length_lies_along_the_side_that_it_is_on() {
    // LG-CAPTURE-2.3
    let design = read("avalon-parts.OLB");
    let buffer = part(&design.symbols, "IDT74FCT3807APYG");
    let short: Vec<_> = buffer.pins.iter().filter(|p| p.length == 0).collect();
    assert_eq!(short.len(), 7);
    for pin in short {
        assert!(
            pin.direction.abs() < 1e-9,
            "{}: {}",
            pin.name,
            pin.direction
        );
    }
}

#[test]
fn a_part_with_several_devices_has_units() {
    // LG-CAPTURE-2.2
    let design = read("power-unit.OLB");
    assert_eq!(design.symbols.len(), 26);
    let controller = part(&design.symbols, "TM4C1230E6PM");
    assert_eq!(controller.other_units.len(), 1);
    assert_eq!(controller.other_units[0].unit, 2);
    let numbers =
        |pins: &[Pin]| -> BTreeSet<String> { pins.iter().map(|p| p.number.clone()).collect() };
    let first = numbers(&controller.pins);
    let second = numbers(&controller.other_units[0].pins);
    assert!(first.is_disjoint(&second));
    assert_eq!(first.len() + second.len(), 64);
}

#[test]
fn a_page_has_its_parts_supplies_and_title() {
    // LG-CAPTURE-4.1, LG-CAPTURE-5.1, LG-CAPTURE-5.2
    let design = read("breakout-power.DSN");
    let sheet = sheet(&design);
    assert_eq!(sheet.name, "POWER AND RESET SWITCH");
    let title = |key: &str| sheet.title_block.get(key).map(String::as_str);
    assert_eq!(title("title"), Some("POWER LED AND RESET SWITCH"));
    assert_eq!(title("date"), Some("Thursday, January 05, 2017"));
    assert_eq!(title("revision"), Some("1.0"));
    let resistor = sheet
        .symbols
        .iter()
        .find(|s| s.designator == "R17")
        .unwrap();
    assert_eq!(resistor.value, "10K");
    let shown: Vec<_> = resistor.fields.iter().filter(|f| f.text.visible).collect();
    let shown: BTreeSet<_> = shown.iter().map(|f| f.text.text.as_str()).collect();
    assert_eq!(
        shown,
        BTreeSet::from(["R17", "10K", "0402P", "63mW", "±5%"])
    );
    let supplies = sheet.symbols.iter().filter(|s| s.power && s.value == "GND");
    assert_eq!(supplies.count(), 15);
}

#[test]
fn a_page_that_is_listed_and_missing_is_told() {
    // LG-CAPTURE-1.6
    let design = read("breakout-power.DSN");
    let [note] = design.diagnostics.as_slice() else {
        panic!("{:?}", design.diagnostics);
    };
    assert_eq!(note.code, "orcad.sch.page-missing");
    assert_eq!(note.severity, Severity::Warning);
    assert_eq!(note.items, ["TEST CONNECTORS", "BOARD CONNECTOR"]);
}

/// The nets of a sheet by what touches what: a small copy of the rules that viewers have.
fn nets(sheet: &Sheet) -> BTreeMap<String, BTreeSet<String>> {
    let lines = sheet.wires.iter().map(|w| w.points.clone());
    let mut nets: Vec<(Vec<Vec<Point>>, BTreeSet<String>)> = Vec::new();
    let on = |line: &[Point], p: Point| {
        line.windows(2).any(|ends| {
            let (a, b) = (ends[0], ends[1]);
            let inside = (a.x.min(b.x)..=a.x.max(b.x)).contains(&p.x)
                && (a.y.min(b.y)..=a.y.max(b.y)).contains(&p.y);
            inside && (b.x - a.x) * (p.y - a.y) == (b.y - a.y) * (p.x - a.x)
        })
    };
    let pins = sheet.symbols.iter().filter(|s| !s.power).flat_map(|s| {
        let pins = s.pins.iter();
        pins.map(|p| (format!("{}.{}", s.designator, p.number), p.position))
    });
    let pins: Vec<_> = pins.collect();
    // Points that only have pins and labels are lines without a length.
    for line in lines.chain(pins.iter().map(|(_, p)| vec![*p, *p])) {
        let touches = |other: &Vec<Point>| {
            line.iter().any(|p| on(other, *p)) || other.iter().any(|p| on(&line, *p))
        };
        let (mut joined, rest): (Vec<_>, Vec<_>) = nets
            .into_iter()
            .partition(|(lines, _)| lines.iter().any(touches));
        let mut all: Vec<_> = joined.iter_mut().flat_map(|(l, _)| l.drain(..)).collect();
        all.push(line);
        nets = rest;
        nets.push((all, BTreeSet::new()));
    }
    let mut named: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (lines, _) in nets {
        let is_on = |p: Point| lines.iter().any(|line| on(line, p));
        let labels = sheet.labels.iter().filter(|l| is_on(l.text.position));
        // The name of a supply is stronger than one beside a wire.
        let name = labels.max_by_key(|l| l.kind == LabelKind::Power);
        let name = name.map_or("", |l| l.text.text.as_str()).to_owned();
        let pins = pins
            .iter()
            .filter(|(_, p)| is_on(*p))
            .map(|(pin, _)| pin.clone());
        named.entry(name).or_default().extend(pins);
    }
    named.retain(|_, pins| !pins.is_empty());
    named
}

#[test]
fn the_nets_are_those_of_the_netlist() {
    // LG-CAPTURE-4.2, LG-CAPTURE-4.3, LG-CAPTURE-4.4
    let list = String::from_utf8(bytes("breakout-power.nets")).unwrap();
    let expected: BTreeMap<String, BTreeSet<String>> = list
        .lines()
        .map(|line| {
            let mut words = line.split(' ').map(str::to_owned);
            (words.next().unwrap(), words.collect())
        })
        .collect();
    let design = read("breakout-power.DSN");
    let page = sheet(&design);
    let mut found = nets(page);
    // A pin that nothing meets is in no net of the netlist.
    let open = found.remove("").unwrap_or_default();
    assert!(
        open.iter().all(|pin| !list.contains(pin.as_str())),
        "{open:?}"
    );
    assert_eq!(found, expected);
    // Where three lines meet the program draws a dot. The page has 15 of them.
    assert_eq!(page.junctions.len(), 15);
}

#[test]
fn damaged_files_do_not_panic() {
    // LG-CAPTURE-6.1
    for name in [
        "0001.OLB",
        "0007.OLB",
        "avalon-parts.OLB",
        "breakout-power.DSN",
    ] {
        let whole = bytes(name);
        let steps = 60;
        for step in 0..steps {
            let len = whole.len() * step / steps;
            let result = read_any(name, &whole[..len]);
            assert!(
                result.is_ok() || matches!(result, Err(Error::Damaged(_) | Error::UnknownFormat))
            );
        }
        // A small generator, so that each run damages the same places.
        let mut state = 0x2545_F491_u32;
        let mut next = |below: usize| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as usize % below
        };
        for _ in 0..150 {
            let mut damaged = whole.clone();
            for _ in 0..12 {
                let at = next(damaged.len() - 512) + 512;
                damaged[at] = u8::try_from(next(256)).unwrap();
            }
            let design = read_any(name, &damaged);
            assert!(
                design.is_ok() || matches!(design, Err(Error::Damaged(_) | Error::UnknownFormat))
            );
        }
    }
}

#[test]
fn an_item_that_cannot_be_read_does_not_take_the_page_with_it() {
    // LG-CAPTURE-6.2
    let whole = bytes("breakout-power.DSN");
    let before = read("breakout-power.DSN");
    let name = b"\x0D\x00L_TRXFE_RESET\0";
    let places = whole.windows(name.len()).enumerate();
    let places = places.filter_map(|(at, bytes)| (bytes == name).then_some(at));
    // The name stands beside its wire and in lists of the file. Only the first is an item of the page.
    let without_name = places.filter_map(|at| {
        let mut data = whole.clone();
        data[at..at + 2].fill(0xFF);
        let design = read_any("cut.DSN", &data).ok()?;
        let mut notes = design.diagnostics.iter();
        notes.any(|n| n.code == "orcad.sch.item").then_some(design)
    });
    let designs: Vec<Design> = without_name.collect();
    assert_eq!(designs.len(), 1);
    let (before, after) = (sheet(&before), sheet(&designs[0]));
    assert_eq!(after.wires.len(), before.wires.len());
    assert_eq!(after.symbols.len(), before.symbols.len());
    assert!(after.texts.len() < before.texts.len());
}

#[test]
fn a_record_of_a_symbol_that_cannot_be_read_is_told() {
    // LG-CAPTURE-6.2: the length of a pin's name no longer fits, so the pin is lost and its symbol stays.
    let whole = bytes("avalon-parts.OLB");
    let before = read("avalon-parts.OLB");
    let told = |design: &Design| {
        let mut notes = design.diagnostics.iter();
        notes.any(|n| n.code == "orcad.lib.symbol")
    };
    assert!(!told(&before));
    let without_name = |name: &str| {
        let length = u16::try_from(name.len()).unwrap().to_le_bytes();
        let name = [&length[..], name.as_bytes(), b"\0"].concat();
        let at = whole.windows(name.len()).position(|bytes| bytes == name);
        let at = at.unwrap();
        let mut data = whole.clone();
        data[at..at + 2].fill(0xFF);
        read_any("cut.OLB", &data).unwrap()
    };
    for (symbol, name) in [(3, "Standby"), (4, "CONFIG_PI"), (12, "IN_A1"), (13, "RC7")] {
        let design = without_name(name);
        assert_eq!(design.symbols.len(), before.symbols.len());
        let pins = |design: &Design| design.symbols[symbol].pins.len();
        assert_eq!(pins(&design) + 1, pins(&before), "{name}");
        assert!(told(&design), "{name}");
    }
}
