//! Reads small EAGLE schematics written for these tests, as a user of the library does.

use std::collections::{BTreeMap, BTreeSet};

use ecad_model::Point;
use ecad_model::geometry::{Coord, Shape};
use ecad_model::schematic::{
    FieldRole, LabelKind, LabelShape, Pin, PinDecoration, PinElectrical, SchSymbol, Schematic,
    Sheet,
};
use ecad_model::{Design, Severity};
use legacy_pcb_tools::read_any;

const MM: Coord = 1_000_000;

/// A library with a resistor, a gate chip with a power gate that is placed on request, supplies and a frame.
const LIBRARY: &str = r#"<library name="own"><symbols>
<symbol name="R"><wire x1="-2.54" y1="0" x2="2.54" y2="0" width="0.254" layer="94"/>
<text x="-2.54" y="1.5" size="1.778" layer="95">&gt;NAME</text>
<text x="-2.54" y="-3.3" size="1.778" layer="96">&gt;VALUE</text>
<text x="0" y="5" size="1.778" layer="97">&gt;TOLERANCE</text>
<pin name="1" x="-5.08" y="0" visible="off" length="short" direction="pas" swaplevel="1"/>
<pin name="2" x="5.08" y="0" visible="off" length="short" direction="pas" swaplevel="1" rot="R180"/></symbol>
<symbol name="NAND"><text x="0" y="6" size="1.778" layer="95">&gt;NAME</text>
<pin name="A" x="-10.16" y="2.54" length="middle" direction="in"/>
<pin name="!B" x="-10.16" y="-2.54" length="middle" direction="in" function="dot"/>
<pin name="Y" x="10.16" y="0" length="middle" direction="out" rot="R180"/></symbol>
<symbol name="POWER"><pin name="VCC" x="0" y="7.62" direction="pwr" rot="R270"/>
<pin name="GND@1" x="0" y="-7.62" direction="pwr" rot="R90"/></symbol>
<symbol name="GND"><pin name="GND" x="0" y="2.54" visible="off" length="short" direction="sup" rot="R270"/>
<text x="-2" y="-2" size="1.778" layer="96">&gt;VALUE</text></symbol>
<symbol name="FRAME"><frame x1="0" y1="0" x2="200" y2="100" columns="4" rows="2" layer="94"/>
<text x="150" y="5" size="2" layer="94">&gt;DRAWING_NAME</text>
<text x="180" y="5" size="2" layer="94">&gt;SHEET</text></symbol>
</symbols><devicesets>
<deviceset name="R-" prefix="R" uservalue="yes"><gates><gate name="G$1" symbol="R" x="0" y="0"/></gates><devices>
<device name="0603" package="0603"><connects><connect gate="G$1" pin="1" pad="1"/><connect gate="G$1" pin="2" pad="2"/>
</connects><technologies><technology name=""><attribute name="TOLERANCE" value="1%"/></technology></technologies></device>
</devices></deviceset>
<deviceset name="74*00" prefix="IC"><description>&lt;b&gt;Quad NAND&lt;/b&gt;</description><gates>
<gate name="A" symbol="NAND" x="0" y="0" swaplevel="1"/><gate name="B" symbol="NAND" x="30" y="0" swaplevel="1"/>
<gate name="P" symbol="POWER" x="60" y="0" addlevel="request"/></gates><devices><device name="D" package="SO14"><connects>
<connect gate="A" pin="A" pad="1"/><connect gate="A" pin="!B" pad="2"/><connect gate="A" pin="Y" pad="3"/>
<connect gate="B" pin="A" pad="4"/><connect gate="B" pin="!B" pad="5"/><connect gate="B" pin="Y" pad="6"/>
<connect gate="P" pin="VCC" pad="14"/><connect gate="P" pin="GND@1" pad="7 15 16"/></connects>
<technologies><technology name="HC"/></technologies></device>
<device name="FK" package="LCC20"><connects><connect gate="A" pin="A" pad="2"/></connects></device>
<device name="PW" package="TSSOP14"><connects><connect gate="A" pin="A" pad="2"/></connects></device>
</devices></deviceset>
<deviceset name="GND" prefix="GND"><gates><gate name="1" symbol="GND" x="0" y="0"/></gates>
<devices><device name=""><technologies><technology name=""/></technologies></device></devices></deviceset>
<deviceset name="A4" prefix="FRAME"><gates><gate name="G$1" symbol="FRAME" x="0" y="0"/></gates>
<devices><device name=""/></devices></deviceset>
</devicesets></library>"#;

const PARTS: &str = r#"
<part name="R1" library="own" deviceset="R-" device="0603" value="10k"/>
<part name="R2" library="own" deviceset="R-" device="0603"/>
<part name="IC1" library="own" deviceset="74*00" device="D" technology="HC"/>
<part name="GND1" library="own" deviceset="GND" device=""/>
<part name="FRAME1" library="own" deviceset="A4" device=""/>"#;

fn file(modules: &str, parts: &str, sheets: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?><!DOCTYPE eagle SYSTEM "eagle.dtd">
<eagle version="9.6.2"><drawing><layers><layer number="97" name="Info" visible="no" active="yes"/></layers>
<schematic><libraries>{LIBRARY}</libraries><attributes><attribute name="AUTHOR" value="Ada"/></attributes>
<variantdefs><variantdef name="Lite"/></variantdefs><modules>{modules}</modules>
<parts>{parts}</parts><sheets>{sheets}</sheets></schematic></drawing></eagle>"#
    )
}

fn read(name: &str, text: &str) -> Design {
    read_any(name, text.as_bytes()).unwrap()
}

fn schematic(design: &Design) -> &Schematic {
    design.schematic.as_ref().unwrap()
}

fn codes(design: &Design) -> Vec<&str> {
    design.diagnostics.iter().map(|d| d.code.as_str()).collect()
}

fn part<'a>(sheet: &'a Sheet, designator: &str) -> &'a SchSymbol {
    let mut symbols = sheet.symbols.iter();
    symbols.find(|s| s.designator == designator).unwrap()
}

fn mm(x: f64, y: f64) -> Point {
    Point::from_f64(x * MM as f64, y * MM as f64)
}

fn is_on(p: Point, [a, b]: [Point; 2]) -> bool {
    let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    let within = |a: i64, b: i64, p: i64| p >= a.min(b) && p <= a.max(b);
    cross == 0 && within(a.x, b.x, p.x) && within(a.y, b.y, p.y)
}

/// The names that the net at a point has: those of the labels for the whole design on all wires that it hangs on.
fn net_at(sheet: &Sheet, start: Point) -> BTreeSet<String> {
    let mut reached = vec![start];
    let mut wires: Vec<[Point; 2]> = sheet
        .wires
        .iter()
        .map(|w| [w.points[0], w.points[1]])
        .collect();
    loop {
        let touches = |w: &[Point; 2]| reached.iter().any(|p| is_on(*p, *w) || w.contains(p));
        let (new, left): (Vec<_>, Vec<_>) = wires.into_iter().partition(touches);
        wires = left;
        if new.is_empty() {
            break;
        }
        for wire in new {
            reached.extend(wire);
            reached.extend(
                sheet
                    .labels
                    .iter()
                    .map(|l| l.text.position)
                    .filter(|p| is_on(*p, wire)),
            );
        }
    }
    let labels = sheet.labels.iter().filter(|l| {
        matches!(l.kind, LabelKind::Global | LabelKind::Power) && reached.contains(&l.text.position)
    });
    labels.map(|l| l.text.text.clone()).collect()
}

/// The net list of the design: the pads on each net, as `part.pad`.
fn nets(design: &Design) -> BTreeMap<String, BTreeSet<String>> {
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for sheet in &schematic(design).sheets {
        for symbol in sheet.symbols.iter().filter(|s| !s.power) {
            for pin in &symbol.pins {
                let names = match &pin.hidden_net {
                    Some(net) => [net.clone()].into(),
                    None => net_at(sheet, pin.position),
                };
                assert!(names.len() <= 1, "{} is on {names:?}", symbol.designator);
                for name in names {
                    let pads = pin.pad_numbers.iter();
                    let pads = pads.map(|pad| format!("{}.{pad}", symbol.designator));
                    found.entry(name).or_default().extend(pads);
                }
            }
        }
    }
    found
}

fn expected(nets: &[(&str, &[&str])]) -> BTreeMap<String, BTreeSet<String>> {
    let pads = |pads: &[&str]| pads.iter().map(|&p| p.to_owned()).collect();
    nets.iter()
        .map(|(n, p)| ((*n).to_owned(), pads(p)))
        .collect()
}

/// Two sheets that share nets by name only.
fn two_sheets() -> String {
    file(
        "",
        PARTS,
        r#"<sheet><description>Input</description><plain>
<text x="1" y="2" size="2.54" layer="91" align="center">One&#10;two</text>
<wire x1="0" y1="0" x2="10" y2="0" width="0.3" layer="97"/></plain><instances>
<instance part="FRAME1" gate="G$1" x="0" y="0"/>
<instance part="R1" gate="G$1" x="20" y="20" rot="MR90"/>
<instance part="IC1" gate="A" x="50" y="20"/>
<instance part="GND1" gate="1" x="17.46" y="10"/></instances>
<busses><bus name="D[0..7]"><segment><wire x1="0" y1="50" x2="60" y2="50" width="0.762" layer="92"/>
<label x="10" y="50" size="1.778" layer="95"/></segment></bus></busses><nets>
<net name="SIG" class="0"><segment><pinref part="IC1" gate="A" pin="A"/><wire x1="39.84" y1="22.54" x2="20" y2="25.08" width="0.15" layer="91"/>
<pinref part="R1" gate="G$1" pin="2"/><label x="30" y="30" size="1.778" layer="95" xref="yes" rot="R180"/></segment></net>
<net name="N$1"><segment><pinref part="IC1" gate="A" pin="Y"/><wire x1="60.16" y1="20" x2="80" y2="20" width="0.15" layer="91"/></segment>
<segment><wire x1="70" y1="40" x2="80" y2="40" width="0.15" layer="91"/><wire x1="80" y1="40" x2="80" y2="45" width="0.15" layer="91"/>
<junction x="80" y="40"/><label x="70" y="40" size="1.778" layer="95"/></segment></net>
<net name="GND"><segment><pinref part="GND1" gate="1" pin="GND"/><wire x1="17.46" y1="12.54" x2="20" y2="14.92" width="0.15" layer="91"/>
<pinref part="R1" gate="G$1" pin="1"/></segment></net></nets></sheet>
<sheet><instances><instance part="IC1" gate="B" x="50" y="20"/><instance part="R2" gate="G$1" x="80" y="20" smashed="yes">
<attribute name="NAME" x="70" y="30" size="1.27" layer="95" rot="R90"/><attribute name="VALUE" x="90" y="30" size="1.27" layer="96" display="off"/></instance></instances><nets>
<net name="SIG"><segment><pinref part="IC1" gate="B" pin="A"/><wire x1="39.84" y1="22.54" x2="30" y2="22.54" width="0.15" layer="91"/></segment></net>
<net name="N$1"><segment><pinref part="IC1" gate="B" pin="!B"/><wire x1="39.84" y1="17.46" x2="30" y2="17.46" width="0.15" layer="91"/></segment></net>
<net name="OUT"><segment><pinref part="IC1" gate="B" pin="Y"/><pinref part="R2" gate="G$1" pin="1"/>
<wire x1="60.16" y1="20" x2="74.92" y2="20" width="0.15" layer="91"/></segment></net></nets></sheet>"#,
    )
}

#[test]
fn a_schematic_says_what_it_is() {
    // LG-ESCH-1.1
    let design = read("folder/Clock.sch", &two_sheets());
    assert_eq!(design.source.generator.as_deref(), Some("EAGLE"));
    assert_eq!(design.source.version.as_deref(), Some("9.6.2"));
    let sheets = &schematic(&design).sheets;
    let names: Vec<_> = sheets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Input", "Sheet 2"]);
    let block = &sheets[1].title_block;
    assert_eq!(block["title"], "Clock");
    assert_eq!(block["drawn_by"], "Ada");
    assert_eq!(
        (&*block["sheet_number"], &*block["sheet_count"]),
        ("2", "2")
    );
}

#[test]
fn nets_join_by_name_on_all_sheets() {
    // LG-ESCH-5.1, LG-ESCH-5.2: no label is drawn for most of these, and the power gate is on no sheet.
    let design = read("clock.sch", &two_sheets());
    let wanted = expected(&[
        ("SIG", &["IC1.1", "R1.2", "IC1.4"]),
        ("N$1", &["IC1.3", "IC1.5"]),
        ("GND", &["R1.1", "IC1.7", "IC1.15", "IC1.16"]),
        ("OUT", &["IC1.6", "R2.1"]),
        ("VCC", &["IC1.14"]),
    ]);
    assert_eq!(nets(&design), wanted);
    assert_eq!(codes(&design), ["eagle.sch.implied-power"]);
    assert_eq!(design.diagnostics[0].severity, Severity::Info);
}

#[test]
fn gates_are_units_of_one_part() {
    // LG-ESCH-2.1, LG-ESCH-2.2, LG-ESCH-2.3
    let design = read("clock.sch", &two_sheets());
    let sheets = &schematic(&design).sheets;
    let (a, b) = (part(&sheets[0], "IC1"), part(&sheets[1], "IC1"));
    assert_eq!((a.unit, b.unit, a.unit_count), (1, 2, 3));
    assert_eq!(a.value, "74HC00D");
    assert_eq!(a.lib_id, "own:74HC00D");
    assert_eq!(a.footprint.as_deref(), Some("SO14"));
    assert_eq!(a.properties["description"], "Quad NAND");
    // The gate that is on no sheet has its pins on the first one that is.
    let hidden: Vec<_> = a.pins.iter().filter(|p| p.hidden).collect();
    assert_eq!(hidden.len(), 2);
    assert_eq!(hidden[1].number, "7*3");
    assert_eq!(hidden[1].name, "GND");
    assert!(b.pins.iter().all(|p| !p.hidden));
    // A value that the user has yet to give stays empty.
    assert_eq!(part(&sheets[0], "R1").value, "10k");
    assert_eq!(part(&sheets[1], "R2").value, "");
}

#[test]
fn pins_keep_their_kind_and_place() {
    // LG-ESCH-4.1, LG-ESCH-4.2, LG-ESCH-3.1
    let design = read("clock.sch", &two_sheets());
    let sheet = &schematic(&design).sheets[0];
    let pins = &part(sheet, "IC1").pins;
    let look = |p: &Pin| (p.number.clone(), p.name.clone(), p.electrical, p.decoration);
    let input = PinElectrical::Input;
    assert_eq!(
        look(&pins[0]),
        ("1".into(), "A".into(), input, PinDecoration::Line)
    );
    assert_eq!(
        look(&pins[1]),
        ("2".into(), "~{B}".into(), input, PinDecoration::Inverted)
    );
    assert_eq!(pins[0].position, mm(39.84, 22.54));
    assert_eq!((pins[0].direction, pins[2].direction), (0.0, 180.0));
    assert_eq!(pins[0].length, 5_080_000);
    // A quarter turn, then the mirror image: pin 1 stays below.
    let resistor = part(sheet, "R1");
    assert_eq!(resistor.pins[0].position, mm(20.0, 14.92));
    assert_eq!(resistor.pins[0].direction, 90.0);
    assert!(!resistor.pins[0].show_number && !resistor.pins[0].show_name);
    assert!(resistor.mirror_y);
}

#[test]
fn a_supply_symbol_names_its_net() {
    // LG-ESCH-4.3
    let design = read("clock.sch", &two_sheets());
    let sheet = &schematic(&design).sheets[0];
    let supply = part(sheet, "GND1");
    assert!(supply.power && supply.exclude_from_bom && supply.exclude_from_board);
    let power = |l: &&ecad_model::schematic::NetLabel| l.kind == LabelKind::Power;
    let label = sheet.labels.iter().find(power).unwrap();
    assert_eq!((&*label.text.text, label.text.visible), ("GND", false));
    assert_eq!(label.text.position, supply.pins[0].position);
}

#[test]
fn texts_beside_a_symbol_show_its_values() {
    // LG-ESCH-4.4, LG-ESCH-4.5
    let design = read("clock.sch", &two_sheets());
    let sheets = &schematic(&design).sheets;
    let field = |s: &SchSymbol, role: &FieldRole| {
        let found = s.fields.iter().find(|f| f.role == *role).unwrap();
        found.text.clone()
    };
    let name = field(part(&sheets[0], "IC1"), &FieldRole::Reference);
    assert_eq!((&*name.text, name.visible), ("IC1A", true));
    // The layer of this one is hidden.
    let tolerance = part(&sheets[0], "R1")
        .fields
        .iter()
        .find(|f| f.name == "TOLERANCE")
        .unwrap();
    assert_eq!(
        (&*tolerance.text.text, tolerance.text.visible),
        ("1%", false)
    );
    let smashed = part(&sheets[1], "R2");
    let name = field(smashed, &FieldRole::Reference);
    assert_eq!((name.position, name.rotation), (mm(70.0, 30.0), 90.0));
    assert_eq!(name.style.height, 1_270_000);
    assert!(!field(smashed, &FieldRole::Value).visible);
}

#[test]
fn a_label_with_a_reference_is_a_flag() {
    // LG-ESCH-5.5
    let design = read("clock.sch", &two_sheets());
    let sheet = &schematic(&design).sheets[0];
    let shown: Vec<_> = sheet.labels.iter().filter(|l| l.text.visible).collect();
    let flag = shown.iter().find(|l| l.text.text == "SIG").unwrap();
    assert_eq!(flag.kind, LabelKind::Global);
    assert_eq!(flag.text.position, mm(30.0, 30.0));
    let Shape::Polygon(outline) = &flag.graphics[0].shape else {
        panic!("the flag is no polygon");
    };
    // Turned by half a turn, it runs to the left of its tip.
    let corners = outline.outline.flatten(1_000.0);
    assert!(corners.iter().all(|p| p.x <= 30 * MM));
    let plain = shown.iter().find(|l| l.text.text == "N$1").unwrap();
    assert_eq!((plain.kind, plain.graphics.len()), (LabelKind::Local, 0));
    assert_eq!(plain.text.position, mm(70.0, 40.0));
}

#[test]
fn a_sheet_shows_its_drawing_and_busses() {
    // LG-ESCH-6.2, LG-ESCH-6.5, LG-ESCH-5.6
    let design = read("clock.sch", &two_sheets());
    let sheet = &schematic(&design).sheets[0];
    assert_eq!(sheet.graphics.len(), 0, "its layer is hidden");
    assert_eq!(sheet.texts[0].text, "One\ntwo");
    assert_eq!(sheet.buses[0].points, [mm(0.0, 50.0), mm(60.0, 50.0)]);
    assert!(
        sheet
            .labels
            .iter()
            .any(|l| l.text.text == "D[0..7]" && l.text.visible)
    );
    assert_eq!(sheet.junctions[0].position, mm(80.0, 40.0));
    let frame = part(sheet, "FRAME1");
    let texts: Vec<_> = frame.fields.iter().map(|f| f.text.text.as_str()).collect();
    assert!(texts.contains(&"clock") && texts.contains(&"1/2"));
    for zone in ["1", "4", "A", "B"] {
        assert_eq!(
            texts.iter().filter(|t| **t == zone).count(),
            2,
            "zone {zone}"
        );
    }
    // Four sides, four inner ones, three lines for the columns and one for the rows on both sides.
    assert_eq!(frame.graphics.len(), 16);
}

#[test]
fn a_wire_over_a_foreign_pin_does_not_connect() {
    // LG-ESCH-5.4
    let text = file(
        "",
        PARTS,
        r#"<sheet><instances><instance part="R1" gate="G$1" x="20" y="20"/><instance part="R2" gate="G$1" x="50" y="20"/></instances><nets>
<net name="A"><segment><wire x1="0" y1="20" x2="70" y2="20" width="0.15" layer="91"/><pinref part="R1" gate="G$1" pin="1"/></segment></net>
<net name="B"><segment><pinref part="R1" gate="G$1" pin="2"/></segment></net></nets></sheet>"#,
    );
    let design = read("clock.sch", &text);
    assert_eq!(
        nets(&design),
        expected(&[("A", &["R1.1"]), ("B", &["R1.2"])])
    );
    let pin = &part(&schematic(&design).sheets[0], "R2").pins[0];
    let moved = pin.position - mm(44.92, 20.0);
    assert!(moved.x.abs() <= 2 && moved.y.abs() <= 2 && moved != Point::ZERO);
}

#[test]
fn a_module_of_many_sheets_counts_with_all_of_them() {
    // LG-ESCH-9.1, LG-ESCH-7.5
    let module = |name: &str, sheets: usize| {
        let sheets = "<sheet/>".repeat(sheets);
        format!(r#"<module name="{name}" dx="1" dy="1"><sheets>{sheets}</sheets></module>"#)
    };
    let uses = |module: &str, count: usize| {
        let inst = |i| format!(r#"<moduleinst name="{module}{i}" module="{module}" x="0" y="0"/>"#);
        (0..count).map(inst).collect::<String>()
    };
    let modules = module("MANY", 600) + &module("ONE", 1);
    let instances = uses("MANY", 30) + &uses("ONE", 1);
    let sheet = format!("<sheet><moduleinsts>{instances}</moduleinsts></sheet>");
    let design = read("top.sch", &file(&modules, "", &sheet));
    assert_eq!(codes(&design), ["eagle.sch.too-many-modules"]);
    let sheets = &schematic(&design).sheets;
    assert_eq!(sheets.len(), 1 + 3 * 600 + 1);
    // An instance without its sheets is one box.
    assert_eq!(sheets[0].sheet_symbols.len(), 3 * 600 + 27 + 1);
}

#[test]
fn parts_in_nested_modules_have_names_of_their_own() {
    // LG-ESCH-7.3
    let part = r#"<parts><part name="R1" library="own" deviceset="R-" device="0603"/></parts>"#;
    let shown = r#"<instances><instance part="R1" gate="G$1" x="20" y="20"/></instances>"#;
    let inner = format!(
        r#"<module name="IN" dx="1" dy="1">{part}<sheets><sheet>{shown}</sheet></sheets></module>"#
    );
    let outer = r#"<module name="OUT" dx="1" dy="1"><sheets><sheet><moduleinsts>
        <moduleinst name="X" module="IN" x="0" y="0"/><moduleinst name="Y" module="IN" offset="10" x="0" y="0"/>
        </moduleinsts></sheet></sheets></module>"#;
    let sheet = r#"<sheet><moduleinsts><moduleinst name="A" module="OUT" offset="100" x="0" y="0"/>
        <moduleinst name="B" module="OUT" offset="200" x="0" y="0"/><moduleinst name="C" module="OUT" x="0" y="0"/>
        <moduleinst name="D" module="OUT" x="0" y="0"/></moduleinsts></sheet>"#;
    let design = read("top.sch", &file(&(inner + outer), "", sheet));
    let symbols = schematic(&design).sheets.iter().flat_map(|s| &s.symbols);
    let names: Vec<_> = symbols.map(|s| s.designator.as_str()).collect();
    let expected = [
        "A:X:R1", "R111", "B:X:R1", "R211", "C:X:R1", "C:R11", "D:X:R1", "D:R11",
    ];
    assert_eq!(names, expected);
}

/// A module in a module, each used twice, with parts numbered by path and by offset.
fn modules() -> String {
    let inner = r#"<module name="LOAD" dx="20" dy="10"><ports><port name="IN" side="left" coord="0" direction="in"/></ports>
<parts><part name="R1" library="own" deviceset="R-" device="0603"/></parts><sheets><sheet><instances>
<instance part="R1" gate="G$1" x="20" y="20"/></instances><nets><net name="IN"><segment><pinref part="R1" gate="G$1" pin="1"/>
<wire x1="14.92" y1="20" x2="5" y2="20" width="0.15" layer="91"/><label x="5" y="20" size="1.778" layer="95" xref="yes"/></segment></net>
<net name="MID"><segment><pinref part="R1" gate="G$1" pin="2"/></segment></net></nets></sheet></sheets></module>"#;
    let outer = r#"<module name="PAIR" dx="20" dy="10"><ports><port name="BUS" side="left" coord="0" direction="io"/></ports>
<parts/><sheets><sheet><moduleinsts><moduleinst name="X" module="LOAD" x="50" y="50"/><moduleinst name="Y" module="LOAD" x="50" y="80" rot="R90"/></moduleinsts>
<nets><net name="BUS"><segment><portref moduleinst="X" port="IN"/><wire x1="34.92" y1="50" x2="20" y2="50" width="0.15" layer="91"/></segment>
<segment><portref moduleinst="Y" port="IN"/></segment></net></nets></sheet></sheets></module>"#;
    file(
        &format!("{inner}{outer}"),
        PARTS,
        r#"<sheet><moduleinsts><moduleinst name="P" module="PAIR" x="0" y="0"/><moduleinst name="Q" module="LOAD" offset="100" x="80" y="0"/></moduleinsts>
<instances><instance part="R1" gate="G$1" x="20" y="60"/></instances><nets>
<net name="DRIVE"><segment><portref moduleinst="P" port="BUS"/><wire x1="-15.08" y1="0" x2="-30" y2="0" width="0.15" layer="91"/></segment>
<segment><pinref part="R1" gate="G$1" pin="1"/></segment></net></nets></sheet>"#,
    )
}

#[test]
fn module_instances_have_sheets_and_names_of_their_own() {
    // LG-ESCH-7.1, LG-ESCH-7.2
    let design = read("top.sch", &modules());
    let wanted = expected(&[
        ("DRIVE", &["R1.1", "P:X:R1.1", "P:Y:R1.1"]),
        ("P:X:MID", &["P:X:R1.2"]),
        ("P:Y:MID", &["P:Y:R1.2"]),
        ("Q:IN", &["R101.1"]),
        ("Q:MID", &["R101.2"]),
    ]);
    assert_eq!(nets(&design), wanted);
    let sheets = &schematic(&design).sheets;
    let names: Vec<_> = sheets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["top", "P", "Q", "P:X", "P:Y"]);
    assert_eq!(schematic(&design).instances.len(), 5);
    assert_eq!(codes(&design), [""; 0]);
}

#[test]
fn a_module_instance_is_a_sheet_symbol_with_ports() {
    // LG-ESCH-7.4
    let design = read("top.sch", &modules());
    let sheets = &schematic(&design).sheets;
    let pair = &sheets[0].sheet_symbols[0];
    assert_eq!((pair.name.as_str(), pair.position), ("P", mm(-10.0, 5.0)));
    assert_eq!((pair.size.width, pair.size.height), (20 * MM, 10 * MM));
    let port = &pair.pins[0];
    assert_eq!(
        (&*port.text.text, port.text.position),
        ("BUS", mm(-10.0, 0.0))
    );
    assert_eq!(port.shape, LabelShape::Bidirectional);
    // Turned by a quarter, the left side is the lower one.
    let turned = &sheets[1].sheet_symbols[1];
    assert_eq!(turned.pins[0].text.position, mm(50.0, 70.0));
    assert_eq!((turned.size.width, turned.size.height), (10 * MM, 20 * MM));
    assert_eq!(pair.file_name, sheets[1].file_name);
}

#[test]
fn a_module_that_is_missing_or_holds_itself_ends() {
    // LG-ESCH-7.5, LG-ESCH-9.1
    let module = r#"<module name="LOOP" dx="20" dy="10"><sheets><sheet><moduleinsts><moduleinst name="I" module="LOOP" x="0" y="0"/></moduleinsts></sheet></sheets></module>"#;
    let sheet = r#"<sheet><moduleinsts><moduleinst name="A" module="LOOP" x="0" y="0"/><moduleinst name="B" module="GONE" x="0" y="0"/></moduleinsts></sheet>"#;
    let design = read("top.sch", &file(module, "", sheet));
    assert_eq!(schematic(&design).sheets.len(), 2);
    assert_eq!(
        codes(&design),
        ["eagle.sch.missing-module", "eagle.sch.module-in-itself"]
    );
}

#[test]
fn modules_that_multiply_stop_at_the_limit() {
    // LG-ESCH-9.1
    let mut modules =
        r#"<module name="M0" dx="1" dy="1"><sheets><sheet/></sheets></module>"#.to_owned();
    let twice = |i: usize| {
        let inner = |name: &str| {
            format!(
                r#"<moduleinst name="{name}" module="M{}" x="0" y="0"/>"#,
                i - 1
            )
        };
        let both = inner("A") + &inner("B");
        format!(
            r#"<module name="M{i}" dx="1" dy="1"><sheets><sheet><moduleinsts>{both}</moduleinsts></sheet></sheets></module>"#
        )
    };
    modules.extend((1..40).map(twice));
    let sheet = r#"<sheet><moduleinsts><moduleinst name="A" module="M39" x="0" y="0"/></moduleinsts></sheet>"#;
    let design = read("top.sch", &file(&modules, "", sheet));
    assert_eq!(schematic(&design).sheets.len(), 2_000);
    assert_eq!(codes(&design), ["eagle.sch.too-many-modules"]);
}

#[test]
fn variants_change_parts() {
    // LG-ESCH-8.1
    let parts = r#"<part name="R1" library="own" deviceset="R-" device="0603" value="1k"><variant name="Lite" populate="no"/></part>
<part name="R2" library="own" deviceset="R-" device="0603" value="1k"><variant name="Lite" value="2k"/></part>"#;
    let mut design = read("clock.sch", &file("", parts, "<sheet/>"));
    let lite = &mut design.variants[0];
    assert_eq!(lite.name, "Lite");
    assert_eq!(lite.part_mut("R1").dnp, Some(true));
    assert_eq!(lite.part_mut("R2").fields["Value"], "2k");
}

#[test]
fn what_the_libraries_lack_is_told() {
    // LG-ESCH-1.2
    let parts = r#"<part name="X1" library="gone" deviceset="R-" device="0603"/>"#;
    let sheet = r#"<sheet><instances><instance part="X1" gate="G$1" x="0" y="0"/></instances><nets>
<net name="A"><segment><pinref part="X1" gate="G$1" pin="1"/></segment></net></nets></sheet>"#;
    let design = read("clock.sch", &file("", parts, sheet));
    assert_eq!(
        codes(&design),
        ["eagle.sch.lost-connection", "eagle.sch.missing-symbol"]
    );
    assert_eq!(design.diagnostics[1].items, ["X1"]);
}

#[test]
fn texts_of_later_gates_of_a_library_are_told() {
    // LG-ESCH-8.2
    let library = LIBRARY.replacen(
        "</symbol>",
        r#"<text x="0" y="0" size="1" layer="94">Note</text></symbol>"#,
        usize::MAX,
    );
    let text = format!("<eagle><drawing>{library}</drawing></eagle>");
    let design = read("own.lbr", &text);
    assert_eq!(codes(&design), ["eagle.lib.gate-texts"]);
    assert_eq!(design.diagnostics[0].items, ["7400D", "7400FK"]);
}

#[test]
fn a_library_has_a_symbol_for_each_device_set() {
    // LG-ESCH-8.2
    let library = LIBRARY.replace("<library name=\"own\">", "<library>");
    let library = library.replace("</symbols>", r#"<symbol name="LOGO"><circle x="0" y="0" radius="3" width="0" layer="94"/></symbol></symbols>"#);
    let text = format!(
        r#"<?xml version="1.0"?><eagle version="7.7.0"><drawing>{library}</drawing></eagle>"#
    );
    let design = read("own.lbr", &text);
    let names: Vec<_> = design.symbols.iter().map(|s| s.value.as_str()).collect();
    assert_eq!(names, ["R-", "7400D", "7400FK", "GND", "A4", "LOGO"]);
    let [resistor, chip, ..] = &design.symbols[..] else {
        panic!("too few symbols");
    };
    assert_eq!(
        (&*resistor.designator, resistor.footprint.as_deref()),
        ("R", Some("0603"))
    );
    assert_eq!(
        (chip.unit, chip.unit_count, chip.other_units.len()),
        (1, 3, 2)
    );
    assert_eq!(chip.other_units[1].pins[0].number, "14");
    // Two packages with the same pads share a symbol.
    assert_eq!(design.symbols[2].alternate_footprints, ["TSSOP14"]);
    assert!(design.symbols[3].power);
}

/// Reads whatever comes and only wants an answer.
fn survives(name: &str, bytes: &[u8]) -> bool {
    match read_any(name, bytes) {
        Ok(design) => design.source.file_name == name,
        Err(error) => !error.to_string().is_empty(),
    }
}

#[test]
fn damaged_files_do_not_panic() {
    // LG-ESCH-9.3
    let texts = [two_sheets(), modules()];
    for text in &texts {
        for end in (0..text.len()).step_by(97) {
            assert!(survives("cut.sch", &text.as_bytes()[..end]));
        }
        let mut seed = 7_u64;
        for _ in 0..400 {
            let mut bytes = text.clone().into_bytes();
            for _ in 0..3 {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                let at = (seed >> 33) as usize % bytes.len();
                bytes[at] = b"0123456789-.\"<>eRM"[(seed >> 20) as usize % 18];
            }
            assert!(survives("flipped.sch", &bytes));
        }
    }
}

#[test]
fn absurd_numbers_do_not_panic() {
    // LG-ESCH-9.3
    let numbers = [
        "1e300",
        "-1e300",
        "nan",
        "inf",
        "-9223372036854775808",
        "",
        "0.0000001",
        "9e12",
    ];
    for text in [two_sheets(), modules()] {
        for (i, number) in numbers.iter().enumerate() {
            for name in [
                "x", "y", "x1", "y2", "size", "width", "columns", "rows", "dx", "coord", "offset",
                "ratio",
            ] {
                let pattern = format!(" {name}=\"");
                let mut changed = String::new();
                for (k, piece) in text.split(&pattern).enumerate() {
                    if k == 0 {
                        changed.push_str(piece);
                        continue;
                    }
                    let end = piece.find('"').unwrap();
                    // Some values stay, so that good and absurd ones meet.
                    let value = if (k + i) % 3 == 0 {
                        &piece[..end]
                    } else {
                        number
                    };
                    changed.extend([&*pattern, value, &piece[end..]]);
                }
                assert!(survives("odd.sch", changed.as_bytes()));
            }
        }
    }
}
