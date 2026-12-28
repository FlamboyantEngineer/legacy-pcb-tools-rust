//! Decal libraries of PADS Layout in the text form.

use ecad_model::Design;
use ecad_model::board::{PadKind, PadShape, TextRole};
use ecad_model::geometry::{Dash, Point, Shape};
use ecad_model::layer::{Layer, Side};
use legacy_pcb_tools::{FileKind, identify, read_any};

const LIBRARY: &str = r#"*PADS-LIBRARY-PCB-DECALS-V9*
LED-0805 I 0.0 0.0 1 2 2 1 2 2 0
TIMESTAMP 2021.4.22.18.57.21
"Geometry.Height" 40mil
0 100 0 0 50 5 26 17 33 "Regular <Romansim Stroke Font>"
Comment
0 -100 0 0 50 5 26 17 34 "Regular <Romansim Stroke Font>"
REF-DES
OPEN 2 10 26 -1
-50 50
50 50
CIRCLE 2 10 26 -2
-60 0
-50 0
80 0 90 26 40 4 0 0 0 0 "Bold Arial"
K
T-40 0 -40 0 A
T40 0 40 0 K
PAD 0 3 P 0
-2 40 RF 5 0 60 0
-1 0 R
0 0 R
PAD 2 3 N 20
-2 60 S 0
-1 60 R
0 60 OF 90 80 0
HOLE M 0 0 0 0 0 0 1 1 0
T0 0 0 0 1
PAD 0 3 P 3
-2 6 R
-1 5 R
0 6 R
*END*
"#;

fn library(text: &str) -> Design {
    read_any("parts.d", text.as_bytes()).expect("a library")
}

// LG-PPCB-7.1
#[test]
fn every_decal_is_a_footprint() {
    assert_eq!(
        identify("parts.d", LIBRARY.as_bytes()),
        Some(FileKind::PadsLibrary)
    );
    let design = library(LIBRARY);
    assert!(design.board.is_none());
    assert_eq!(design.source.version.as_deref(), Some("9"));
    let names: Vec<&str> = design
        .footprints
        .iter()
        .map(|f| f.components[0].footprint.as_str())
        .collect();
    assert_eq!(names, ["HOLE", "LED-0805"]);
    assert!(design.diagnostics.is_empty(), "{:?}", design.diagnostics);
}

// LG-PPCB-7.2
#[test]
fn a_footprint_has_its_pads() {
    let design = library(LIBRARY);
    let [hole, led] = design.footprints.as_slice() else {
        panic!("two footprints")
    };
    let [a, k] = led.pads.as_slice() else {
        panic!("two pads")
    };
    assert_eq!(
        (a.number.as_str(), a.kind, a.position),
        ("A", PadKind::Smd, Point::new(-1_016_000, 0))
    );
    assert_eq!(
        a.shape,
        PadShape::RoundRect {
            corner_radius: 127_000
        }
    );
    assert_eq!((a.size.width, a.size.height), (1_524_000, 1_016_000));
    assert_eq!(
        (k.kind, k.shape.clone()),
        (PadKind::NonPlated, PadShape::Rect)
    );
    let far = k.copper_on(Layer::BOTTOM_COPPER).expect("copper");
    assert_eq!((far.size.width, far.size.height), (1_524_000, 2_032_000));
    assert_eq!(hole.pads[0].drill.map(|d| d.diameter), Some(3_000_000));
    assert_eq!(hole.pads[0].size.width, 6_000_000);
}

// LG-PPCB-7.3
#[test]
fn a_footprint_has_its_drawing_and_labels() {
    let design = library(LIBRARY);
    let led = &design.footprints[1];
    let silkscreen = Layer::Silkscreen(Side::Top);
    assert!(
        led.graphics
            .iter()
            .all(|g| g.layer == silkscreen && g.stroke.width == 254_000)
    );
    assert_eq!(led.graphics[0].stroke.dash, Dash::Solid);
    assert!(matches!(
        led.graphics[1].shape,
        Shape::Circle {
            radius: 127_000,
            ..
        }
    ));
    let own = led
        .texts
        .iter()
        .find(|t| t.text.text == "K")
        .expect("a text");
    assert_eq!((own.layer, own.text.rotation), (silkscreen, 90.0));
    let label = |role: TextRole| {
        led.texts
            .iter()
            .find(|t| t.role == role && t.text.text != "K")
    };
    let reference = label(TextRole::Designator).expect("a label");
    assert_eq!(
        (reference.text.text.as_str(), reference.text.position.y),
        ("REF-DES", -2_540_000)
    );
    assert!(led.texts.iter().any(|t| t.text.text == "Comment"));
    assert_eq!(led.components[0].height, Some(1_016_000));
}

// LG-PPCB-1.4, LG-PPCB-7.1
#[test]
fn a_damaged_library_gives_what_is_left() {
    for end in 30..LIBRARY.len() {
        let design = library(&LIBRARY[..end]);
        assert!(design.footprints.len() <= 2);
    }
    for at in 30..LIBRARY.len() {
        for wrong in [b'9', b'\n', 0xE9, b'-'] {
            let mut bytes = LIBRARY.as_bytes().to_vec();
            bytes[at] = wrong;
            let read = read_any("parts.d", &bytes);
            assert!(read.is_ok_and(|d| d.footprints.len() <= 3));
        }
    }
}
