//! What a file is, and what damage does, for the samples of every format.

use legacy_pcb_tools::{Error, FileKind, identify, read_any};

const SAMPLES: &[(&str, FileKind, &[u8])] = &[
    (
        "breakout-power.DSN",
        FileKind::CaptureDesign,
        include_bytes!("samples/capture/breakout-power.DSN"),
    ),
    (
        "0000.OLB",
        FileKind::CaptureDesign,
        include_bytes!("samples/capture/0000.OLB"),
    ),
    (
        "open-log.brd",
        FileKind::EagleBoard,
        include_bytes!("samples/eagle/open-log.brd"),
    ),
    (
        "minty-perma-proto.sch",
        FileKind::EagleSchematic,
        include_bytes!("samples/eagle/minty-perma-proto.sch"),
    ),
    (
        "arcs.asc",
        FileKind::PadsLayout,
        include_bytes!("samples/pads-layout/arcs.asc"),
    ),
    (
        "arcs.pcb",
        FileKind::PadsLayout,
        include_bytes!("samples/pads-layout/arcs.pcb"),
    ),
    (
        "blinker.txt",
        FileKind::PadsLogic,
        include_bytes!("samples/pads-logic/blinker.txt"),
    ),
];

#[test]
fn the_content_says_what_a_file_is() {
    // LG-CORE-1.1
    for (name, kind, bytes) in SAMPLES {
        assert_eq!(identify(name, bytes), Some(*kind), "{name}");
        assert_eq!(identify("file.brd", bytes), Some(*kind), "{name} renamed");
        let design = read_any(name, bytes).unwrap();
        let is_empty = design.board.is_none()
            && design.schematic.is_none()
            && design.symbols.is_empty()
            && design.footprints.is_empty();
        assert!(!is_empty, "{name}");
    }
}

#[test]
fn an_unknown_file_is_refused() {
    // LG-CORE-1.2
    for bytes in [
        &b""[..],
        b"hello",
        b"(kicad_pcb (version 20240108))",
        &[0; 4096],
    ] {
        assert_eq!(identify("board.brd", bytes), None);
        assert_eq!(
            read_any("board.brd", bytes).unwrap_err(),
            Error::UnknownFormat
        );
    }
}

#[test]
fn a_file_that_ends_early_is_no_fault_of_the_program() {
    // LG-CORE-1.3
    for (name, _, bytes) in SAMPLES {
        for part in 0..24 {
            let end = bytes.len() * part / 24;
            if let Err(error) = read_any(name, &bytes[..end]) {
                assert!(!error.to_string().is_empty(), "{name} up to {end}");
            }
        }
    }
}
