//! Files made of single records, and one real schematic.

use super::shapes::unique_names;
use super::{identify, read};
use crate::eagle::tree::Node;
use crate::{Error, FileKind};

/// A record with bytes at some places.
fn record(code: u8, parts: &[(usize, &[u8])]) -> [u8; 24] {
    let mut bytes = [0; 24];
    bytes[0] = code;
    for (at, part) in parts {
        bytes[*at..at + part.len()].copy_from_slice(part);
    }
    bytes
}

/// A file with these records after the first one, a block that is not known, and long texts.
fn file(version: u8, records: &[[u8; 24]], texts: &[u8]) -> Vec<u8> {
    let count = u32::try_from(records.len() + 1).unwrap().to_le_bytes();
    let mut bytes = record(0x10, &[(4, &count), (8, &[version, 1])]).to_vec();
    bytes.extend(records.concat());
    bytes.extend([0x23, 0x05, 0, 0, 3, 0, 0, 0, b'?', b'?', b'?', 0, 0, 0, 0]);
    bytes.extend([0x13, 0x12, 0, 0]);
    bytes.extend(u32::try_from(texts.len()).unwrap().to_le_bytes());
    bytes.extend(texts);
    bytes.extend([0; 4]);
    bytes
}

fn length(tenths: i32) -> [u8; 4] {
    tenths.to_le_bytes()
}

/// A library with a package of two SMDs, a symbol with two pins and a device that joins them.
fn library() -> Vec<u8> {
    let name = (16, b"PARTS".as_slice());
    let smd = |name: &[u8], x: i32| {
        let place = length(x);
        let size = [0x88, 0x13, 0x10, 0x27];
        record(0x2B, &[(3, &[1]), (4, &place), (12, &size), (19, name)])
    };
    let pin = |name: &[u8]| record(0x2C, &[(14, name)]);
    let records = [
        record(0x15, &[(4, &[5]), (8, &[4]), (12, &[4])]),
        record(0x17, &[(4, &[4]), name]),
        record(0x37, &[(2, &[1]), (4, &[2]), (7, &[0x84]), (18, b"RES")]),
        // The names of its technologies are A and BC.
        record(0x36, &[(2, &[1]), (4, &[1]), (6, b"\xC1B\xC3"), (19, b"X")]),
        // The first pad has the second pin of the first gate, and the other way around.
        record(0x3C, &[(2, &[0x12, 0x11])]),
        record(0x2D, &[(12, &[2]), (14, &[1]), (16, b"G$1")]),
        record(0x18, &[(4, &[3]), name]),
        record(0x1D, &[(2, &[2]), (16, b"R")]),
        pin(b"1"),
        pin(b"2"),
        record(0x19, &[(4, &[3]), name]),
        record(0x1E, &[(2, &[2]), (13, &[0x7F]), (18, b"R0805")]),
        smd(b"1", -9_500),
        smd(b"2", 9_500),
    ];
    file(5, &records, b"A \xB5 resistor\0")
}

fn drawing(bytes: &[u8]) -> Node {
    read(bytes).unwrap().child("drawing").unwrap().clone()
}

#[test]
fn the_content_says_what_a_binary_file_is() {
    // LG-EAGLE-1.2, LG-EAGLE-2.1
    assert_eq!(identify(&library()), Some(FileKind::EagleLibrary));
    let board = file(5, &[record(0x11, &[]), record(0x1B, &[])], b"");
    assert_eq!(identify(&board), Some(FileKind::EagleBoard));
    assert_eq!(identify(&board[..40]), None);
    assert_eq!(
        identify(b"\x10 any other text that has the first byte of a file"),
        None
    );
}

#[test]
fn other_versions_are_an_error() {
    // LG-EAGLE-1.4
    let old = file(2, &[record(0x1B, &[])], b"");
    let error = Error::UnsupportedVersion("EAGLE 2.1".to_owned());
    assert_eq!(read(&old), Err(error));
}

#[test]
fn a_library_has_packages_symbols_and_devices() {
    // LG-EAGLE-2.2, LG-EAGLE-2.3, LG-EAGLE-2.4, LG-EAGLE-3.1, LG-EAGLE-4.4
    let library = drawing(&library()).child("library").unwrap().clone();
    let package = library.list("packages").next().unwrap();
    assert_eq!(package.attr("name"), Some("R0805"));
    assert_eq!(package.child("description").unwrap().text, "A µ resistor");
    let smds: Vec<_> = package.all("smd").collect();
    assert_eq!(smds[0].attr("x"), Some("-0.95"));
    assert_eq!(smds[1].attr("dx"), Some("1"));
    assert_eq!(smds[1].attr("dy"), Some("2"));
    assert_eq!(smds[1].attr("roundness"), None);
    let symbol = library.list("symbols").next().unwrap();
    assert_eq!(symbol.all("pin").count(), 2);
}

#[test]
fn a_device_joins_pins_and_pads() {
    // LG-EAGLE-3.3, LG-EAGLE-3.4
    let library = drawing(&library()).child("library").unwrap().clone();
    let set = library.list("devicesets").next().unwrap();
    assert_eq!(set.list("gates").next().unwrap().attr("symbol"), Some("R"));
    let device = set.list("devices").next().unwrap();
    assert_eq!(device.attr("package"), Some("R0805"));
    let pins: Vec<_> = device
        .list("connects")
        .map(|c| (c.attr("pin").unwrap(), c.attr("pad").unwrap()))
        .collect();
    assert_eq!(pins, [("1", "2"), ("2", "1")]);
    let technologies: Vec<_> = device
        .list("technologies")
        .filter_map(|t| t.attr("name"))
        .collect();
    assert_eq!(technologies, ["A", "BC"]);
}

#[test]
fn technologies_can_have_attributes() {
    // LG-EAGLE-3.4
    let mut bytes = library();
    let device = 24 * 4;
    bytes[device + 6] = 0x7F;
    let end = bytes.len();
    bytes.truncate(end - 4 - 13 - 4);
    let texts = b"\x01MPN\x01MF\x04\x02RC-1\x02Acm\xE9\0A \xB5 resistor\0";
    bytes.extend(u32::try_from(texts.len()).unwrap().to_le_bytes());
    bytes.extend(texts);
    bytes.extend([0; 4]);
    let library = drawing(&bytes).child("library").unwrap().clone();
    let set = library.list("devicesets").next().unwrap();
    let device = set.list("devices").next().unwrap();
    let technology = device.list("technologies").next().unwrap();
    assert_eq!(technology.attr("name"), Some(""));
    let attributes: Vec<_> = technology.all("attribute").collect();
    assert_eq!(attributes[1].attr("name"), Some("MF"));
    assert_eq!(attributes[1].attr("value"), Some("Acmé"));
}

/// The wires of a board that has only these.
fn wires(records: &[[u8; 24]]) -> Vec<Node> {
    let count = u8::try_from(records.len()).unwrap();
    let mut all = vec![record(0x1B, &[(2, &[count])])];
    all.extend(records);
    let board = drawing(&file(5, &all, b"")).child("board").unwrap().clone();
    board.list("plain").cloned().collect()
}

#[test]
fn a_wire_can_be_bent() {
    // LG-EAGLE-2.6
    let ends = [length(10_000), length(0), length(0), length(10_000)].concat();
    let wire = |style: u8, bend: u8| record(0x22, &[(3, &[20]), (4, &ends), (22, &[style, bend])]);
    // The start (1, 0), the end (0, -1) and the X of the centre 0, each in three bytes.
    let arc = [
        0x10, 0x27, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xF0, 0xD8, 0xFF, 16,
    ];
    let wires = wires(&[
        wire(0, 0),
        wire(0x20, 0x78),
        wire(0x11, 0x7C),
        record(0x22, &[(4, &arc), (22, &[0, 0x81])]),
    ]);
    let curves: Vec<_> = wires.iter().map(|w| w.attr("curve")).collect();
    assert_eq!(curves, [None, Some("90"), Some("-180"), Some("-90")]);
    assert_eq!(wires[0].attr("x1"), Some("1"));
    assert_eq!(wires[2].attr("cap"), Some("flat"));
    assert_eq!(wires[2].attr("style"), Some("longdash"));
    assert_eq!(wires[3].attr("y2"), Some("-1"));
}

#[test]
fn an_attribute_is_one_text() {
    // LG-EAGLE-3.7
    let records = [
        record(0x1B, &[(2, &[1])]),
        record(0x42, &[(2, b"*"), (7, b"AUTHOR#!me")]),
    ];
    let board = drawing(&file(5, &records, b""))
        .child("board")
        .unwrap()
        .clone();
    let attribute = board.list("attributes").next().unwrap();
    assert_eq!(attribute.attr("name"), Some("AUTHOR"));
    assert_eq!(attribute.attr("value"), Some("me"));
}

#[test]
fn unknown_records_are_left_out() {
    // LG-EAGLE-2.8, LG-EAGLE-2.5
    let hole = record(0x28, &[(4, &length(5)), (12, &[0x10, 0x27])]);
    let text = record(0x31, &[(3, &[21]), (16, &[0, 0x54]), (18, b"Hi")]);
    let items = wires(&[record(0x7A, &[]), hole, text]);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].attr("x"), Some("0.0005"));
    assert_eq!(items[0].attr("drill"), Some("2"));
    assert_eq!(items[1].attr("rot"), Some("SMR90"));
}

#[test]
fn names_of_a_list_are_told_apart() {
    // LG-EAGLE-2.7
    let names = ["A", "A_3", "A", "", "A", "LIB4"];
    let unique = unique_names(names.into_iter(), "LIB");
    assert_eq!(unique, ["A", "A_3", "A_4", "LIB4", "A_5", "LIB4_6"]);
}

#[test]
fn libraries_of_one_name_are_told_apart() {
    // LG-EAGLE-2.7, LG-EAGLE-3.5
    let bytes = library();
    // The records of the library without the first one of the file, twice in a schematic with a part of each.
    let (records, _) = bytes.as_chunks::<24>();
    let own: Vec<_> = records[1..15].to_vec();
    let part = |library: u8, name: &[u8], value: &[u8]| {
        let refers = [library, 0, 1, 0, 1, 2, 0];
        record(0x38, &[(4, &refers), (11, name), (16, value)])
    };
    let mut all = vec![record(0x14, &[(4, &[28]), (8, &[3])])];
    all.extend(own.iter().chain(&own));
    all.push(record(0x1A, &[(12, &[2])]));
    all.push(part(1, b"R1", b"RESBCX"));
    all.push(part(2, b"R2", b"RESXBC"));
    let drawing = drawing(&file(5, &all, b"A\0B\0"));
    let schematic = drawing.child("schematic").unwrap();
    let libraries: Vec<_> = schematic
        .list("libraries")
        .filter_map(|l| l.attr("name"))
        .collect();
    assert_eq!(libraries, ["PARTS", "PARTS_2"]);
    let parts: Vec<_> = schematic.list("parts").collect();
    let of = |name| [parts[0].attr(name), parts[1].attr(name)];
    assert_eq!(of("library"), [Some("PARTS"), Some("PARTS_2")]);
    // The name of the device has the technology before the package, and is no value of its own.
    assert_eq!(of("value"), [None, Some("RESXBC")]);
}

#[test]
fn a_real_schematic_has_its_parts() {
    // LG-EAGLE-3.5, LG-EAGLE-2.7
    let bytes = include_bytes!("../../../tests/samples/eagle/minty-perma-proto.sch");
    let drawing = drawing(bytes);
    let schematic = drawing.child("schematic").unwrap();
    let parts: Vec<_> = schematic.list("parts").collect();
    let names: Vec<_> = parts.iter().filter_map(|p| p.attr("name")).collect();
    assert_eq!(names[..4], ["H1", "H2", "H3", "H4"]);
    assert_eq!(parts[0].attr("deviceset"), Some("MOUNT-HOLE"));
    assert_eq!(parts[0].attr("device"), Some("3.0"));
    assert_eq!(parts[0].attr("value"), None);
    let sheet = schematic.list("sheets").next().unwrap();
    let instance = sheet
        .list("instances")
        .find(|i| i.attr("part") == Some("H2"));
    assert_eq!(instance.unwrap().attr("x"), Some("68.58"));
}
