//! Boards of EAGLE: small ones as text in the tests, and a real binary one.

pub mod support;

use ecad_model::board::{Board, Islands, PadJoin, PadKind, PadShape, TextRole, ViaMask};
use ecad_model::geometry::{HAlign, PathSegment, Point, Shape, VAlign};
use ecad_model::layer::{Layer, LayerSpan, Side, StackMaterial};
use ecad_model::{Design, Severity};
use legacy_pcb_tools::{Error, FileKind, identify, read_any};
use support::{board_texts, codes, mm, read_with_byte};

const OPEN_LOG: &[u8] = include_bytes!("samples/eagle/open-log.brd");

const EDGE: &str = r#"
    <wire x1="0" y1="0" x2="20" y2="0" width="0" layer="20"/>
    <wire x1="20" y1="0" x2="20" y2="10" width="0" layer="20"/>
    <wire x1="20" y1="10" x2="0" y2="10" width="0" layer="20"/>
    <wire x1="0" y1="10" x2="0" y2="0" width="0" layer="20"/>"#;

const PACKAGE: &str = r#"<library name="parts"><packages><package name="DUO">
    <description>&lt;b&gt;Two pads&lt;/b&gt; in a row</description>
    <smd name="1" x="-1" y="0" dx="1" dy="2" layer="1"/>
    <smd name="2" x="1" y="0.5" dx="1" dy="1" layer="1" roundness="100" cream="no" rot="R90"/>
    <pad name="3" x="0" y="3" drill="1" shape="long" rot="R90"/>
    <wire x1="0" y1="0" x2="1" y2="0" width="0.2" layer="21"/>
    <text x="0" y="2" size="1" layer="25" font="vector">&gt;NAME</text>
    <text x="0" y="-2" size="1" layer="27">&gt;VALUE</text>
    <text x="0" y="-3" size="1" layer="21">&gt;MPN</text>
    </package></packages></library>"#;

/// The parts of a board that a test sets. The rest is the same in all of them.
#[derive(Default)]
struct Sample<'a> {
    layers: &'a str,
    plain: &'a str,
    before_elements: &'a str,
    elements: &'a str,
    signals: &'a str,
}

impl Sample<'_> {
    fn read(&self) -> Design {
        let xml = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><!DOCTYPE eagle SYSTEM "eagle.dtd">
            <eagle version="9.6.2"><drawing><layers>
            <layer number="1" name="Top"/><layer number="16" name="Bottom"/>
            <layer number="21" name="tPlace"/>{}</layers><board>
            <plain>{EDGE}{}</plain><libraries>{PACKAGE}</libraries>{}
            <elements>{}</elements><signals>{}</signals></board></drawing></eagle>"#,
            self.layers, self.plain, self.before_elements, self.elements, self.signals
        );
        read_any("clock.brd", xml.as_bytes()).unwrap()
    }

    fn board(&self) -> Board {
        self.read().board.unwrap()
    }
}

fn with_drawing(plain: &str) -> Design {
    Sample {
        plain,
        ..Sample::default()
    }
    .read()
}

#[test]
fn a_board_has_an_outline_and_a_version() {
    // LG-EAGLE-1.3, LG-EPCB-8.1
    let design = Sample::default().read();
    assert_eq!(design.source.generator.as_deref(), Some("EAGLE"));
    assert_eq!(design.source.version.as_deref(), Some("9.6.2"));
    let board = design.board.unwrap();
    assert_eq!(board.outlines.len(), 1);
    assert_eq!(board.outlines[0].bbox().max, mm(20.0, 10.0));
    assert!(design.diagnostics.is_empty(), "{:?}", design.diagnostics);
}

#[test]
fn an_open_outline_is_told() {
    // LG-EPCB-8.1
    let plain = r#"<wire x1="3" y1="3" x2="5" y2="3" width="0" layer="20"/>"#;
    let design = with_drawing(plain);
    assert_eq!(codes(&design), ["eagle.pcb.outline-open"]);
    assert_eq!(design.diagnostics[0].severity, Severity::Warning);
    assert_eq!(design.board.unwrap().outlines.len(), 1);
}

#[test]
fn a_wide_line_inside_the_outline_is_a_slot() {
    // LG-EPCB-8.2
    let plain = r#"<wire x1="3" y1="3" x2="3" y2="7" width="1" layer="20"/>"#;
    let design = with_drawing(plain);
    assert!(design.diagnostics.is_empty(), "{:?}", design.diagnostics);
    let hole = &design.board.unwrap().holes[0];
    assert_eq!(hole.position, mm(3.0, 5.0));
    assert_eq!(hole.drill.slot_length, Some(5_000_000));
    assert_eq!(hole.drill.slot_rotation, 90.0);
    assert!(!hole.drill.plated);
}

/// The four sides of a rectangle as lines of this width on the layer of the outline.
fn sides([x0, y0, x1, y1]: [f64; 4], width: f64) -> String {
    let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)];
    let side = |ends: &[(f64, f64)]| {
        let ((x1, y1), (x2, y2)) = (ends[0], ends[1]);
        format!(r#"<wire x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" width="{width}" layer="20"/>"#)
    };
    corners.windows(2).map(side).collect()
}

#[test]
fn a_closed_outline_of_wide_lines_is_the_edge() {
    // LG-EPCB-8.2
    let slot = r#"<wire x1="-20" y1="-15" x2="-10" y2="-15" width="1" layer="20"/>"#;
    let open = r#"<wire x1="-20" y1="-10" x2="-10" y2="-10" width="0" layer="20"/>"#;
    let plain = sides([-30.0, -30.0, 50.0, 40.0], 0.5) + slot + open;
    let design = with_drawing(&plain);
    let board = design.board.as_ref().unwrap();
    assert_eq!(board.outlines.len(), 1);
    assert_eq!(board.outlines[0].bbox().max, mm(50.0, 40.0));
    assert_eq!(board.cutouts[0].bbox().max, mm(20.0, 10.0));
    let holes: Vec<_> = board.holes.iter().map(|h| h.position).collect();
    assert_eq!(holes, [mm(-15.0, -15.0)]);
    assert_eq!(codes(&design), ["eagle.pcb.outline-open"]);
}

#[test]
fn a_slot_can_begin_at_the_edge() {
    // LG-EPCB-8.2
    let plain = r#"<wire x1="0" y1="0" x2="5" y2="5" width="1" layer="20"/>"#;
    let design = with_drawing(plain);
    let board = design.board.as_ref().unwrap();
    assert_eq!(board.outlines[0].bbox().max, mm(20.0, 10.0));
    assert_eq!(board.holes.len(), 1);
}

#[test]
fn a_package_draws_its_dimensions() {
    // LG-EPCB-5.5
    let package = r#"<eagle><drawing><library><packages><package name="P">
        <dimension x1="0" y1="0" x2="20" y2="0" x3="10" y3="12" textsize="1" layer="47"/>
        </package></packages></library></drawing></eagle>"#;
    let design = read_any("own.lbr", package.as_bytes()).unwrap();
    assert!(design.diagnostics.is_empty(), "{:?}", design.diagnostics);
    assert_eq!(board_texts(&design.footprints[0]), ["20.00"]);
}

#[test]
fn packages_draw_up_to_a_limit() {
    // LG-EPCB-3.6
    let package = |name: &str, lines: usize| {
        let line = r#"<wire x1="0" y1="0" x2="1" y2="0" width="0.1" layer="21"/>"#;
        format!(r#"<package name="{name}">{}</package>"#, line.repeat(lines))
    };
    let packages = package("BIG", 3_000) + &package("SMALL", 1);
    let element = |i: usize| {
        let package = if i < 400 { "BIG" } else { "SMALL" };
        format!(r#"<element name="U{i}" library="l" package="{package}" value="" x="0" y="0"/>"#)
    };
    let elements: String = (0..401).map(element).collect();
    let xml = format!(
        r#"<eagle><drawing><board><plain>{EDGE}</plain><libraries><library name="l"><packages>{packages}
        </packages></library></libraries><elements>{elements}</elements></board></drawing></eagle>"#
    );
    let design = read_any("big.brd", xml.as_bytes()).unwrap();
    assert_eq!(codes(&design), ["eagle.pcb.too-large"]);
    let board = design.board.unwrap();
    assert_eq!(board.components.len(), 401);
    let drawn = |part: usize| {
        board
            .graphics
            .iter()
            .filter(|g| g.component == Some(part))
            .count()
    };
    assert_eq!(
        [drawn(0), drawn(332), drawn(333), drawn(400)],
        [3_000, 3_000, 0, 1]
    );
}

#[test]
fn a_part_has_its_pads_texts_and_attributes() {
    // LG-EPCB-3.1, LG-EPCB-3.4, LG-EPCB-4.3, LG-EPCB-4.4, LG-EPCB-4.5, LG-EPCB-6.1
    let board = Sample {
        elements: r#"<element name="U1" library="parts" package="DUO" value="10k" x="5" y="5" rot="R90">
            <attribute name="MPN" value="ABC-1"/></element>"#,
        ..Sample::default()
    }
    .board();
    let part = &board.components[0];
    assert_eq!(
        (part.designator.as_str(), part.value.as_str()),
        ("U1", "10k")
    );
    assert_eq!(
        (part.position, part.rotation, part.side),
        (mm(5.0, 5.0), 90.0, Side::Top)
    );
    assert_eq!(part.footprint, "DUO");
    assert_eq!(part.library.as_deref(), Some("parts"));
    assert_eq!(part.properties["MPN"], "ABC-1");
    assert_eq!(part.properties["description"], "Two pads in a row");
    let [first, second, third] = &board.pads[..] else {
        panic!("{} pads", board.pads.len());
    };
    assert_eq!((first.position, first.rotation), (mm(5.0, 4.0), 90.0));
    assert_eq!((&first.shape, first.kind), (&PadShape::Rect, PadKind::Smd));
    assert_eq!((first.mask, first.paste), ([true, false], [true, false]));
    assert_eq!(first.mask_margin, Some(101_600));
    assert_eq!(
        (&second.shape, second.paste),
        (&PadShape::Circle, [false; 2])
    );
    // A ring of a quarter of the drill, which is less than the least one of 10 mil.
    assert_eq!(
        (third.size.width, third.size.height),
        (3_016_000, 1_508_000)
    );
    assert_eq!((third.position, third.rotation), (mm(2.0, 5.0), 180.0));
    assert_eq!(third.drill.unwrap().diameter, 1_000_000);
    let texts: Vec<_> = board
        .texts
        .iter()
        .map(|t| (t.text.text.as_str(), t.role))
        .collect();
    let expected = [
        ("U1", TextRole::Designator),
        ("10k", TextRole::Value),
        ("ABC-1", TextRole::Plain),
    ];
    assert_eq!(texts, expected);
}

#[test]
fn a_mirrored_part_is_on_the_bottom() {
    // LG-EPCB-3.2, LG-EPCB-3.3
    let board = Sample {
        elements: r#"<element name="U1" library="parts" package="DUO" value="" x="5" y="5" rot="MR90"/>"#,
        ..Sample::default()
    }
    .board();
    let part = &board.components[0];
    assert_eq!((part.side, part.rotation), (Side::Bottom, 90.0));
    let bottom = LayerSpan {
        from: Layer::BOTTOM_COPPER,
        to: Layer::BOTTOM_COPPER,
    };
    assert_eq!(board.pads[0].copper, Some(bottom));
    assert_eq!(board.pads[0].mask, [false, true]);
    // (1, 0.5) turned is (-0.5, 1), and mirrored (0.5, 1).
    assert_eq!(board.pads[1].position, mm(5.5, 6.0));
    // The frame of the model puts the pads where the file has them.
    assert_eq!(part.local_to_board(mm(1.0, 0.5)), mm(5.5, 6.0));
    let silk = board
        .graphics
        .iter()
        .find(|g| g.component == Some(0))
        .unwrap();
    assert_eq!(silk.layer, Layer::Silkscreen(Side::Bottom));
    assert!(board.texts[0].text.style.mirrored);
}

#[test]
fn a_smashed_part_has_its_texts_where_it_says() {
    // LG-EPCB-6.2
    let board = Sample {
        elements: r#"<element name="U1" library="parts" package="DUO" value="10k" x="5" y="5" smashed="yes">
            <attribute name="NAME" x="7" y="8" size="1" layer="25" rot="R180"/>
            <attribute name="VALUE" x="7" y="9" size="1" layer="27" display="off"/>
            <attribute name="MPN" value="ABC-1" x="1" y="9" size="1" layer="27" display="both"/>
            </element>"#,
        ..Sample::default()
    }
    .board();
    assert_eq!(board_texts(&board), ["U1", "MPN = ABC-1"]);
    assert_eq!(board.texts[0].text.position, mm(7.0, 8.0));

    // What the drawing says stays where the package has it.
    let xml = format!(
        r#"<eagle><drawing><board><plain>{EDGE}</plain><libraries><library name="l"><packages><package name="P">
        <text x="1" y="1" size="1" layer="21">&gt;DRAWING_NAME</text><text x="1" y="1" size="1" layer="21">&gt;NAME</text>
        <text x="1" y="1" size="1" layer="21">&gt;GONE</text></package></packages></library></libraries><elements>
        <element name="U1" library="l" package="P" value="" x="0" y="0" smashed="yes"/></elements></board></drawing></eagle>"#
    );
    let board = read_any("clock.brd", xml.as_bytes())
        .unwrap()
        .board
        .unwrap();
    assert_eq!(board_texts(&board), ["clock"]);
}

#[test]
fn drawing_and_part_placeholders_ignore_ascii_case() {
    // LG-EPCB-6.1
    let xml = format!(
        r#"<eagle><drawing><board><plain>{EDGE}
        <text x="1" y="1" size="1" layer="21">&gt;drawing_name</text>
        <text x="1" y="2" size="1" layer="21">&gt;rev</text></plain>
        <attributes><attribute name="Rev" value="A1"/></attributes>
        <libraries>{PACKAGE}</libraries><elements>
        <element name="U1" value="10k" library="parts" package="DUO">
        <attribute name="Mpn" value="ABC-1"/></element></elements>
        </board></drawing></eagle>"#
    );
    let design = read_any("folder/amp.rev.brd", xml.as_bytes()).unwrap();
    let board = design.board.unwrap();
    assert_eq!(board_texts(&board), ["amp.rev", "A1", "U1", "10k", "ABC-1"]);
    assert_eq!(board.components[0].properties["Mpn"], "ABC-1");
}

#[test]
fn a_text_stays_readable() {
    // LG-EPCB-6.3, LG-EPCB-6.4
    let plain = r#"
        <text x="1" y="1" size="2" layer="21" font="vector" ratio="10" rot="R180">A</text>
        <text x="1" y="1" size="2" layer="21" font="vector" rot="SR180" align="top-center">B</text>
        <text x="1" y="1" size="2" layer="22" rot="MR270">C</text>
        <text x="1" y="1" size="2" layer="21">&gt;DRAWING_NAME</text>
        <text x="1" y="1" size="2" layer="21">&gt;NOWHERE</text>"#;
    let design = with_drawing(plain);
    assert_eq!(codes(&design), ["eagle.pcb.text-without-value"]);
    let board = design.board.unwrap();
    let [a, b, c, name] = &board.texts[..] else {
        panic!("{} texts", board.texts.len());
    };
    assert_eq!(a.text.rotation, 0.0);
    assert_eq!(
        (a.text.style.h_align, a.text.style.v_align),
        (HAlign::Right, VAlign::Top)
    );
    assert_eq!(
        (a.text.style.thickness, a.text.style.height),
        (200_000, 1_800_000)
    );
    assert_eq!(b.text.rotation, 180.0);
    assert_eq!(
        (b.text.style.h_align, b.text.style.v_align),
        (HAlign::Center, VAlign::Top)
    );
    // Seen from below this one reads from the bottom to the top.
    assert_eq!((c.text.rotation, c.text.style.mirrored), (270.0, true));
    assert_eq!(c.text.style.font.as_deref(), Some("Arial"));
    assert_eq!(name.text.text, "clock");
}

const SIGNALS: &str = r#"<signal name="GND" class="1">
    <contactref element="U1" pad="1"/><contactref element="U1" pad="3"/>
    <wire x1="4" y1="5" x2="4" y2="8" width="0.3" layer="1"/>
    <wire x1="4" y1="5" x2="8" y2="8" width="0" layer="19"/>
    <wire x1="4" y1="8" x2="6" y2="8" width="0.3" layer="2" curve="180"/>
    <via x="4" y="8" extent="1-16" drill="0.3"/>
    <via x="6" y="8" extent="1-2" drill="0.6" diameter="1.2" shape="octagon"/>
    <polygon width="0.2" layer="16" isolate="0.4" rank="2" orphans="yes" thermals="no">
    <vertex x="1" y="1"/><vertex x="9" y="1" curve="90"/><vertex x="9" y="9"/></polygon>
    <polygon width="0.2" layer="16" pour="cutout">
    <vertex x="1" y="1"/><vertex x="2" y="1"/><vertex x="2" y="2"/></polygon></signal>
    <signal name=""><contactref element="U1" pad="2"/></signal>"#;

const RULES: &str = r#"<classes><class number="0" name="default"/><class number="1" name="power"/></classes>
    <designrules name="default"><param name="layerSetup" value="(1+2*16)"/>
    <param name="mtCopper" value="0.035mm 0.0175mm 0mm 0mm 0mm 0mm 0mm 0mm 0mm 0mm 0mm 0mm 0mm 0mm 0mm 0.035mm"/>
    <param name="mtIsolate" value="0.2mm 1.2mm"/>
    <param name="rlMinViaInner" value="4mil"/><param name="rvViaInner" value="0.1"/>
    <param name="mlViaStopLimit" value="0.5mm"/></designrules>"#;

fn routed() -> Design {
    Sample {
        layers: r#"<layer number="2" name="Ground"/>"#,
        before_elements: RULES,
        elements: r#"<element name="U1" library="parts" package="DUO" value="" x="5" y="5">
            <attribute name="MPN" value="ABC-1"/></element>"#,
        signals: SIGNALS,
        ..Sample::default()
    }
    .read()
}

#[test]
fn signals_join_pads_tracks_and_vias() {
    // LG-EPCB-7.1, LG-EPCB-5.1, LG-EPCB-4.6
    let design = routed();
    let board = design.board.unwrap();
    let nets: Vec<_> = board.nets.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(nets, ["GND", "N$1"]);
    assert_eq!(board.nets[0].class.as_deref(), Some("power"));
    let of_pads: Vec<_> = board.pads.iter().map(|p| p.net).collect();
    assert_eq!(of_pads, [Some(0), Some(1), Some(0)]);
    assert_eq!(board.tracks.len(), 2, "an airwire is no track");
    assert_eq!(board.tracks[1].layer, Layer::Copper(1));
    let arc = Shape::Arc {
        center: mm(5.0, 8.0),
        radius: 1_000_000,
        start_angle: 180.0,
        sweep: 180.0,
    };
    assert_eq!(board.tracks[1].shape, arc);
    let [through, blind] = &board.vias[..] else {
        panic!("{} vias", board.vias.len());
    };
    assert_eq!(through.span, LayerSpan::THROUGH);
    assert_eq!(through.diameter, 300_000 + 2 * 203_200);
    assert_eq!(
        through.layer_diameters,
        [(Layer::Copper(1), 300_000 + 2 * 101_600)]
    );
    assert_eq!(through.mask, [ViaMask::Covered; 2]);
    assert_eq!(blind.span.to, Layer::Copper(1));
    let open = ViaMask::Open {
        diameter: 1_200_000 + 2 * 101_600,
    };
    assert_eq!(blind.mask, [open, ViaMask::Covered]);
}

#[test]
fn shallow_tracks_and_closing_polygon_arcs_reach_their_endpoints() {
    // LG-EPCB-5.2, LG-EPCB-5.3
    let board = Sample {
        signals: r#"<signal name="N">
            <wire x1="0" y1="4" x2="20" y2="4" curve="0.05" width="0.2" layer="1"/>
            <polygon layer="1" width="0.2"><vertex x="0" y="4"/>
            <vertex x="20" y="4" curve="-0.05"/></polygon></signal>"#,
        ..Sample::default()
    }
    .board();
    let track = &board.tracks[0].shape;
    let [start, middle, end] = track.start_mid_end().unwrap();
    assert_eq!((start, end), (mm(0.0, 4.0), mm(20.0, 4.0)));
    assert!(middle.y < start.y);
    let Shape::Arc { center, sweep, .. } = *track else {
        panic!("expected an arc");
    };
    let outline = &board.zones[0].outline;
    assert_eq!(outline.start, start);
    assert_eq!(
        outline.segments,
        [
            PathSegment::Line { to: end },
            PathSegment::Arc {
                center,
                to: start,
                sweep: -sweep
            },
        ]
    );
}

#[test]
fn vias_can_be_the_only_evidence_of_inner_layers() {
    // LG-EPCB-2.1, LG-EPCB-4.6
    let board = Sample {
        signals: r#"<signal name="VCC">
            <via x="2" y="3" drill="0.2" extent="1-2"/>
            <via x="5" y="4" drill="0.2" extent="15-2"/>
            <via x="8" y="5" drill="0.2" extent="15-16"/>
            <via x="9" y="8" drill="0.2"/></signal>"#,
        ..Sample::default()
    }
    .board();
    assert_eq!(board.copper_layer_count, 4);
    let [top, buried, bottom, through] = &board.vias[..] else {
        panic!("{} vias", board.vias.len());
    };
    assert_eq!(top.span.from, Layer::TOP_COPPER);
    assert_eq!(top.span.to, Layer::Copper(1));
    assert_eq!(buried.span.from, top.span.to);
    assert_eq!(buried.span.to, Layer::Copper(2));
    assert_eq!(buried.mask, [ViaMask::Covered; 2]);
    assert_eq!(bottom.span.from, buried.span.to);
    assert_eq!(bottom.span.to, Layer::BOTTOM_COPPER);
    assert_eq!(through.span, LayerSpan::THROUGH);
    assert!(board.vias.iter().all(|v| v.net == Some(0)));
}

#[test]
fn a_bad_extent_never_makes_a_through_via() {
    // LG-EPCB-4.6, LG-CORE-1.5
    let design = Sample {
        before_elements: RULES,
        signals: r#"<signal name="N">
            <via x="1" y="1" drill="0.2" extent="1-X"/>
            <via x="2" y="1" drill="0.2" extent="2-2"/>
            <via x="3" y="1" drill="0.2" extent="8-16"/>
            <via x="4" y="1" drill="0.2" extent="0-16"/></signal>"#,
        ..Sample::default()
    }
    .read();
    assert_eq!(codes(&design), ["eagle.pcb.via-without-layers"]);
    assert_eq!(design.diagnostics[0].items, ["1-X", "2-2", "8-16", "0-16"]);
    assert_eq!(design.board.unwrap().vias, []);
}

#[test]
fn a_pour_has_settings_and_no_copper() {
    // LG-EPCB-7.2, LG-EPCB-7.3
    let design = routed();
    assert_eq!(
        codes(&design),
        ["eagle.pcb.pours-without-copper", "eagle.pcb.via-shape"]
    );
    assert_eq!(design.diagnostics[0].severity, Severity::Info);
    let board = design.board.unwrap();
    let [pour, cutout] = &board.zones[..] else {
        panic!("{} zones", board.zones.len());
    };
    assert_eq!((pour.layer, pour.net), (Layer::BOTTOM_COPPER, Some(0)));
    assert_eq!(pour.fill.len(), 0);
    let settings = pour.settings.as_ref().unwrap();
    assert_eq!(
        (settings.clearance, settings.min_width),
        (Some(400_000), Some(200_000))
    );
    assert_eq!(settings.pads, Some(PadJoin::Solid));
    assert_eq!(settings.islands, Some(Islands::Keep));
    // The side from (9, 1) to (9, 9) is a quarter of a circle to the right.
    assert_eq!(
        pour.outline.bbox().max.x,
        5_000_000 + (32.0f64.sqrt() * 1e6).round() as i64
    );
    assert!(cutout.keepout.unwrap().pours);
    assert!(!cutout.keepout.unwrap().tracks);
}

#[test]
fn the_rules_give_the_stack_up() {
    // LG-EPCB-2.3, LG-EPCB-2.4
    let board = routed().board.unwrap();
    assert_eq!(board.copper_layer_count, 3);
    assert_eq!(
        board.thickness,
        35_000 + 200_000 + 17_500 + 1_200_000 + 35_000
    );
    let core = &board.stackup[3];
    assert_eq!(
        (core.material, core.thickness),
        (StackMaterial::Dielectric, 1_200_000)
    );
    let names: Vec<_> = board.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names[..3], ["Top", "Ground", "Bottom"]);
    assert!(names.contains(&"tPlace"));
}

#[test]
fn drawings_go_to_their_layers() {
    // LG-EPCB-2.2, LG-EPCB-5.3, LG-EPCB-5.4, LG-EPCB-4.7
    let design = Sample {
        layers: r#"<layer number="120" name="Notes"/>"#,
        plain: r#"<circle x="5" y="5" radius="1" width="0" layer="51"/>
            <rectangle x1="1" y1="1" x2="3" y2="2" layer="120" rot="R90"/>
            <rectangle x1="1" y1="1" x2="3" y2="2" layer="41"/>
            <hole x="2" y="2" drill="1.5"/>
            <wire x1="0" y1="0" x2="1" y2="1" width="0.1" layer="5"/>
            <comet x="1"/>"#,
        ..Sample::default()
    }
    .read();
    assert_eq!(
        codes(&design),
        ["eagle.pcb.layer-missing", "eagle.pcb.unknown-element"]
    );
    let board = design.board.unwrap();
    let disc = &board.graphics[4];
    assert_eq!(
        (disc.layer, disc.filled),
        (Layer::Fabrication(Side::Top), true)
    );
    let turned = &board.graphics[5];
    assert_eq!(turned.layer, Layer::Mechanical(120));
    assert_eq!(turned.shape.bbox().min, mm(1.5, 0.5));
    assert_eq!(turned.shape.bbox().max, mm(2.5, 2.5));
    let keepout = board.zones[0].keepout.unwrap();
    assert_eq!(board.zones[0].layer, Layer::TOP_COPPER);
    assert!(keepout.tracks && keepout.pours && !keepout.vias);
    assert!(!board.holes[0].drill.plated);
    assert!(board.layers.iter().any(|l| l.name == "Notes"));
}

#[test]
fn a_dimension_is_drawn_with_its_length() {
    // LG-EPCB-5.5
    let board = Sample {
        plain: r#"<dimension x1="0" y1="0" x2="20" y2="1" x3="10" y3="12" textsize="1" layer="47"
            dtype="horizontal" unit="inch" precision="3" visible="yes"/>"#,
        ..Sample::default()
    }
    .board();
    assert_eq!(board.texts[0].text.text, "0.787inch");
    let is_level = |g: &&ecad_model::board::Graphic| {
        let (from, to) = (mm(0.0, 12.0), mm(20.0, 12.0));
        g.shape
            == Shape::Line {
                start: from,
                end: to,
            }
    };
    assert!(board.graphics.iter().any(|g| is_level(&g)));
}

#[test]
fn variants_leave_parts_out() {
    // LG-EPCB-3.5
    let design = Sample {
        before_elements: r#"<variantdefs><variantdef name="lite"/><variantdef name="lite"/></variantdefs>"#,
        elements: r#"<element name="U1" library="parts" package="DUO" value="1" x="5" y="5">
            <variant name="lite" populate="no"/></element>
            <element name="U2" library="parts" package="DUO" value="1" x="9" y="5" populate="no">
            <variant name="lite" value="2"/></element>"#,
        ..Sample::default()
    }
    .read();
    let lite = design.variant("lite").unwrap();
    assert_eq!(design.variants.len(), 2);
    assert_eq!(design.variants[1].parts.len(), 0);
    assert_eq!(lite.not_fitted().collect::<Vec<_>>(), ["U1"]);
    assert_eq!(lite.part("U2").unwrap().fields["Value"], "2");
    assert!(design.board.unwrap().components[1].do_not_populate);
}

#[test]
fn references_that_lead_nowhere_are_told() {
    // LG-EPCB-3.1, LG-EPCB-7.1
    let design = Sample {
        elements: r#"<element name="U1" library="parts" package="GONE" value="" x="5" y="5"/>"#,
        signals: r#"<signal name="A"><contactref element="U1" pad="9"/></signal>"#,
        ..Sample::default()
    }
    .read();
    assert_eq!(
        codes(&design),
        ["eagle.pcb.package-missing", "eagle.pcb.pad-missing"]
    );
    assert_eq!(design.diagnostics[1].items, ["U1.9"]);
}

#[test]
fn managed_libraries_are_told_apart_by_their_address() {
    // LG-EPCB-3.1, LG-EPCB-3.4
    let library = |urn: &str, dx: u8| {
        format!(
            r#"<library name="cloud" urn="{urn}"><packages><package name="P">
            <smd name="1" x="0" y="0" dx="{dx}" dy="1" layer="1"/></package></packages>
            <packages3d><package3d name="Body {dx}" urn="{urn}/3d"/></packages3d></library>"#
        )
    };
    let libraries = library("urn:a", 1) + &library("urn:b", 3);
    let xml = format!(
        r#"<eagle version="9"><drawing><board><libraries>{libraries}</libraries><elements>
        <element name="U1" library="cloud" library_urn="urn:b" package="P" package3d_urn="urn:b/3d"
        value="" x="0" y="0"/></elements></board></drawing></eagle>"#
    );
    let design = read_any("a.brd", xml.as_bytes()).unwrap();
    let board = design.board.unwrap();
    assert_eq!(board.pads[0].size.width, 3_000_000);
    assert_eq!(board.components[0].properties["3D package"], "Body 3");
}

#[test]
fn a_local_package_wins_over_a_cloud_package_of_the_same_name() {
    // LG-EPCB-3.1, LG-EPCB-7.1
    let cloud = PACKAGE.replace("name=\"parts\"", "name=\"parts\" urn=\"urn:other\"");
    let cloud = cloud.replace("dx=\"1\"", "dx=\"3\"");
    let file = format!(
        r#"<eagle><drawing><board><libraries>{cloud}{PACKAGE}</libraries>
        <elements><element name="U1" library="parts" package="DUO"/></elements>
        <signals><signal name="A"><contactref element="U1" pad="1"/></signal></signals>
        </board></drawing></eagle>"#
    );
    let board = read_any("a.brd", file.as_bytes()).unwrap().board.unwrap();
    assert_eq!(board.pads[0].size.width, 1_000_000);
    assert_eq!(board.pads[0].net, Some(0));
}

#[test]
fn a_library_gives_its_footprints() {
    // LG-EPCB-9.1
    let xml = format!(
        r#"<eagle version="9"><drawing>{}</drawing></eagle>"#,
        PACKAGE.replace(r#" name="parts""#, "")
    );
    assert_eq!(identify("x", xml.as_bytes()), Some(FileKind::EagleLibrary));
    let design = read_any("parts.lbr", xml.as_bytes()).unwrap();
    let [footprint] = &design.footprints[..] else {
        panic!("{} footprints", design.footprints.len());
    };
    let part = &footprint.components[0];
    assert_eq!(
        (part.designator.as_str(), part.value.as_str()),
        ("REF**", "DUO")
    );
    assert_eq!(part.library.as_deref(), Some("parts"));
    assert_eq!(footprint.pads.len(), 3);
    assert_eq!(footprint.pads[2].position, mm(0.0, 3.0));
}

#[test]
fn a_binary_board_is_the_same_as_its_design() {
    // LG-EAGLE-1.2, LG-EAGLE-2.7, LG-EAGLE-3.2, LG-EAGLE-3.6, LG-EAGLE-4.1, LG-EAGLE-4.2, LG-EAGLE-4.3
    assert_eq!(identify("board.bin", OPEN_LOG), Some(FileKind::EagleBoard));
    let design = read_any("open-log.brd", OPEN_LOG).unwrap();
    assert_eq!(design.source.version.as_deref(), Some("5.9"));
    let board = design.board.unwrap();
    assert_eq!(
        (board.components.len(), board.pads.len(), board.vias.len()),
        (17, 80, 12)
    );
    assert_eq!(board.nets.len(), 17);
    let size = board.outlines[0].bbox();
    assert_eq!((size.min, size.max), (mm(0.0, 0.0), mm(15.24, 19.05)));
    let part = |name: &str| board.components.iter().find(|c| c.designator == name);
    let controller = part("U1").unwrap();
    assert_eq!(
        (controller.value.as_str(), controller.footprint.as_str()),
        ("ATMEGA328", "TQFP32-08")
    );
    assert_eq!(part("U3").unwrap().side, Side::Bottom);
    let ground = board.nets.iter().position(|n| n.name == "GND");
    let of_controller = board.pads.iter().filter(|p| {
        let owner = p.component.and_then(|c| board.components.get(c));
        p.net == ground && owner.is_some_and(|c| c.designator == "U1")
    });
    let grounded: Vec<_> = of_controller.map(|p| p.number.as_str()).collect();
    assert_eq!(grounded, ["3", "5", "21"]);
}

#[test]
fn tracks_of_a_binary_board_end_on_its_pads() {
    // LG-EAGLE-2.7, LG-EPCB-7.1
    let board = read_any("open-log.brd", OPEN_LOG).unwrap().board.unwrap();
    let ends: Vec<_> = board
        .tracks
        .iter()
        .filter_map(|t| match t.shape {
            Shape::Line { start, end } => Some((t.net, [start, end])),
            _ => None,
        })
        .collect();
    let joined = |pad: &&ecad_model::board::Pad| {
        let near = |p: &Point| p.distance(pad.position) < 20_000.0;
        ends.iter()
            .any(|(net, ends)| *net == pad.net && ends.iter().any(near))
    };
    let with_net: Vec<_> = board.pads.iter().filter(|p| p.net.is_some()).collect();
    let count = with_net.iter().filter(|p| joined(p)).count();
    // The others are joined by the pours.
    assert!(
        count * 4 > with_net.len() * 3,
        "{count} of {}",
        with_net.len()
    );
}

#[test]
fn only_the_kind_inside_the_drawing_counts() {
    // LG-EAGLE-1.2, LG-CORE-1.1
    let sheet = b"<eagle><!-- <board/> --><drawing><schematic><libraries><library/>\
                  </libraries></schematic></drawing></eagle>";
    assert_eq!(identify("x.brd", sheet), Some(FileKind::EagleSchematic));
    let library = b"<eagle><drawing><library><description><![CDATA[<board/>]]></description>\
                    </library></drawing></eagle>";
    assert_eq!(identify("x.sch", library), Some(FileKind::EagleLibrary));
    let foreign = b"<other><eagle><drawing><board/></drawing></eagle></other>";
    assert_eq!(identify("x.brd", foreign), None);
    assert_eq!(
        read_any("x.brd", foreign).unwrap_err(),
        Error::UnknownFormat
    );
    let prologue = " ".repeat(5000);
    let board = format!("<!--{prologue}--><eagle><drawing><board/></drawing></eagle>");
    assert_eq!(identify("x", board.as_bytes()), Some(FileKind::EagleBoard));
}

#[test]
fn a_file_without_a_drawing_is_an_error() {
    // LG-EAGLE-1.4
    let read = |xml: &str| read_any("a.brd", xml.as_bytes()).unwrap_err();
    assert!(matches!(
        read("<eagle><drawing><boardname/></drawing></eagle>"),
        Error::Damaged(_)
    ));
    assert!(matches!(read("<eagle version=\"9\"/>"), Error::Damaged(_)));
    assert!(matches!(
        read("<eagle version=\"9\"><drawing>"),
        Error::Damaged(_)
    ));
}

#[test]
fn damaged_files_do_not_panic() {
    // LG-EAGLE-1.5
    for length in (0..OPEN_LOG.len()).step_by(211) {
        drop(read_any("a.brd", &OPEN_LOG[..length]));
    }
    let mut bytes = OPEN_LOG.to_vec();
    // Every byte of the records once, in steps that reach all places of a record.
    for at in (0..bytes.len()).step_by(101) {
        for mask in [0xFF, 0x80, 0x01] {
            drop(read_with_byte("a.brd", &mut bytes, at, |b| b ^ mask));
        }
    }
    assert_eq!(bytes, OPEN_LOG);
}

#[test]
fn damaged_numbers_do_not_panic() {
    // LG-EAGLE-1.5, LG-EPCB-1.1
    let numbers = [
        "1e308",
        "-1e308",
        "NaN",
        "inf",
        "",
        "-5",
        "0",
        "99999999999999999999",
    ];
    let whole = |number: &str| {
        let changed = SIGNALS
            .replace("\"4\"", &format!("\"{number}\""))
            .replace("0.3", number);
        let package = format!(
            r#"<element name="U1" library="parts" package="DUO" value="" x="{number}" y="5" rot="MR{number}"/>"#
        );
        let plain = format!(
            r#"<text x="{number}" y="1" size="{number}" distance="{number}" layer="21">A</text>
            <dimension x1="{number}" y1="0" x2="{number}" y2="1" x3="10" y3="12" textsize="{number}"
            precision="{number}" layer="47"/>
            <circle x="{number}" y="{number}" radius="{number}" width="{number}" layer="{number}"/>
            <wire x1="1" y1="1" x2="2" y2="{number}" curve="{number}" width="{number}" layer="21"/>"#
        );
        Sample {
            before_elements: &RULES.replace("4mil", number).replace("0.1", number),
            elements: &package,
            signals: &changed,
            plain: &plain,
            ..Sample::default()
        }
        .board()
    };
    for number in numbers {
        assert_eq!(whole(number).components.len(), 1, "{number}");
    }
}
