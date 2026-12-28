//! Reads small drawings that the tests write, in the layout of each release.

mod drawing;

use drawing::{BOARD, CIRCLE, Code, Drawing, Key, NM_PER_MIL, RECT, SYMBOL, Shape};
use ecad_model::board::{Pad, PadKind};
use ecad_model::geometry::HAlign;
use ecad_model::layer::Side;
use ecad_model::{Board, Design, Layer, Point};
use legacy_pcb_tools::{Error, read_any};

const RELEASES: [u16; 6] = [162, 166, 172, 174, 181, 190];

const OUTLINE: Code = (1, 0xEA);
const CUTOUT: Code = (1, 0xE9);
const TOP: Code = (6, 0);
const INNER: Code = (6, 1);
const BOTTOM: Code = (6, 2);
const PRINT: Code = (9, 0xF7);
const DESIGNATOR: Code = (0x0D, 0xFB);

const SQUARE: Shape = Shape {
    kind: RECT,
    size: [40, 60],
};
const ROUND: Shape = Shape {
    kind: CIRCLE,
    size: [50, 50],
};

fn mil(x: i64, y: i64) -> Point {
    Point::new(x * NM_PER_MIL, y * NM_PER_MIL)
}

fn ring(from: [i32; 2], to: [i32; 2]) -> [[i32; 2]; 5] {
    let ([a, b], [c, d]) = (from, to);
    [[a, b], [c, b], [c, d], [a, d], [a, b]]
}

/// An empty board of three copper layers with an outline.
fn plain(release: u16) -> Drawing {
    let mut drawing = Drawing::new(release, BOARD);
    drawing.copper(&[("TOP", 0), ("GND", 0), ("BOTTOM", 0)]);
    drawing.figure(OUTLINE, 0, &ring([0, 0], [2000, 1000]), 0);
    drawing
}

fn open(drawing: &Drawing) -> Design {
    read_any("small.brd", &drawing.bytes()).expect("the drawing opens")
}

fn board(drawing: &Drawing) -> Board {
    let design = open(drawing);
    assert!(design.diagnostics.is_empty(), "{:?}", design.diagnostics);
    design.board.expect("a board")
}

fn codes(design: &Design) -> Vec<&str> {
    let codes = design.diagnostics.iter().map(|d| d.code.as_str());
    codes.collect()
}

/// A part with one square pad in the top layer and one round pad through the board, 50 to each side of its middle.
struct Part {
    name: &'static str,
    at: [i32; 2],
    /// Thousandths of a degree.
    turned: i32,
    is_bottom: bool,
    nets: [Key; 2],
}

/// Adds the parts as placements of one footprint. Gives the placements.
fn place(drawing: &mut Drawing, parts: &[Part]) -> Vec<Key> {
    let (g, h) = (drawing.g(), drawing.h());
    let open = Shape {
        size: [48, 68],
        ..SQUARE
    };
    let square = drawing.padstack("SQUARE", 0, &[Some(SQUARE)], Some(open));
    let round = drawing.padstack("ROUND", 25, &[Some(ROUND); 3], None);
    let mut pins = Vec::new();
    for (number, x, padstack) in [("1", -50, square), ("2", 50, round)] {
        let number = drawing.string(number);
        let words = [(2, number), (4 + h, x), (6 + h, padstack)];
        pins.push(drawing.add(0x0D, [0; 3], 10 + g + h, &words));
    }
    let mut placed = Vec::new();
    let mut uses = Vec::new();
    for part in parts {
        let name = drawing.string(part.name);
        let part_use = drawing.add(0x07, [0; 3], 10 + 2 * g, &[(5 + 2 * g, name)]);
        let [x, y] = part.at;
        let words = [
            (3 + 7 * g, part_use),
            (6 + g, part.turned),
            (7 + g, x),
            (8 + g, y),
        ];
        let side = u8::from(part.is_bottom);
        let key = drawing.add(0x2D, [0, side, 0], 16 + 2 * g, &words);
        for (pin, net) in pins.iter().zip(part.nets) {
            let words = [(3, net), (6 + g, key), (8 + g, *pin)];
            drawing.add(0x32, [0; 3], 19 + 2 * g, &words);
        }
        placed.push(key);
        uses.push(part_use);
    }
    let name = drawing.string("SMALL");
    let len = 17 + drawing.since(164) + g;
    let footprint = drawing.add(0x2B, [0; 3], len, &[(2, name)]);
    let head = drawing.chain(&placed, footprint);
    drawing.set(footprint, 9, head);
    let kind = drawing.string("RESISTOR");
    let device = drawing.add(0x06, [0; 3], 9 + g, &[(3, kind)]);
    let head = drawing.chain(&uses, device);
    drawing.set(device, 5, head);
    let value = drawing.field(0x02, "10k");
    let head = drawing.chain(&[value], device);
    drawing.set(device, 8, head);
    placed
}

fn part(name: &'static str, at: [i32; 2], nets: [Key; 2]) -> Part {
    Part {
        name,
        at,
        turned: 0,
        is_bottom: false,
        nets,
    }
}

fn pad<'a>(board: &'a Board, part: &str, number: &str) -> &'a Pad {
    let owner = board.components.iter().position(|c| c.designator == part);
    let mut pads = board.pads.iter().filter(|p| p.component == owner);
    pads.find(|p| p.number == number).expect("the pad")
}

fn net(board: &Board, name: &str) -> Option<usize> {
    board.nets.iter().position(|n| n.name == name)
}

#[test]
fn boards_of_every_release_open() {
    // LG-ALLEGRO-1.1 LG-ALLEGRO-2.1 LG-ALLEGRO-3.1 LG-ALLEGRO-3.2 LG-ALLEGRO-3.3
    for release in RELEASES {
        let mut drawing = plain(release);
        let (_, power) = drawing.net("POWER");
        let (_, ground) = drawing.net("GROUND");
        let turned = Part {
            turned: 90_000,
            ..part("R1", [500, 500], [power, ground])
        };
        let below = Part {
            turned: 90_000,
            is_bottom: true,
            ..part("R2", [1500, 500], [ground, 0])
        };
        place(&mut drawing, &[turned, below]);
        let design = open(&drawing);
        let version = format!("{}.{}", release / 10, release % 10);
        assert_eq!(design.source.version.as_deref(), Some(version.as_str()));
        let board = board(&drawing);

        let names = board.copper_layers().into_iter();
        let names: Vec<_> = names.map(|layer| board.layer_name(layer)).collect();
        assert_eq!(names, ["TOP", "GND", "BOTTOM"], "{release}");

        let [r1, r2] = &board.components[..] else {
            panic!("{release}: {} parts", board.components.len());
        };
        assert_eq!((r1.designator.as_str(), r1.value.as_str()), ("R1", "10k"));
        assert_eq!((r1.footprint.as_str(), r1.side), ("SMALL", Side::Top));
        assert_eq!((r1.position, r1.rotation), (mil(500, 500), 90.0));
        assert_eq!((r2.side, r2.rotation), (Side::Bottom, 270.0));

        let first = pad(&board, "R1", "1");
        assert_eq!(first.position, mil(500, 450), "{release}");
        assert_eq!(first.net, net(&board, "POWER"));
        // The program mirrors a part from left to right before it turns it.
        let first = pad(&board, "R2", "1");
        assert_eq!(first.position, mil(1500, 550), "{release}");
        assert_eq!(first.net, net(&board, "GROUND"));
        let copper = [Layer::TOP_COPPER, Layer::BOTTOM_COPPER];
        assert_eq!(copper.map(|l| first.copper_on(l).is_some()), [false, true]);
        assert_eq!(first.mask, [false, true]);
        assert_eq!(pad(&board, "R2", "2").net, None);
    }
}

#[test]
fn padstacks_give_the_copper_and_the_hole() {
    // LG-ALLEGRO-3.4
    for release in RELEASES {
        let mut drawing = plain(release);
        place(&mut drawing, &[part("R1", [500, 500], [0, 0])]);
        let board = board(&drawing);
        let square = pad(&board, "R1", "1");
        assert_eq!(square.kind, PadKind::Smd);
        let size = (square.size.width, square.size.height);
        assert_eq!(size, (40 * NM_PER_MIL, 60 * NM_PER_MIL), "{release}");
        assert_eq!(square.mask_margin, Some(4 * NM_PER_MIL));
        let round = pad(&board, "R1", "2");
        assert_eq!(round.kind, PadKind::ThroughHole, "{release}");
        let hole = round.drill.as_ref().map(|d| d.diameter);
        assert_eq!(hole, Some(25 * NM_PER_MIL));
        assert_eq!(round.mask, [false, false]);
    }
}

#[test]
fn a_hole_without_a_land_keeps_its_mask_opening() {
    // LG-ALLEGRO-3.4
    for release in RELEASES {
        let (mut drawing, open) = (plain(release), ROUND);
        let (g, h) = (drawing.g(), drawing.h());
        let stack = drawing.padstack("HOLE", 40, &[None; 3], Some(open));
        let pin = drawing.add(0x0D, [0; 3], 10 + g + h, &[(6 + h, stack)]);
        let place = drawing.add(0x2D, [0; 3], 16 + 2 * g, &[]);
        let words = [(6 + g, place), (8 + g, pin)];
        drawing.add(0x32, [0; 3], 19 + 2 * g, &words);
        let board = board(&drawing);
        let hole = &board.pads[0];
        assert_eq!(hole.kind, PadKind::NonPlated, "{release}");
        assert_eq!(hole.size.width, 40 * NM_PER_MIL);
        assert_eq!(hole.mask_margin, Some(5 * NM_PER_MIL), "{release}");
    }
}

#[test]
fn a_pad_with_changes_has_the_copper_of_its_padstack() {
    // LG-ALLEGRO-3.5
    let mut drawing = plain(190);
    let square = drawing.padstack("SQUARE", 0, &[Some(SQUARE)], None);
    let changed = drawing.add(0x2F, [0; 3], 8, &[(2, square)]);
    let (_, net) = drawing.net("A");
    let number = drawing.string("7");
    let pin = [(2, number), (7, changed)];
    let pin = drawing.add(0x0D, [0; 3], 12, &pin);
    let place = drawing.add(0x2D, [0; 3], 18, &[(8, 300), (9, 400)]);
    drawing.add(0x32, [0; 3], 21, &[(3, net), (7, place), (9, pin)]);
    let board = board(&drawing);
    assert_eq!(pad(&board, "", "7").position, mil(300, 400));
    assert_eq!(board.pads[0].size.width, 40 * NM_PER_MIL);
}

#[test]
fn tracks_and_vias_have_their_nets() {
    // LG-ALLEGRO-4.1 LG-ALLEGRO-4.2 LG-ALLEGRO-5.1
    for release in RELEASES {
        let mut drawing = plain(release);
        let (_, net) = drawing.net("SIGNAL");
        drawing.track(BOTTOM, net, &[[100, 100], [300, 100], [400, 200]], 8);
        let bend = drawing.track(TOP, net, &[], 0);
        let arc = drawing.quarter(bend, [500, 500], 100, 10);
        let head = 12 + 2 * drawing.g();
        drawing.set(bend, head, arc);
        let stack = drawing.padstack("VIA", 10, &[Some(ROUND), None, Some(ROUND)], None);
        drawing.via(net, [400, 200], stack);
        let board = board(&drawing);

        assert_eq!(board.tracks.len(), 3, "{release}");
        let line = &board.tracks[0];
        assert_eq!(
            (line.layer, line.width),
            (Layer::BOTTOM_COPPER, 8 * NM_PER_MIL)
        );
        assert_eq!(line.net, Some(0));
        let ends = board.tracks[2]
            .shape
            .start_mid_end()
            .map(|[a, _, b]| [a, b]);
        assert_eq!(ends, Some([mil(600, 500), mil(500, 600)]), "{release}");

        let via = &board.vias[0];
        assert_eq!((via.position, via.net), (mil(400, 200), Some(0)));
        assert_eq!(
            (via.diameter, via.drill),
            (50 * NM_PER_MIL, 10 * NM_PER_MIL)
        );
        assert_eq!(via.land_on(Layer::TOP_COPPER), Some(50 * NM_PER_MIL));
        assert_eq!(via.land_on(Layer::Copper(1)), None, "{release}");
        assert_eq!(board.nets[0].name, "SIGNAL");
    }
}

#[test]
fn a_pour_has_its_copper_and_the_holes_in_it() {
    // LG-ALLEGRO-4.3
    for release in RELEASES {
        let mut drawing = plain(release);
        let (key, net) = drawing.net("GROUND");
        let hole = ring([400, 400], [500, 500]);
        let fill = drawing.shape(INNER, net, true, &ring([110, 110], [890, 890]), &[&hole]);
        let edge = ring([100, 100], [900, 900]);
        let pour = drawing.shape((0x15, 1), 0, false, &edge, &[]);
        let table = drawing.table(0, "", &[key, fill]);
        let table_at = 12 + drawing.g();
        drawing.set(pour, table_at, table);
        // Copper that no pour made.
        drawing.shape(TOP, net, true, &ring([1000, 100], [1100, 200]), &[]);
        let board = board(&drawing);

        let [pour, plain] = &board.zones[..] else {
            panic!("{release}: {} zones", board.zones.len());
        };
        assert_eq!((pour.layer, pour.net), (Layer::Copper(1), Some(0)));
        assert_eq!(pour.outline.bbox().min, mil(100, 100));
        assert_eq!(pour.fill.len(), 1, "{release}");
        assert_eq!(pour.fill[0].outline.bbox().min, mil(110, 110));
        assert_eq!(pour.fill[0].holes[0].bbox().max, mil(500, 500));
        assert_eq!((plain.layer, plain.fill.len()), (Layer::TOP_COPPER, 1));
    }
}

#[test]
fn unused_lands_are_left_out_where_the_layer_says_so() {
    // LG-ALLEGRO-4.4
    for (flags, unused) in [(0, Some(50 * NM_PER_MIL)), (0x600, None)] {
        let mut drawing = Drawing::new(172, BOARD);
        drawing.copper(&[("TOP", 0), ("GND", flags), ("BOTTOM", 0)]);
        drawing.figure(OUTLINE, 0, &ring([0, 0], [2000, 1000]), 0);
        let (_, net) = drawing.net("SIGNAL");
        let (_, other) = drawing.net("GROUND");
        let stack = drawing.padstack("VIA", 10, &[Some(ROUND); 3], None);
        for x in [100, 200, 300, 400] {
            drawing.via(net, [x, 100], stack);
        }
        drawing.track(INNER, net, &[[110, 100], [110, 300]], 8);
        drawing.shape(INNER, net, true, &ring([170, 50], [230, 150]), &[]);
        // The copper of another net connects nothing, and neither does copper on another layer.
        drawing.shape(INNER, other, true, &ring([270, 50], [330, 150]), &[]);
        drawing.track(TOP, net, &[[400, 100], [400, 300]], 8);
        let board = board(&drawing);
        let lands = |layer| board.vias.iter().map(move |via| via.land_on(layer));
        let used = Some(50 * NM_PER_MIL);
        let inner: Vec<_> = lands(Layer::Copper(1)).collect();
        assert_eq!(inner, [used, used, unused, unused], "{flags:#x}");
        assert!(lands(Layer::TOP_COPPER).all(|land| land == used));
    }
}

#[test]
fn the_definition_of_a_footprint_is_not_on_the_board() {
    // LG-ALLEGRO-4.5
    let mut drawing = plain(166);
    let footprint = drawing.add(0x2B, [0; 3], 18, &[]);
    let stack = drawing.padstack("VIA", 10, &[Some(ROUND); 3], None);
    drawing.via(footprint, [0, 0], stack);
    drawing.track(TOP, footprint, &[[0, 0], [100, 0]], 8);
    drawing.shape(TOP, footprint, true, &ring([0, 0], [100, 100]), &[]);
    drawing.shape((0x15, 0), footprint, false, &ring([0, 0], [100, 100]), &[]);
    drawing.figure(PRINT, footprint, &[[0, 0], [100, 0]], 8);
    let board = board(&drawing);
    let copper = (board.vias.len(), board.tracks.len(), board.zones.len());
    assert_eq!(copper, (0, 0, 0));
    assert!(
        board
            .graphics
            .iter()
            .all(|g| !matches!(g.layer, Layer::Silkscreen(_)))
    );
}

#[test]
fn pairs_have_the_positive_net_first() {
    // LG-ALLEGRO-5.2
    for release in RELEASES {
        let mut drawing = plain(release);
        let (minus, _) = drawing.net("USB_DN");
        let (plus, _) = drawing.net("USB_DP");
        drawing.table(3, "USB", &[minus, plus]);
        let board = board(&drawing);
        let pair = &board.diff_pairs[0];
        assert_eq!(pair.name, "USB", "{release}");
        assert_eq!(board.nets[pair.positive].name, "USB_DP");
        assert_eq!(board.nets[pair.negative].name, "USB_DN");
    }
}

#[test]
fn a_net_of_a_pair_without_a_sign_is_the_other_one() {
    // LG-ALLEGRO-5.2
    for (first, second, positive) in [
        ("CLK_N", "CLK", "CLK"),
        ("CLK", "CLK_N", "CLK"),
        ("D-", "D", "D"),
        ("RX_N_R", "RX_R", "RX_R"),
        ("TX", "TX_P", "TX_P"),
        ("RX_N1", "RX_P1", "RX_P1"),
        ("A", "B", "A"),
    ] {
        let mut drawing = plain(174);
        let nets = [first, second].map(|name| drawing.net(name).0);
        drawing.table(3, "PAIR", &nets);
        let board = board(&drawing);
        let pair = &board.diff_pairs[0];
        assert_eq!(board.nets[pair.positive].name, positive, "{first} {second}");
    }
}

#[test]
fn copper_is_on_a_net_with_spaces_around_its_name() {
    // LG-ALLEGRO-5.1
    let mut drawing = plain(174);
    let (_, assignment) = drawing.net("RESET ");
    drawing.track(TOP, assignment, &[[0, 0], [100, 0]], 8);
    let board = board(&drawing);
    assert!(board.tracks[0].net.is_some());
    assert_eq!(board.tracks[0].net, net(&board, "RESET"));
}

#[test]
fn a_cutout_is_never_the_edge() {
    // LG-ALLEGRO-6.1
    for edge in [(1, 0xFD), (4, 0xFD)] {
        let mut drawing = Drawing::new(174, BOARD);
        drawing.copper(&[("TOP", 0), ("BOTTOM", 0)]);
        drawing.figure(CUTOUT, 0, &ring([500, 500], [600, 600]), 0);
        assert_eq!(codes(&open(&drawing)), ["allegro.pcb.no-outline"]);
        drawing.figure(edge, 0, &ring([0, 0], [2000, 1000]), 0);
        let found = board(&drawing);
        assert_eq!(found.outlines[0].bbox().max, mil(2000, 1000), "{edge:?}");
        assert_eq!(found.cutouts[0].bbox().min, mil(500, 500), "{edge:?}");
    }
}

#[test]
fn the_board_has_its_edge_and_its_cutouts() {
    // LG-ALLEGRO-6.1
    let mut drawing = plain(174);
    drawing.shape(CUTOUT, 0, false, &ring([500, 500], [600, 600]), &[]);
    let found = board(&drawing);
    assert_eq!(found.outlines[0].bbox().max, mil(2000, 1000));
    assert_eq!(found.cutouts[0].bbox().min, mil(500, 500));

    let mut drawing = Drawing::new(174, BOARD);
    drawing.copper(&[("TOP", 0), ("BOTTOM", 0)]);
    drawing.figure(OUTLINE, 0, &[[0, 0], [2000, 0]], 0);
    assert_eq!(codes(&open(&drawing)), ["allegro.pcb.no-outline"]);

    // A gap of 0.05 mm.
    let rest = [[2002, 0], [2000, 1000], [0, 1000], [0, 0]];
    drawing.figure(OUTLINE, 0, &rest, 0);
    let found = board(&drawing);
    assert_eq!(found.outlines[0].bbox().max.y, mil(0, 1000).y);
}

#[test]
fn texts_have_their_place_and_size() {
    // LG-ALLEGRO-6.2
    for release in RELEASES {
        let mut drawing = plain(release);
        let placed = place(&mut drawing, &[part("R1", [500, 500], [0, 0])]);
        drawing.text_sizes(&[[30, 20, 5]]);
        drawing.text(DESIGNATOR, placed[0], [450, 600], 3, "R1");
        let board = board(&drawing);
        let text = &board.texts[0];
        assert_eq!(text.text.text, "R1", "{release}");
        assert_eq!(
            (text.layer, text.component),
            (Layer::Silkscreen(Side::Top), Some(0))
        );
        assert_eq!(
            (text.text.position, text.text.rotation),
            (mil(450, 600), 90.0)
        );
        let style = &text.text.style;
        assert_eq!(
            (style.height, style.width),
            (30 * NM_PER_MIL, 20 * NM_PER_MIL)
        );
        assert_eq!(style.thickness, 5 * NM_PER_MIL, "{release}");
        assert_eq!(style.h_align, HAlign::Center);
    }
}

#[test]
fn keepouts_say_what_they_keep_out() {
    // LG-ALLEGRO-6.3
    let mut drawing = plain(166);
    let area = ring([100, 100], [200, 200]);
    drawing.shape((0x0F, 0xFC), 0, true, &area, &[]);
    drawing.shape((0x13, 0xFD), 0, true, &area, &[]);
    drawing.shape((0x0B, 0xFB), 0, true, &area, &[]);
    let board = board(&drawing);
    let layers: Vec<_> = board.zones.iter().map(|zone| zone.layer).collect();
    assert_eq!(
        layers,
        [Layer::TOP_COPPER, Layer::KeepOut, Layer::BOTTOM_COPPER]
    );
    let restricts: Vec<_> = board.zones.iter().filter_map(|zone| zone.keepout).collect();
    assert!(restricts[0].tracks && restricts[0].vias && !restricts[0].footprints);
    assert!(restricts[1].vias && !restricts[1].tracks);
    assert!(restricts[2].footprints && !restricts[2].tracks);
}

#[test]
fn the_films_say_what_is_on_the_silkscreen() {
    // LG-ALLEGRO-2.2 LG-ALLEGRO-2.3
    let assembly = (9, 0xFD);
    let extra = (9, 0);
    for (films, expected) in [
        (vec![], [PRINT, DESIGNATOR]),
        (vec![vec![PRINT, extra]], [PRINT, extra]),
        // The assembly drawing shows the print too, but has more layers.
        (
            vec![vec![PRINT, extra, assembly], vec![PRINT, DESIGNATOR]],
            [PRINT, DESIGNATOR],
        ),
    ] {
        let mut drawing = plain(166);
        for film in &films {
            drawing.film(film);
        }
        let all = [PRINT, extra, DESIGNATOR, assembly];
        for (y, code) in (1..).zip(all) {
            drawing.figure(code, 0, &[[0, y], [100, y]], 8);
        }
        let board = board(&drawing);
        let printed = board.graphics.iter();
        let printed: Vec<_> = printed
            .filter(|g| g.layer == Layer::Silkscreen(Side::Top))
            .filter_map(|g| Some(g.shape.start_mid_end()?[0].y / NM_PER_MIL))
            .collect();
        let line = |code| (1..).zip(all).find(|(_, c)| *c == code).map(|(y, _)| y);
        assert_eq!(
            printed,
            expected.map(|code| line(code).unwrap()),
            "{films:?}"
        );
    }
}

#[test]
fn one_film_can_print_both_sides() {
    // LG-ALLEGRO-2.2
    let bottom = (9, 0xF6);
    let shared = (7, 0xFD);
    for films in [
        vec![vec![PRINT, bottom, DESIGNATOR, shared]],
        // The film of one side alone is the better one.
        vec![vec![PRINT, bottom], vec![PRINT, DESIGNATOR, shared]],
    ] {
        let mut drawing = plain(166);
        for film in &films {
            drawing.film(film);
        }
        for (y, code) in (1..).zip([PRINT, DESIGNATOR, shared, bottom]) {
            drawing.figure(code, 0, &[[0, y], [100, y]], 8);
        }
        let board = board(&drawing);
        let mut printed = Vec::new();
        for graphic in &board.graphics {
            if let Layer::Silkscreen(side) = graphic.layer {
                printed.push(side);
            }
        }
        let expected = [Side::Top, Side::Top, Side::Top, Side::Bottom];
        assert_eq!(printed, expected, "{films:?}");
    }
}

#[test]
fn other_layers_keep_their_names() {
    // LG-ALLEGRO-2.4
    let mut drawing = plain(181);
    drawing.figure((7, 0xFD), 0, &[[0, 0], [100, 0]], 8);
    let board = board(&drawing);
    let layer = board.graphics.last().expect("the line").layer;
    assert!(matches!(layer, Layer::Mechanical(_)));
    assert_eq!(board.layer_name(layer), "MANUFACTURING/PHOTOPLOT_OUTLINE");
}

#[test]
fn a_text_layer_record_can_use_the_windows_micro_sign() {
    // LG-ALLEGRO-2.5
    let mut drawing = plain(166);
    let words = [
        (1, 35 * 4),
        (2, 0x3456),
        (10, i32::from_le_bytes(*b"35\xB5m")),
        (30, i32::from_le_bytes(*b"PLAN")),
        (31, i32::from(b'E')),
    ];
    drawing.add(0x21, [0, 0x18, 0x05], 35, &words);
    assert_eq!(board(&drawing).thickness, 35_000);
}

#[test]
fn the_cross_section_has_thicknesses() {
    // LG-ALLEGRO-2.5
    for release in [172, 174, 181, 190] {
        let mut drawing = plain(release);
        let (g, h) = (drawing.g(), drawing.h());
        let more = drawing.since(180);
        let each = 27 + more;
        let substances = ["COPPER", "FR-4", "COPPER"].map(|name| drawing.string(name));
        let mut words = vec![(3 + g, 3)];
        for (i, (kind, copper, metres)) in [(1, 0, 35e-6), (2, 0, 1.5e-3), (1, 2, 35e-6)]
            .into_iter()
            .enumerate()
        {
            let at = 7 + g + h + i * each;
            let place = i32::try_from(i).unwrap() + 1;
            words.push((at + 1, copper | kind << 8 | place << 16));
            words.push((at + 10, substances[i]));
            words.extend(drawing::float(at + 15 + more, metres));
            words.extend(drawing::float(at + 21 + more, 4.5));
        }
        drawing.add(0x36, [0, 0x10, 0], 7 + g + h + 3 * each, &words);
        let board = board(&drawing);
        let rows: Vec<_> = board
            .stackup
            .iter()
            .map(|r| (r.name.as_str(), r.thickness))
            .collect();
        let expected = [
            ("TOP", 35_000),
            ("Dielectric 1", 1_500_000),
            ("BOTTOM", 35_000),
        ];
        assert_eq!(rows, expected, "{release}");
        assert_eq!(board.stackup[1].dielectric_constant, Some(4.5));
        assert_eq!(board.thickness, 1_570_000);
    }
}

/// A package symbol with one pin, its number and a designator.
fn symbol(release: u16) -> Drawing {
    let mut drawing = Drawing::new(release, SYMBOL);
    drawing.copper(&[("TOP", 0), ("BOTTOM", 0)]);
    let stack = drawing.padstack("SQUARE", 0, &[Some(SQUARE)], None);
    let words = [(6, 100), (7, -20), (8, stack), (13, 90_000)];
    let pin = drawing.add(0x29, [0; 3], 14, &words);
    let number = drawing.text((9, 0xF9), pin, [100, 0], 1, "A1");
    drawing.set(pin, 10, number);
    drawing.text(DESIGNATOR, 0, [0, 50], 1, "REF");
    drawing.figure(PRINT, 0, &[[0, 0], [100, 0]], 8);
    // The sheet around the drawing.
    drawing.figure((4, 0xFD), 0, &ring([-9000, -9000], [9000, 9000]), 0);
    drawing
}

#[test]
fn a_package_symbol_is_a_footprint() {
    // LG-ALLEGRO-7.1
    for release in RELEASES {
        let design = read_any("lib/sot23.dra", &symbol(release).bytes()).expect("it opens");
        assert!(design.diagnostics.is_empty(), "{:?}", design.diagnostics);
        assert!(design.board.is_none());
        let footprint = &design.footprints[0];
        assert_eq!(footprint.components[0].footprint, "sot23");
        let pad = &footprint.pads[0];
        assert_eq!(
            (pad.number.as_str(), pad.component),
            ("A1", Some(0)),
            "{release}"
        );
        assert_eq!((pad.position, pad.rotation), (mil(100, -20), 90.0));
        let texts: Vec<_> = footprint
            .texts
            .iter()
            .map(|t| t.text.text.as_str())
            .collect();
        assert_eq!(texts, ["REF"], "{release}");
        assert_eq!(footprint.graphics.len(), 1);
        assert_eq!(footprint.graphics[0].component, Some(0));
    }
}

#[test]
fn drawings_from_before_16_are_refused() {
    // LG-ALLEGRO-1.2
    let mut bytes = plain(166).bytes();
    bytes[..4].copy_from_slice(&0x0012_0500_u32.to_le_bytes());
    let error = read_any("old.brd", &bytes).expect_err("it is too old");
    assert!(matches!(&error, Error::UnsupportedVersion(text) if text.contains("before 16.0")));
}

#[test]
fn an_unknown_end_is_reported() {
    // LG-ALLEGRO-1.3
    let mut drawing = plain(172);
    drawing.tail = vec![0xEE; 12];
    let design = open(&drawing);
    assert_eq!(codes(&design), ["allegro.pcb.unread-end"]);
    assert_eq!(design.board.expect("a board").outlines.len(), 1);
}

/// Everything that the reader looks at.
fn full(release: u16) -> Vec<u8> {
    let mut drawing = Drawing::new(release, BOARD);
    drawing.copper(&[("TOP", 0), ("GND", 0x600), ("BOTTOM", 0)]);
    drawing.figure(OUTLINE, 0, &ring([0, 0], [2000, 1000]), 0);
    let (key, net) = drawing.net("USB_DP");
    let (other, _) = drawing.net("USB_DN");
    drawing.table(3, "USB", &[key, other]);
    let placed = place(&mut drawing, &[part("R1", [500, 500], [net, net])]);
    drawing.text_sizes(&[[30, 20, 5]]);
    drawing.text(DESIGNATOR, placed[0], [450, 600], 3, "R1");
    let hole = ring([400, 400], [500, 500]);
    let fill = drawing.shape(INNER, net, true, &ring([110, 110], [890, 890]), &[&hole]);
    let pour = drawing.shape((0x15, 1), 0, false, &ring([100, 100], [900, 900]), &[]);
    let table = drawing.table(0, "", &[key, fill]);
    let table_at = 12 + drawing.g();
    drawing.set(pour, table_at, table);
    drawing.track(BOTTOM, net, &[[100, 100], [300, 100]], 8);
    let stack = drawing.padstack("VIA", 10, &[Some(ROUND); 3], None);
    drawing.via(net, [300, 100], stack);
    drawing.shape((0x0F, 0xFC), 0, true, &hole, &[]);
    drawing.film(&[PRINT, DESIGNATOR]);
    drawing.bytes()
}

#[test]
fn damaged_drawings_do_not_panic() {
    // LG-ALLEGRO-1.4
    let mut opened = 0;
    for bytes in [full(166), full(181), symbol(174).bytes()] {
        for len in (0..bytes.len()).step_by(61) {
            opened += usize::from(read_any("cut.brd", &bytes[..len]).is_ok());
        }
        // The header is mostly empty, so the bytes there come first and the ones of the blocks all.
        let header = (0..0x400).step_by(3);
        for at in header.chain(0x1200..bytes.len()) {
            let mut damaged = bytes.clone();
            damaged[at] ^= [0x01, 0x80, 0xFF][at % 3];
            opened += usize::from(read_any("flip.brd", &damaged).is_ok());
        }
    }
    assert!(opened > 1000, "only {opened} opened");
}

#[test]
fn items_that_go_round_in_circles_end() {
    // LG-ALLEGRO-1.5
    let mut drawing = plain(166);
    let (_, net) = drawing.net("A");
    // Every track starts in the same endless chain.
    let track = drawing.track(TOP, net, &[[0, 0], [10, 0], [20, 0]], 8);
    drawing.set(track + 0x20, 2, track + 0x10);
    for _ in 0..200 {
        let next = drawing.track(TOP, net, &[], 8);
        drawing.set(next, 12, track + 0x10);
    }
    assert_eq!(
        codes(&open(&drawing)),
        ["allegro.pcb.circular-items", "allegro.pcb.no-outline"]
    );
}
