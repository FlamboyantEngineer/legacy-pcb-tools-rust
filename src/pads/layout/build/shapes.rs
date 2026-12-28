//! Paths as shapes of the model, and copper with its cut-outs.

use ecad_model::geometry::{Contour, PathSegment, Polygon, Shape};
use ecad_model::outline::{DEFAULT_TOLERANCE, point_in_polygon};
use ecad_model::{Coord, Point};

use crate::pads::layout::model::{Path, Piece, PieceKind};

/// How far a flattened arc may be from the true one.
pub(super) const TOLERANCE: f64 = DEFAULT_TOLERANCE as f64 / 4.0;

/// The outline with its last side, which a file may leave out.
pub(super) fn closed(contour: &Contour) -> Contour {
    let mut contour = contour.clone();
    if contour
        .segments
        .last()
        .is_some_and(|s| s.end() != contour.start)
    {
        contour
            .segments
            .push(PathSegment::Line { to: contour.start });
    }
    contour
}

/// The centre and radius of a contour that is one circle: an arc all the way around, or two halves that go on around
/// the same centre. Two halves can also be an S.
fn circle(contour: &Contour) -> Option<(Point, Coord)> {
    // A file may repeat the first corner.
    let line = |s: &&PathSegment| !matches!(s, PathSegment::Line { to } if *to == contour.start);
    let segments: Vec<&PathSegment> = match contour.segments.as_slice() {
        [first, rest @ ..] if rest.len() < 3 => std::iter::once(first)
            .chain(rest.iter().filter(line))
            .collect(),
        _ => return None,
    };
    let half = |sweep: f64| (sweep.abs() - 180.0).abs() < 0.01;
    let center = match segments.as_slice() {
        [PathSegment::Arc { center, sweep, .. }] if is_full(*sweep) => *center,
        [
            PathSegment::Arc { center, sweep, .. },
            PathSegment::Arc {
                center: other,
                sweep: rest,
                ..
            },
        ] if half(*sweep)
            && half(*rest)
            && (*sweep > 0.0) == (*rest > 0.0)
            && center.distance(*other) <= DEFAULT_TOLERANCE as f64 =>
        {
            *center
        }
        _ => return None,
    };
    let radius = center.distance(contour.start).round() as Coord;
    Some((center, radius))
}

/// Whether an arc goes all the way around.
fn is_full(sweep: f64) -> bool {
    sweep.abs() > 359.99
}

/// Whether the shape has an area or a length.
pub(super) fn is_drawn(contour: &Contour) -> bool {
    contour.segments.iter().any(|segment| {
        let full = matches!(segment, PathSegment::Arc { center, sweep, .. }
            if is_full(*sweep) && *center != contour.start);
        full || segment.end() != contour.start
    })
}

/// The strokes of a path: one shape for a circle, a closed outline or a run of lines, and one for each arc between.
pub(super) fn strokes(path: &Path) -> Vec<Shape> {
    if !is_drawn(&path.contour) {
        return Vec::new();
    }
    if let Some((center, radius)) = circle(&path.contour) {
        return vec![Shape::Circle { center, radius }];
    }
    if path.closed {
        return vec![Shape::Polygon(Polygon::simple(closed(&path.contour)))];
    }
    let mut shapes = Vec::new();
    let mut run = vec![path.contour.start];
    let mut start = path.contour.start;
    for segment in &path.contour.segments {
        match *segment {
            PathSegment::Line { to } => run.push(to),
            PathSegment::Arc { center, to, sweep } => {
                flush(&mut run, &mut shapes);
                run = vec![to];
                shapes.push(Shape::arc_from_points(center, start, to, sweep > 0.0));
            }
        }
        start = segment.end();
    }
    flush(&mut run, &mut shapes);
    shapes
}

fn flush(run: &mut Vec<Point>, shapes: &mut Vec<Shape>) {
    let points = std::mem::take(run);
    match points.as_slice() {
        [] | [_] => {}
        [start, end] => shapes.push(Shape::Line {
            start: *start,
            end: *end,
        }),
        _ => shapes.push(Shape::Polyline { points }),
    }
}

/// Every side of a path as a line or arc of its own, for the edge of the board.
pub(super) fn sides(path: &Path) -> Vec<Shape> {
    let contour = if path.closed {
        closed(&path.contour)
    } else {
        path.contour.clone()
    };
    let mut start = contour.start;
    let mut shapes = Vec::with_capacity(contour.segments.len());
    for segment in &contour.segments {
        let end = segment.end();
        shapes.push(match *segment {
            PathSegment::Arc { center, sweep, .. } => {
                Shape::arc_from_points(center, start, end, sweep > 0.0)
            }
            PathSegment::Line { .. } => Shape::Line { start, end },
        });
        start = end;
    }
    shapes
}

/// The area that a pen leaves when it goes along an outline: `by` is how much it grows, or below zero shrinks.
pub(super) fn grown(contour: &Contour, by: Coord) -> Option<Contour> {
    if let Some((center, radius)) = circle(contour) {
        let radius = radius + by;
        return (radius > 0).then(|| Contour::circle(center, radius));
    }
    let contour = closed(contour);
    if by == 0 {
        return Some(contour);
    }
    contour.inset(-by, TOLERANCE)
}

/// An area of copper with the cut-outs that belong to it.
pub(super) struct Area<'a> {
    pub piece: &'a Piece,
    pub holes: Vec<Contour>,
}

/// Finds the cut-outs that lie in the copper drawn before them. Returns the copper and the cut-outs that lie in none.
pub(super) fn areas(pieces: &[Piece]) -> (Vec<Area<'_>>, Vec<&Piece>) {
    let mut areas: Vec<(Area<'_>, Vec<Point>)> = Vec::new();
    let mut free = Vec::new();
    for piece in pieces {
        match piece.kind {
            PieceKind::Copper if is_drawn(&piece.path.contour) => {
                let points = closed(&piece.path.contour).flatten(TOLERANCE);
                let holes = Vec::new();
                areas.push((Area { piece, holes }, points));
            }
            PieceKind::CopperCut if is_drawn(&piece.path.contour) => {
                let start = piece.path.contour.start;
                let around = areas.iter_mut().rev().find(|(area, points)| {
                    area.piece.level == piece.level && point_in_polygon(start, points)
                });
                match around {
                    Some((area, _)) => area.holes.push(closed(&piece.path.contour)),
                    None => free.push(piece),
                }
            }
            PieceKind::Line
            | PieceKind::BoardCut
            | PieceKind::Copper
            | PieceKind::CopperLine
            | PieceKind::CopperCut
            | PieceKind::Keepout
            | PieceKind::GroupStart
            | PieceKind::GroupEnd => {}
        }
    }
    let areas = areas.into_iter().map(|(area, _)| area).collect();
    (areas, free)
}
