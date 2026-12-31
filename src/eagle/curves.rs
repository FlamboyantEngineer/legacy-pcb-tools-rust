//! The wires and polygon edges of EAGLE boards, sheets and libraries.

use ecad_model::geometry::{Contour, Coord, PathSegment, Point, Shape};

/// The angle is positive for a counter-clockwise arc. A shallow arc can have its
/// centre well outside the drawing, so the coordinate limit applies only to its ends.
fn centre(start: Point, end: Point, sweep: f64) -> Option<Point> {
    if start == end || sweep.abs() < 0.01 {
        return None;
    }
    // Distance to the left of the chord midpoint, in units of the chord length.
    let left = 0.5 / (sweep.to_radians() / 2.0).tan();
    let (dx, dy) = ((end.x - start.x) as f64, (end.y - start.y) as f64);
    let center = Point::from_f64(
        f64::midpoint(start.x as f64, end.x as f64) - dy * left,
        f64::midpoint(start.y as f64, end.y as f64) + dx * left,
    );
    // A sweep arbitrarily close to a full turn can overflow even i64.
    // Allow room for the diameter and a change of frame.
    if sweep.abs() > 359.99 && center.distance(start) > Coord::MAX as f64 / 4.0 {
        return None;
    }
    Some(center)
}

pub(super) fn wire(start: Point, end: Point, sweep: f64) -> Shape {
    match centre(start, end, sweep) {
        Some(center) => Shape::Arc {
            center,
            radius: center.distance(start).round() as Coord,
            start_angle: start.angle_from(center),
            sweep,
        },
        None => Shape::Line { start, end },
    }
}

/// Each vertex gives the sweep of the side to the next one, including the closing side.
pub(super) fn polygon(mut vertices: impl Iterator<Item = (Point, f64)>) -> Contour {
    let Some((start, first)) = vertices.next() else {
        return Contour::default();
    };
    let mut previous = (start, first);
    let segments = vertices.chain([(start, first)]).map(|vertex| {
        let (from, sweep) = std::mem::replace(&mut previous, vertex);
        let to = vertex.0;
        match centre(from, to, sweep) {
            Some(center) => PathSegment::Arc { center, to, sweep },
            None => PathSegment::Line { to },
        }
    });
    Contour {
        start,
        segments: segments.collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Coord, Point, Shape, centre, wire};

    #[test]
    fn a_curve_bends_to_the_right_of_a_left_turn() {
        // LG-ESCH-6.1, LG-EPCB-5.2
        let r: Coord = 1_000_000;
        // A quarter counter-clockwise about the origin.
        let Shape::Arc { center, sweep, .. } = wire(Point::new(r, 0), Point::new(0, r), 90.0)
        else {
            panic!("expected a quarter circle");
        };
        assert_eq!((center, sweep), (Point::ZERO, 90.0));
        // The same points the long way round, clockwise.
        let center = centre(Point::new(r, 0), Point::new(0, r), -270.0).unwrap();
        assert_eq!(center, Point::ZERO);
        assert_eq!(centre(Point::ZERO, Point::ZERO, 90.0), None);
        assert_eq!(centre(Point::ZERO, Point::new(r, 0), 0.0), None);
        assert_eq!(
            centre(Point::ZERO, Point::new(r, 0), 360.0_f64.next_down()),
            None
        );
    }
}
