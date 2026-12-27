//! Drawings: lines, the board, copper, keep-outs, and the pieces that decals are drawn with.

use ecad_model::geometry::{Contour, Dash, PathSegment};
use ecad_model::{Diagnostic, Point};

use super::sections::{Row, Sections};
use super::{table, texts};
use crate::notes::Notes;
use crate::pads::layout::ascii::length;
use crate::pads::layout::model::{
    Drawing, DrawingKind, Layout, Path, Piece, PieceKind, Restrictions,
};

/// The kind of a drawing that is the picture of a decal.
const OF_DECAL: u16 = 2;
/// The kind of a drawing that is around a group of parts while they are placed. It is not on the board.
const OF_CLUSTER: u16 = 11;

/// Reads the drawings of the board.
pub(super) fn drawings(file: &Sections<'_>, layout: &mut Layout) {
    for row in file.rows(table::DRAWINGS) {
        let name = row.text(0, 40);
        let kind = match row.half(96) {
            0 => DrawingKind::Lines,
            1 => DrawingKind::Board,
            OF_DECAL | OF_CLUSTER => continue,
            3 => DrawingKind::Copper,
            8 => DrawingKind::PourCut,
            10 => DrawingKind::Keepout,
            _ => {
                layout.notes.add(
                    Diagnostic::warning(
                        "pads.pcb.unknown-drawing",
                        "A drawing of an unknown kind was left out.",
                    ),
                    name,
                );
                continue;
            }
        };
        if kind == DrawingKind::Copper {
            layout.notes.add(
                Diagnostic::info(
                    "pads.pcb.copper-net",
                    "The net of drawn copper is not read from a binary file.",
                ),
                name.clone(),
            );
        }
        let origin = file.place(row, 44);
        layout
            .texts
            .extend(texts::owned(file, row.index(72), origin));
        layout.drawings.push(Drawing {
            pieces: pieces(file, row, origin, &mut layout.notes),
            name,
            kind,
            net: None,
        });
    }
}

/// The picture of a decal, which has the name of the decal.
pub(super) fn of_decal<'a>(
    file: &Sections<'a>,
    index: Option<usize>,
    name: &str,
) -> Option<Row<'a>> {
    let row = file.row(table::DRAWINGS, index?);
    (row.half(96) == OF_DECAL && row.text(0, 40) == name).then_some(row)
}

/// The pieces of a drawing. Their corners follow each other in one table, and so do their arcs.
pub(super) fn pieces(
    file: &Sections<'_>,
    drawing: Row<'_>,
    origin: Point,
    notes: &mut Notes,
) -> Vec<Piece> {
    let mut corner = drawing.index(80).unwrap_or(0);
    let arcs = drawing.index(84).unwrap_or(0);
    let mut pieces = Vec::new();
    for index in file.run(table::PIECES, drawing.index(76), drawing.index(92)) {
        let row = file.row(table::PIECES, index);
        let corners = file.run(table::CORNERS, Some(corner), row.index(4));
        corner = corners.end.max(corner);
        let on_board = drawing.half(96) == 1;
        let Some((kind, closed, circle)) = shape(row.byte(8), row.byte(9), on_board) else {
            if row.byte(8) != BASE_POINT {
                notes.add(
                    Diagnostic::warning(
                        "pads.pcb.unknown-piece",
                        "A piece of an unknown kind was left out.",
                    ),
                    drawing.text(0, 40),
                );
            }
            continue;
        };
        let mut contour = contour(file, corners, arcs, circle);
        contour.translate(origin);
        pieces.push(Piece {
            kind,
            path: Path { contour, closed },
            width: row.length(0).max(0),
            level: level(row.byte(9)),
            dash: Dash::Solid,
            restrictions: restrictions(row.word(12)),
            terminal: row.index(12),
        });
    }
    pieces
}

/// The point that a dimension measures from. It is not drawn.
const BASE_POINT: u8 = 18;

/// The kind of a piece, whether it is closed, and whether it is a circle. The numbers are in the order in which the
/// text form lists its words. Those of open copper, of cuts with circles and of the cuts of the board follow from that
/// order alone.
fn shape(code: u8, level: u8, on_board: bool) -> Option<(PieceKind, bool, bool)> {
    Some(match code {
        0 | 12 | 13 | 16 | 17 => (PieceKind::Line, false, false),
        1 | 14 | 15 => (PieceKind::Line, true, false),
        2 => (PieceKind::Line, true, true),
        3 => (PieceKind::CopperLine, false, false),
        4 => (PieceKind::Copper, true, false),
        5 => (PieceKind::CopperCut, true, false),
        6 => (PieceKind::CopperCut, true, true),
        7 => (PieceKind::Copper, true, true),
        8 if on_board => (PieceKind::BoardCut, true, false),
        9 if on_board => (PieceKind::BoardCut, true, true),
        10 => (PieceKind::Keepout, true, false),
        11 => (PieceKind::Keepout, true, true),
        19 if level == 1 => (PieceKind::GroupStart, false, false),
        19 => (PieceKind::GroupEnd, false, false),
        _ => return None,
    })
}

/// The levels of a decal that are no layers have the numbers -1 and -2.
fn level(byte: u8) -> i32 {
    match byte {
        0xFE | 0xFF => i32::from(byte) - 0x100,
        _ => i32::from(byte),
    }
}

fn restrictions(bits: u32) -> Restrictions {
    Restrictions {
        parts: bits & 1 != 0,
        height: false,
        tracks: bits & 2 != 0,
        pours: bits & 4 != 0,
        vias: bits & 8 != 0,
        other: bits & 0x30 != 0,
    }
}

/// The outline through the corners.
fn contour(
    file: &Sections<'_>,
    corners: std::ops::Range<usize>,
    arcs: usize,
    circle: bool,
) -> Contour {
    let mut rows = corners.map(|i| file.row(table::CORNERS, i));
    let Some(first) = rows.next() else {
        return Contour::default();
    };
    let start = first.point(0);
    if circle {
        let end = rows.next().map_or(start, |r| r.point(0));
        let radius = length(start.distance(end) / 2.0);
        return Contour::circle(start.lerp(end, 0.5), radius);
    }
    let mut segments = Vec::new();
    let mut from = first;
    for row in rows {
        let to = row.point(0);
        let arc = from.index(8).and_then(|a| a.checked_add(arcs));
        let arc = arc.and_then(|a| turn(file.row(table::ARCS, a)));
        segments.push(match arc {
            Some((center, sweep)) => PathSegment::Arc { center, to, sweep },
            None => PathSegment::Line { to },
        });
        from = row;
    }
    Contour { start, segments }
}

/// The centre and the sweep of an arc: the box around its circle, then two angles in tenths of a degree.
fn turn(row: Row<'_>) -> Option<(Point, f64)> {
    let sweep = f64::from(row.half(18).cast_signed()) / 10.0;
    let center = row.point(0).lerp(row.point(8), 0.5);
    (sweep != 0.0).then(|| (center, sweep.clamp(-360.0, 360.0)))
}
