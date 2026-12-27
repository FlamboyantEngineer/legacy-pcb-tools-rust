//! Paths as shapes of the model, and copper with its cut-outs.

use ecad_model::geometry::{Contour, PathSegment, Polygon, Shape};
use ecad_model::outline::{DEFAULT_TOLERANCE, point_in_polygon};
use ecad_model::{Coord, Point};

use crate::pads::layout::model::{Path, Piece, PieceKind};

/// How far a flattened arc may be from the true one.
const TOLERANCE: f64 = DEFAULT_TOLERANCE as f64 / 4.0;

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

/// The centre and radius of a contour that is one circle.
fn circle(contour: &Contour) -> Option<(Point, Coord)> {
    let [
        PathSegment::Arc {
            center, to, sweep, ..
        },
        PathSegment::Arc { sweep: rest, .. },
    ] = contour.segments.as_slice()
    else {
        return None;
    };
    let whole = (sweep.abs() - 180.0).abs() < 0.01 && (rest.abs() - 180.0).abs() < 0.01;
    let radius = center.distance(*to).round() as Coord;
    whole.then_some((*center, radius))
}

/// Whether the shape has an area or a length.
pub(super) fn is_drawn(contour: &Contour) -> bool {
    contour.segments.iter().any(|s| s.end() != contour.start)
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
    for segment in &path.contour.segments {
        match *segment {
            PathSegment::Line { to } => run.push(to),
            PathSegment::Arc { to, .. } => {
                flush(&mut run, &mut shapes);
                run = vec![to];
            }
        }
        shapes.extend(arc_shape(&path.contour, segment));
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

/// The arc of a segment, which starts where the segment before it ends.
fn arc_shape(contour: &Contour, segment: &PathSegment) -> Option<Shape> {
    let PathSegment::Arc { center, to, sweep } = *segment else {
        return None;
    };
    let at = contour
        .segments
        .iter()
        .position(|s| std::ptr::eq(s, segment))?;
    let before = at.checked_sub(1).and_then(|i| contour.segments.get(i));
    let start = before.map_or(contour.start, PathSegment::end);
    Some(Shape::arc_from_points(center, start, to, sweep > 0.0))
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
