//! Finding designs among many files, and opening them.

use std::collections::BTreeMap;

use ecad_model::files::FoundDesign;
use ecad_model::files::FoundKind::{self, Document, Library, WithoutProject};
use ecad_model::{Severity, SourceFormat};
use legacy_pcb_tools::{
    DESIGN_START, DesignOptions, Error, FileKind, find_designs, find_designs_with, may_be_design,
    open_design,
};

const EAGLE_BOARD: &[u8] =
    br#"<eagle version="9.6.2"><drawing><board><plain/></board></drawing></eagle>"#;
const EAGLE_SHEET: &[u8] = br#"<eagle version="9.6.2"><drawing><schematic><sheets><sheet/></sheets></schematic></drawing></eagle>"#;
const EAGLE_PAIR: &[(&str, &[u8])] = &[("x.brd", EAGLE_BOARD), ("x.sch", EAGLE_SHEET)];
const PADS_BOARD: &[u8] = include_bytes!("samples/pads-layout/arcs.asc");
const PADS_SHEET: &[u8] = include_bytes!("samples/pads-logic/blinker.txt");
const CAPTURE: &[u8] = include_bytes!("samples/capture/breakout-power.DSN");

type Files<'a> = BTreeMap<String, &'a [u8]>;

fn discover<'a>(list: &[(&str, &'a [u8])]) -> (Files<'a>, Vec<FoundDesign>) {
    let paths: Vec<_> = list.iter().map(|&(path, _)| path).collect();
    let mut upload = list
        .iter()
        .map(|&(path, bytes)| (path.to_owned(), bytes))
        .collect();
    let designs = find_designs(&paths, &mut upload);
    (upload, designs)
}

/// What is found among files of which only the kind is known.
fn found(list: &[(&str, FileKind)]) -> Vec<(FoundKind, Vec<String>)> {
    let paths: Vec<&str> = list.iter().map(|(path, _)| *path).collect();
    let kind_of = |path: &str| list.iter().find(|(p, _)| *p == path).map(|(_, kind)| *kind);
    let designs = find_designs_with(&paths, kind_of);
    designs.into_iter().map(|d| (d.kind, d.files)).collect()
}

fn pair(board: &str, schematic: &str) -> (FoundKind, Vec<String>) {
    (WithoutProject, vec![board.to_owned(), schematic.to_owned()])
}

fn alone(kind: FoundKind, path: &str) -> (FoundKind, Vec<String>) {
    (kind, vec![path.to_owned()])
}

fn kinds(designs: &[FoundDesign]) -> Vec<(&str, FoundKind)> {
    designs.iter().map(|d| (d.path.as_str(), d.kind)).collect()
}

#[test]
fn only_distinct_candidate_paths_are_inspected_in_order() {
    // LG-CORE-2.1
    let paths = ["z/Top.SCH", "a.brd/readme", "z/Top.SCH", "a.Brd", "img.png"];
    let mut inspected = Vec::new();
    let found = find_designs_with(&paths, |path| {
        inspected.push(path.to_owned());
        None
    });
    assert_eq!(inspected, ["a.Brd", "z/Top.SCH"]);
    assert_eq!(found, []);
}

#[test]
fn a_file_probe_preserves_partial_headers_and_binary_release_words() {
    // LG-CORE-2.1, LG-CORE-2.6
    for width in 0..6 {
        let mut bytes = vec![b' '; DESIGN_START - width];
        bytes.extend_from_slice(PADS_SHEET);
        let (_, designs) = discover(&[("demo.txt", &bytes)]);
        assert_eq!(designs.len(), 1);
        assert_eq!(designs[0].format, SourceFormat::Pads);
    }
    let magic = 0x0013_1528_u32.to_le_bytes();
    let (_, designs) = discover(&[("cut.brd", &magic)]);
    assert_eq!(designs.len(), 1);
    assert_eq!(designs[0].format, SourceFormat::OrCad);
    assert!(!may_be_design("other.dsn", b"(pcb demo)"));
    assert!(!may_be_design("short.txt", b" *PAD"));
}

#[test]
fn binary_pads_files_are_found_under_text_export_names() {
    // LG-CORE-2.1, LG-CORE-2.6
    let board = include_bytes!("samples/pads-layout/arcs.pcb");
    let mut sheet = [0; 32];
    sheet[..4].copy_from_slice(&[0, 0xFE, 13, 0]);
    let (_, designs) = discover(&[("amp.asc", board), ("amp.txt", &sheet)]);
    assert_eq!(kinds(&designs), [("amp.asc", WithoutProject)]);
    assert_eq!(designs[0].files, ["amp.asc", "amp.txt"]);
    assert_eq!(designs[0].format, SourceFormat::Pads);
    assert!(!may_be_design("notes.txt", b"\0\0something"));
}

#[test]
fn orcad_library_suffixes_do_not_override_other_formats() {
    // LG-CORE-1.1, LG-CORE-2.1
    let (_, designs) = discover(&[("a.dra", EAGLE_BOARD), ("a.olb", EAGLE_SHEET)]);
    assert_eq!(designs.len(), 1);
    assert_eq!(designs[0].files, ["a.dra", "a.olb"]);
    assert_eq!(designs[0].kind, WithoutProject);
}

#[test]
fn designs_are_found_by_content() {
    // LG-CORE-2.1
    let (_, designs) = discover(&[
        ("amp.brd", EAGLE_BOARD),
        ("notes.txt", b"!PADS are good for the knees"),
        ("main.c", b"int main(void) { return 0; }"),
        ("spectra.dsn", b"(pcb amp.dsn (parser))"),
        ("old.sch", b"EESchema Schematic File Version 4"),
        ("old.kicad_pcb", b"(kicad_pcb)"),
        ("lib/PARTS.OLB", include_bytes!("samples/capture/0000.OLB")),
        ("blinker.txt", PADS_SHEET),
    ]);
    let designs: Vec<_> = designs
        .iter()
        .map(|d| (d.path.as_str(), d.name.as_str(), d.kind, d.format))
        .collect();
    let expected = [
        ("amp.brd", "amp.brd", Document, SourceFormat::Eagle),
        ("blinker.txt", "blinker.txt", Document, SourceFormat::Pads),
        ("lib/PARTS.OLB", "PARTS.OLB", Library, SourceFormat::OrCad),
    ];
    assert_eq!(designs, expected);
}

#[test]
fn a_damaged_design_is_found_and_says_what_is_wrong() {
    // LG-CORE-2.6
    fn cut(bytes: &[u8]) -> &[u8] {
        &bytes[..bytes.len() - 20]
    }
    let (mut upload, designs) = discover(&[
        ("amp.brd", cut(EAGLE_BOARD)),
        ("cap.dsn", &CAPTURE[..600]),
        ("sheet.sch", cut(EAGLE_SHEET)),
    ]);
    let found: Vec<_> = designs
        .iter()
        .flat_map(|d| &d.files)
        .map(String::as_str)
        .collect();
    assert_eq!(found, ["amp.brd", "cap.dsn", "sheet.sch"]);
    for design in &designs {
        let opened = open_design(design, &mut upload, &DesignOptions::default());
        assert!(matches!(opened, Err(Error::Damaged(_))), "{}", design.path);
    }
}

#[test]
fn a_file_that_is_locked_is_found_by_its_name() {
    // LG-CORE-2.6
    let locked = |_: &str| -> std::io::Result<Option<Vec<u8>>> {
        Err(std::io::ErrorKind::PermissionDenied.into())
    };
    let designs = find_designs(&["amp.brd", "notes.txt", "own.lbr"], &mut { locked });
    assert_eq!(
        kinds(&designs),
        [("amp.brd", Document), ("own.lbr", Library)]
    );
    let error = open_design(&designs[0], &mut { locked }, &DesignOptions::default());
    assert!(matches!(error, Err(Error::Unreadable(why)) if why.contains("amp.brd")));
}

#[test]
fn a_library_of_pads_is_one_under_any_name() {
    // LG-CORE-2.1
    let (_, designs) = discover(&[
        ("a/amp.pcb", PADS_BOARD),
        ("a/parts.txt", b"*PADS-LIBRARY-PART-TYPES-V9*\n\n*END*\n"),
        ("b/blinker.txt", PADS_SHEET),
        ("b/decals.asc", b"*PADS-LIBRARY-PCB-DECALS-V9*\n\n*END*\n"),
    ]);
    let expected = [
        ("a/amp.pcb", Document),
        ("a/parts.txt", Library),
        ("b/blinker.txt", Document),
        ("b/decals.asc", Library),
    ];
    assert_eq!(kinds(&designs), expected);
}

#[test]
fn names_and_places_join_a_board_with_its_schematic() {
    // LG-CORE-2.2
    use FileKind::{AllegroDrawing, CaptureDesign};
    let one_name = [
        ("a/Amp.brd", AllegroDrawing),
        ("a/amp.DSN", CaptureDesign),
        ("a/psu.brd", AllegroDrawing),
        ("a/psu.dsn", CaptureDesign),
    ];
    assert_eq!(
        found(&one_name),
        [
            pair("a/Amp.brd", "a/amp.DSN"),
            pair("a/psu.brd", "a/psu.dsn")
        ]
    );
    let folder_inside = [
        ("hw/allegro/amp.brd", AllegroDrawing),
        ("hw/amp.dsn", CaptureDesign),
        ("hw/psu.dsn", CaptureDesign),
    ];
    let expected = [
        pair("hw/allegro/amp.brd", "hw/amp.dsn"),
        alone(Document, "hw/psu.dsn"),
    ];
    assert_eq!(found(&folder_inside), expected);
    let only_ones = [
        ("src/amp_layout.brd", AllegroDrawing),
        ("src/amp_schematic.dsn", CaptureDesign),
        ("src/parts.olb", CaptureDesign),
        ("src/r0402.dra", AllegroDrawing),
    ];
    let expected = [
        pair("src/amp_layout.brd", "src/amp_schematic.dsn"),
        alone(Library, "src/parts.olb"),
        alone(Library, "src/r0402.dra"),
    ];
    assert_eq!(found(&only_ones), expected);
}

#[test]
fn pair_priority_and_path_order_resolve_competing_candidates() {
    // LG-CORE-2.2, LG-CORE-2.3
    use FileKind::{AllegroDrawing, CaptureDesign, EagleBoard, EagleSchematic, PadsLogic};
    let files = [
        ("amp/z.brd", AllegroDrawing),
        ("amp/main.dsn", CaptureDesign),
        ("amp/src/main.brd", AllegroDrawing),
        ("X.BRD", AllegroDrawing),
        ("x.brd", EagleBoard),
        ("X.SCH", EagleSchematic),
        ("x.dsn", CaptureDesign),
        ("x.txt", PadsLogic),
    ];
    assert_eq!(
        found(&files),
        [
            pair("X.BRD", "x.dsn"),
            pair("amp/src/main.brd", "amp/main.dsn"),
            pair("x.brd", "X.SCH"),
            alone(Document, "amp/z.brd"),
            alone(Document, "x.txt"),
        ]
    );
}

#[test]
fn all_three_pairing_rules_keep_board_order_and_leave_each_other_file_once() {
    // LG-CORE-2.1, LG-CORE-2.2, LG-CORE-2.3
    use FileKind::{AllegroDrawing, CaptureDesign, PadsLayout};
    let files = [
        ("z/CLOCK.DSN", CaptureDesign),
        ("z/clock.brd", AllegroDrawing),
        ("a/drawing.dsn", CaptureDesign),
        ("b/out/Power.V2.PCB", PadsLayout),
        ("a/layout.brd", AllegroDrawing),
        ("b/power.v2.dsn", CaptureDesign),
        ("b/Power.V2.olb", CaptureDesign),
        ("a/drawing.dsn", CaptureDesign),
        ("00.brd", AllegroDrawing),
    ];
    assert_eq!(
        found(&files),
        [
            pair("a/layout.brd", "a/drawing.dsn"),
            pair("b/out/Power.V2.PCB", "b/power.v2.dsn"),
            pair("z/clock.brd", "z/CLOCK.DSN"),
            alone(Document, "00.brd"),
            alone(Library, "b/Power.V2.olb"),
        ]
    );
}

#[test]
fn files_that_may_not_belong_together_stay_alone() {
    // LG-CORE-2.2
    use FileKind::{AllegroDrawing, CaptureDesign};
    for list in [
        // Two schematics could be the one of the board.
        [
            ("a/x.brd", AllegroDrawing),
            ("a/y.dsn", CaptureDesign),
            ("a/z.dsn", CaptureDesign),
        ],
        // Folders beside each other.
        [
            ("a/main.brd", AllegroDrawing),
            ("b/main.dsn", CaptureDesign),
            ("c/z.dsn", CaptureDesign),
        ],
        // A name that is there twice.
        [
            ("a/b/main.dsn", CaptureDesign),
            ("a/c/main.dsn", CaptureDesign),
            ("a/main.brd", AllegroDrawing),
        ],
        // The start of a name is no folder.
        [
            ("a/main.brd", AllegroDrawing),
            ("ab/main.dsn", CaptureDesign),
            ("ab/z.dsn", CaptureDesign),
        ],
    ] {
        let expected = list.map(|(path, _)| alone(Document, path));
        assert_eq!(found(&list), expected);
    }
}

#[test]
fn exact_pairs_still_count_when_testing_names_and_folders_for_uniqueness() {
    // LG-CORE-2.2
    use FileKind::{AllegroDrawing, CaptureDesign};
    let files = [
        ("src/layout.brd", AllegroDrawing),
        ("src/schematic.dsn", CaptureDesign),
        ("src/Amp.brd", AllegroDrawing),
        ("src/Amp.dsn", CaptureDesign),
        ("src/pcb/amp.brd", AllegroDrawing),
        ("src/pcb/sch/AMP.dsn", CaptureDesign),
    ];
    assert_eq!(
        found(&files),
        [
            pair("src/Amp.brd", "src/Amp.dsn"),
            alone(Document, "src/layout.brd"),
            alone(Document, "src/pcb/amp.brd"),
            alone(Document, "src/pcb/sch/AMP.dsn"),
            alone(Document, "src/schematic.dsn"),
        ]
    );
}

#[test]
fn eagle_files_go_with_eagle_files_only() {
    // LG-CORE-2.3
    let pads = [
        ("a/x.pcb", FileKind::PadsLayout),
        ("a/x.dsn", FileKind::CaptureDesign),
    ];
    assert_eq!(found(&pads), [pair("a/x.pcb", "a/x.dsn")]);
    let mixed = [
        ("a/x.brd", FileKind::EagleBoard),
        ("a/x.dsn", FileKind::CaptureDesign),
    ];
    assert_eq!(
        found(&mixed),
        [alone(Document, "a/x.brd"), alone(Document, "a/x.dsn")]
    );
}

#[test]
fn a_pair_opens_as_one_design() {
    // LG-CORE-2.4
    let (mut upload, designs) = discover(&[("a/x.asc", PADS_BOARD), ("a/x.DSN", CAPTURE)]);
    assert_eq!(designs.len(), 1);
    let loaded = open_design(&designs[0], &mut upload, &DesignOptions::default()).unwrap();
    let design = loaded.design;
    assert!(design.board.is_some() && design.schematic.is_some());
    assert_eq!(design.source.format, SourceFormat::Pads);
    assert_eq!(design.source.board_file.as_deref(), Some("a/x.asc"));
    assert_eq!(loaded.read, ["a/x.DSN", "a/x.asc"]);
}

#[test]
fn paired_variants_keep_board_names_and_the_first_new_schematic_name() {
    // LG-CORE-2.4
    let board = br#"<eagle version="9.6"><drawing><board><variantdefs>
        <variantdef name="Lite"/><variantdef name="OEM"/>
        </variantdefs></board></drawing></eagle>"#;
    let sheet = br#"<eagle version="9.6"><drawing><schematic><variantdefs>
        <variantdef name="lite"/><variantdef name="Full"/><variantdef name="FULL"/>
        </variantdefs><sheets><sheet/></sheets></schematic></drawing></eagle>"#;
    let (mut upload, designs) = discover(&[("x.brd", board), ("x.sch", sheet)]);
    let loaded = open_design(&designs[0], &mut upload, &DesignOptions::default()).unwrap();
    let names: Vec<_> = loaded
        .design
        .variants
        .iter()
        .map(|v| v.name.as_str())
        .collect();
    assert_eq!(names, ["Lite", "OEM", "Full"]);
}

#[test]
fn one_file_of_a_pair_is_better_than_none() {
    // LG-CORE-2.4
    let (mut upload, designs) = discover(EAGLE_PAIR);
    upload.insert("x.brd".to_owned(), b"<eagle");
    let loaded = open_design(&designs[0], &mut upload, &DesignOptions::default()).unwrap();
    assert!(loaded.design.board.is_none() && loaded.design.schematic.is_some());
    let notes = &loaded.design.diagnostics;
    let note = notes
        .iter()
        .find(|n| n.code == "legacy.design.file")
        .unwrap();
    assert_eq!(
        (note.severity, note.file.as_deref()),
        (Severity::Error, Some("x.brd"))
    );
    upload.clear();
    let error = open_design(&designs[0], &mut upload, &DesignOptions::default()).unwrap_err();
    assert!(matches!(error, Error::Unreadable(why) if why.contains("x.brd")));
}

#[test]
fn a_board_can_be_left_out() {
    // LG-CORE-2.5
    let (mut upload, designs) = discover(EAGLE_PAIR);
    let mut options = DesignOptions::default();
    options.board = false;
    let loaded = open_design(&designs[0], &mut upload, &options).unwrap();
    assert_eq!(loaded.read, ["x.sch"]);
    assert!(loaded.design.board.is_none() && loaded.design.schematic.is_some());
}
