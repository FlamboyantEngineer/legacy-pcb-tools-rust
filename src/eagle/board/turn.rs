//! How an item is turned and mirrored, and where a point of a package is on the board.

use ecad_model::geometry::{Contour, Point, Shape, normalize_degrees};

/// The attribute `rot`, such as `R90` or `SMR180`: `S` for spin, `M` for mirrored, and the angle.
///
/// EAGLE turns an item first and mirrors it left to right after that. Here the item is mirrored first, as in the
/// model, so the angle of a mirrored one has the other sign.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Turn {
    /// Counter-clockwise, after mirroring.
    pub degrees: f64,
    pub mirrored: bool,
    /// A text with spin may be upside down.
    pub spin: bool,
}

impl Turn {
    pub fn of(rot: Option<&str>) -> Self {
        let Some((marks, angle)) = rot.and_then(|r| r.split_once('R')) else {
            return Self::default();
        };
        let angle: f64 = angle.trim().parse().unwrap_or_default();
        let angle = if angle.is_finite() {
            normalize_degrees(angle)
        } else {
            0.0
        };
        let mirrored = marks.contains('M');
        Self {
            degrees: if mirrored { -angle } else { angle },
            mirrored,
            spin: marks.contains('S'),
        }
    }

    /// The turn of an item with this one inside something that is turned itself.
    pub fn inside(self, outer: Self) -> Self {
        let degrees = if outer.mirrored {
            outer.degrees - self.degrees
        } else {
            outer.degrees + self.degrees
        };
        Self {
            degrees,
            mirrored: self.mirrored != outer.mirrored,
            spin: self.spin || outer.spin,
        }
    }

    /// A vector of the item, turned.
    pub fn vector(self, v: Point) -> Point {
        let v = Point::new(if self.mirrored { -v.x } else { v.x }, v.y);
        v.rotated(Point::ZERO, self.degrees)
    }

    /// The angle of a pad or a part in the model, whose bottom side is flipped top to bottom and not left to right.
    pub fn on_its_side(self) -> f64 {
        normalize_degrees(if self.mirrored {
            self.degrees + 180.0
        } else {
            self.degrees
        })
    }

    /// Whether a text with this turn would be upside down for someone who looks at its side of the board. EAGLE turns
    /// such a text by half a circle, unless it has spin.
    pub fn is_upside_down(self) -> bool {
        let seen = normalize_degrees(if self.mirrored {
            -self.degrees
        } else {
            self.degrees
        });
        !self.spin && seen > 90.0 && seen <= 270.0
    }
}

/// Where a package is. The default is the board itself.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Frame {
    pub position: Point,
    pub turn: Turn,
}

impl Frame {
    pub fn point(&self, p: Point) -> Point {
        self.position + self.turn.vector(p)
    }

    pub fn shape(&self, shape: &Shape) -> Shape {
        shape.mapped(|p| self.point(p), self.turn.degrees, self.turn.mirrored)
    }

    pub fn contour(&self, contour: &Contour) -> Contour {
        contour.mapped(|p| self.point(p), self.turn.mirrored)
    }
}

#[cfg(test)]
mod tests {
    use super::{Frame, Turn};
    use ecad_model::geometry::Point;

    #[test]
    fn a_mirrored_part_is_turned_first() {
        // LG-EPCB-3.2
        let frame = Frame {
            position: Point::new(100, 0),
            turn: Turn::of(Some("MR90")),
        };
        // A quarter turn takes (10, 0) to (0, 10), which mirroring leaves where it is.
        assert_eq!(frame.point(Point::new(10, 0)), Point::new(100, 10));
        assert_eq!(frame.point(Point::new(0, 10)), Point::new(110, 0));
    }

    #[test]
    fn a_text_with_spin_stays_upside_down() {
        // LG-EPCB-6.3
        let upside_down = |rot| Turn::of(Some(rot)).is_upside_down();
        assert!(!upside_down("R90"));
        assert!(upside_down("R180"));
        assert!(upside_down("R270"));
        assert!(upside_down("MR270"));
        assert!(!upside_down("MR90"));
        assert!(!upside_down("SR180"));
    }

    #[test]
    fn a_bad_angle_is_none() {
        // LG-EPCB-3.1
        assert_eq!(Turn::of(Some("Rinf")), Turn::default());
        assert_eq!(Turn::of(Some("90")), Turn::default());
    }
}
