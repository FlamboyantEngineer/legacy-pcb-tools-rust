//! Lines and arcs, and the outlines that they form.

use ecad_model::geometry::{Contour, PathSegment, Polygon, Shape, Stroke};
use ecad_model::{Coord, Point};

use super::blocks::{Block, Database, kind};

/// A line or an arc.
#[derive(Debug, Clone, Copy)]
pub(super) struct Segment {
    pub start: Point,
    pub end: Point,
    pub width: Coord,
    pub arc: Option<Arc>,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Arc {
    pub center: Point,
    pub radius: Coord,
    /// The direction of the start point from the centre, in degrees.
    pub start: f64,
    /// Degrees, positive counter-clockwise.
    pub sweep: f64,
}

impl Segment {
    pub fn shape(&self) -> Shape {
        match self.arc {
            Some(arc) if self.start == self.end => Shape::Circle {
                center: arc.center,
                radius: arc.radius,
            },
            Some(arc) => Shape::Arc {
                center: arc.center,
                radius: arc.radius,
                start_angle: arc.start,
                sweep: arc.sweep,
            },
            None => Shape::Line {
                start: self.start,
                end: self.end,
            },
        }
    }

    /// The segment as the shapes that a track can have. It cannot be a circle, so that becomes two arcs.
    pub fn halves(&self) -> impl Iterator<Item = Shape> {
        let circle = self.arc.filter(|_| self.start == self.end);
        let half = |arc: Arc, start_angle: f64| Shape::Arc {
            center: arc.center,
            radius: arc.radius,
            start_angle,
            sweep: 180.0,
        };
        let first = circle.map_or_else(|| self.shape(), |arc| half(arc, arc.start));
        let second = circle.map(|arc| half(arc, arc.start + 180.0));
        std::iter::once(first).chain(second)
    }

    fn piece(&self) -> PathSegment {
        match self.arc {
            Some(arc) => PathSegment::Arc {
                center: arc.center,
                to: self.end,
                sweep: arc.sweep,
            },
            None => PathSegment::Line { to: self.end },
        }
    }
}

/// The segments as shapes with the width of their stroke. Lines of one width that go on where the last one ended become
/// one polyline.
pub(super) fn shapes(segments: impl Iterator<Item = Segment>) -> Vec<(Shape, Stroke)> {
    let mut found: Vec<(Shape, Stroke)> = Vec::new();
    for segment in segments {
        if segment.arc.is_none()
            && let Some((last, stroke)) = found.last_mut()
            && stroke.width == segment.width
            && extend(last, &segment)
        {
            continue;
        }
        found.push((segment.shape(), stroke(segment.width)));
    }
    found
}

fn extend(last: &mut Shape, line: &Segment) -> bool {
    match last {
        Shape::Line { start, end } if *end == line.start => {
            *last = Shape::Polyline {
                points: vec![*start, *end, line.end],
            };
            true
        }
        Shape::Polyline { points } if points.last() == Some(&line.start) => {
            points.push(line.end);
            true
        }
        _ => false,
    }
}

pub(super) fn stroke(width: Coord) -> Stroke {
    Stroke {
        width: width.max(0),
        ..Stroke::default()
    }
}

/// The four corners of a rectangle, turned about its first one.
pub(super) fn turned_rect(corners: [Point; 2], degrees: f64) -> Contour {
    let [a, b] = corners;
    let ring = [a, Point::new(b.x, a.y), b, Point::new(a.x, b.y)];
    Contour::from_points(&ring.map(|p| p.rotated(a, degrees)))
}

impl Database<'_> {
    /// The lines and arcs of a chain that belongs to `owner`.
    pub fn segments(&self, head: u32, owner: u32) -> impl Iterator<Item = Segment> {
        self.chain(head, owner).map_while(|b| self.segment(&b))
    }

    fn segment(&self, block: &Block<'_>) -> Option<Segment> {
        let g = self.wide();
        let arc = match block.kind {
            kind::LINE | kind::LINE_DIAGONAL | kind::LINE_VERTICAL => None,
            kind::ARC => self.arc(block),
            _ => return None,
        };
        Some(Segment {
            start: self.point(block, 6 + g),
            end: self.point(block, 8 + g),
            width: self.length(block.int(5 + g)),
            arc,
        })
    }

    /// The arc of the block, or `None` when it has no radius to draw it with.
    fn arc(&self, block: &Block<'_>) -> Option<Arc> {
        let g = self.wide();
        let [x, y] = [block.float(10 + g), block.float(12 + g)];
        // A centre far outside of the range of the coordinates is that of a straight line.
        let sound = |v: f64| v.abs() <= 1e12;
        if !sound(x) || !sound(y) {
            return None;
        }
        let from = |n: usize| {
            let [dx, dy] = [f64::from(block.int(n)) - x, f64::from(block.int(n + 1)) - y];
            (dy.atan2(dx).to_degrees(), dx.hypot(dy))
        };
        let (start, radius) = from(6 + g);
        let (end, _) = from(8 + g);
        let radius = (radius * self.scale).round() as Coord;
        let clockwise = block.byte(3) & 0x40 != 0;
        let turn = (end - start).rem_euclid(360.0);
        let closed =
            block.word(6 + g) == block.word(8 + g) && block.word(7 + g) == block.word(9 + g);
        let sweep = match (closed, clockwise) {
            (true, true) => -360.0,
            (true, false) => 360.0,
            (false, true) => turn - 360.0,
            (false, false) => turn,
        };
        let center = Point::from_f64(x * self.scale, y * self.scale);
        (radius > 0).then_some(Arc {
            center,
            radius,
            start,
            sweep,
        })
    }

    /// The closed outline that a chain of segments forms.
    pub fn contour(&self, head: u32, owner: u32) -> Option<Contour> {
        let mut segments = self.segments(head, owner);
        let first = segments.next()?;
        let mut contour = Contour {
            start: first.start,
            segments: vec![first.piece()],
        };
        let mut at = first.end;
        for segment in segments {
            if segment.start != at {
                contour
                    .segments
                    .push(PathSegment::Line { to: segment.start });
            }
            contour.segments.push(segment.piece());
            at = segment.end;
        }
        if at != contour.start {
            let to = contour.start;
            contour.segments.push(PathSegment::Line { to });
        }
        Some(contour)
    }

    /// The outline of a shape with its voids.
    pub fn polygon(&self, shape: &Block<'_>) -> Option<Polygon> {
        let g = self.wide();
        let voids = self.chain(shape.word(7 + 2 * g), shape.key());
        let voids = voids.filter(|b| b.kind == kind::VOID);
        Some(Polygon {
            outline: self.contour(shape.word(8 + 2 * g), shape.key())?,
            holes: voids
                .filter_map(|b| self.contour(b.word(5 + g), b.key()))
                .collect(),
        })
    }

    /// Two corners and the angle of a rectangle block of either kind.
    pub fn rectangle(&self, block: &Block<'_>) -> ([Point; 2], f64) {
        let g = self.wide();
        let (corners, angle) = if block.kind == kind::RECT {
            (7 + 2 * g, 14 + 2 * g)
        } else {
            (5 + g, 12 + g)
        };
        let [a, b] = [self.point(block, corners), self.point(block, corners + 2)];
        ([a, b], super::degrees(block.int(angle)))
    }
}
