//! Places of parts and pins, and the forms and texts in them.

use ecad_model::geometry::{
    Contour, Coord, Dash, Fill, FontFamily, HAlign, PathSegment, Point, Polygon, Shape, Stroke,
    Text, TextMetrics, TextStyle, VAlign, normalize_degrees,
};
use ecad_model::schematic::SchGraphic;

use super::super::data::{Font, FontChoice, Piece, PieceKind, TextPlace};

/// Average width of a character as a part of its height, to find the middle of a text.
const ADVANCE: f64 = 0.75;

/// Where something is placed: turned, mirrored and moved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Frame {
    at: Point,
    /// The images of the unit vectors along X and Y.
    x: (f64, f64),
    y: (f64, f64),
}

impl Frame {
    /// Only moved.
    pub fn moved(at: Point) -> Self {
        Self::new(at, 0.0, 0)
    }

    /// Turned by `rotation` degrees, then mirrored: bit 1 left to right, bit 2 top to bottom.
    pub fn new(at: Point, rotation: f64, mirror: u8) -> Self {
        let (sin, cos) = rotation.to_radians().sin_cos();
        let sx = if mirror & 1 == 0 { 1.0 } else { -1.0 };
        let sy = if mirror & 2 == 0 { 1.0 } else { -1.0 };
        Self {
            at,
            x: (cos * sx, sin * sy),
            y: (-sin * sx, cos * sy),
        }
    }

    /// The place of `inner`, which is placed in this frame.
    pub fn then(&self, inner: &Self) -> Self {
        Self {
            at: self.point(inner.at),
            x: self.vector(inner.x),
            y: self.vector(inner.y),
        }
    }

    pub fn origin(&self) -> Point {
        self.at
    }

    fn vector(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (x * self.x.0 + y * self.y.0, x * self.x.1 + y * self.y.1)
    }

    pub fn point(&self, p: Point) -> Point {
        let (x, y) = self.vector((p.x as f64, p.y as f64));
        self.at + Point::from_f64(x, y)
    }

    /// The direction of a vector, in degrees.
    pub fn angle(&self, vector: Point) -> f64 {
        let (x, y) = self.vector((vector.x as f64, vector.y as f64));
        // Without the noise of the sine of a quarter turn.
        let angle = normalize_degrees(y.atan2(x).to_degrees());
        normalize_degrees((angle * 1000.0).round() / 1000.0)
    }

    fn mirrored(&self) -> bool {
        self.x.0 * self.y.1 - self.x.1 * self.y.0 < 0.0
    }

    /// A piece as shapes of the model.
    pub fn graphics(&self, piece: &Piece) -> Vec<SchGraphic> {
        let graphic = |shape| SchGraphic {
            shape,
            stroke: stroke(piece.width, piece.dash),
            fill: if piece.kind == PieceKind::Filled {
                Fill::Outline
            } else {
                Fill::None
            },
        };
        let points: Vec<Point> = piece.corners.iter().map(|c| self.point(c.at)).collect();
        if piece.kind == PieceKind::Circle {
            let &[a, b] = points.as_slice() else {
                return Vec::new();
            };
            let radius = (a.distance(b) / 2.0).round() as Coord;
            let center = a.lerp(b, 0.5);
            return vec![graphic(Shape::Circle { center, radius })];
        }
        let Some((&start, _)) = points.split_first() else {
            return Vec::new();
        };
        let segments = self.segments(piece, &points);
        if segments.is_empty() {
            return Vec::new();
        }
        if piece.kind != PieceKind::Open {
            let mut outline = Contour { start, segments };
            if points.last() != Some(&start) {
                outline.segments.push(PathSegment::Line { to: start });
            }
            return vec![graphic(Shape::Polygon(Polygon::simple(outline)))];
        }
        if piece.corners.iter().all(|c| c.arc.is_none()) {
            return vec![graphic(Shape::Polyline { points })];
        }
        let mut from = start;
        let shape = |segment: PathSegment| {
            let start = std::mem::replace(&mut from, segment.end());
            graphic(match segment {
                PathSegment::Line { to } => Shape::Line { start, end: to },
                PathSegment::Arc { center, sweep, .. } => Shape::Arc {
                    center,
                    radius: center.distance(start).round() as Coord,
                    start_angle: start.angle_from(center),
                    sweep,
                },
            })
        };
        segments.into_iter().map(shape).collect()
    }

    /// The way from each corner to the next.
    fn segments(&self, piece: &Piece, points: &[Point]) -> Vec<PathSegment> {
        let pairs = points.windows(2).zip(&piece.corners);
        let segment = |(pair, corner): (&[Point], _)| {
            let &[from, to] = pair else {
                return None;
            };
            let corner: &super::super::data::Corner = corner;
            let Some(arc) = corner.arc else {
                return Some(PathSegment::Line { to });
            };
            let center = self.point(arc.min.lerp(arc.max, 0.5));
            let clockwise = arc.clockwise != self.mirrored();
            let turn = normalize_degrees(to.angle_from(center) - from.angle_from(center));
            let sweep = match (clockwise, turn == 0.0) {
                (false, true) => 360.0,
                (true, true) => -360.0,
                (false, false) => turn,
                (true, false) => turn - 360.0,
            };
            Some(PathSegment::Arc { center, to, sweep })
        };
        pairs.filter_map(segment).collect()
    }
}

/// A line of a width; none is the thinnest line.
pub(super) fn stroke(width: Coord, dash: Dash) -> Stroke {
    Stroke {
        width: width.max(0),
        dash,
        ..Stroke::default()
    }
}

/// The height of a line of a font as a part of its size, as Windows measures it.
fn line_ratio(family: &str) -> f64 {
    let family = family.to_ascii_lowercase();
    let known = [
        ("verdana", 1.215),
        ("tahoma", 1.207),
        ("courier", 1.133),
        ("times", 1.107),
        ("arial", 1.117),
    ];
    let found = known.iter().find(|(name, _)| family.contains(name));
    found.map_or(1.15, |(_, ratio)| *ratio)
}

/// The capitals of the stroke font as a share of the height of a text, as in the board files of the same program.
const STROKE_CAPITALS: f64 = 0.75;

/// Makes texts with the fonts of the design.
pub(super) struct Lettering {
    pub default_font: Option<Font>,
}

impl Lettering {
    /// A text that stands in a frame. It is always readable from below or from the right.
    pub fn text(&self, frame: &Frame, place: &TextPlace, content: &str) -> Text {
        let (run, up) = if place.upright {
            (Point::new(0, 1), Point::new(-1, 0))
        } else {
            (Point::new(1, 0), Point::new(0, 1))
        };
        let drawn = frame.angle(run);
        let turned = drawn > 90.0 && drawn <= 270.0;
        let rotation = normalize_degrees(if turned { drawn - 180.0 } else { drawn });
        let upside_down = (normalize_degrees(frame.angle(up) - rotation) - 90.0).abs() > 90.0;
        let (h, v) = alignment(place.justification, place.upright);
        Text {
            text: content.to_owned(),
            position: frame.point(place.at),
            rotation,
            style: TextStyle {
                h_align: if turned { flip_h(h) } else { h },
                v_align: if upside_down { flip_v(v) } else { v },
                ..self.style(place)
            },
            visible: true,
        }
    }

    /// Size and font. The height of a text in a font is that of a whole line, from the highest ascender to the lowest
    /// descender, and the model wants the height of its capitals.
    fn style(&self, place: &TextPlace) -> TextStyle {
        let font = match &place.font {
            FontChoice::Stroke => None,
            FontChoice::Default => self.default_font.as_ref(),
            FontChoice::Named(font) => Some(font),
        };
        let mut style = TextStyle {
            metrics: TextMetrics::Altium,
            ..TextStyle::default()
        };
        if let Some(font) = font {
            style.font = Some(font.family.clone());
            style.bold = font.bold;
            style.italic = font.italic;
        } else {
            // The drawers replace a stroke font with a serif face under the other metrics.
            style.metrics = TextMetrics::KiCad;
            style.thickness = place.width.max(0);
        }
        let ratio = style.font.as_deref().map_or(STROKE_CAPITALS, |family| {
            FontFamily::of(&style).cap_ratio() / line_ratio(family)
        });
        style.height = (place.height.max(0) as f64 * ratio).round() as Coord;
        style
    }
}

/// Bits: 4 centre, 8 middle, and right and top in bits 1 and 2, which change places in a text that runs upwards.
fn alignment(bits: u8, upright: bool) -> (HAlign, VAlign) {
    let (right, top) = if upright { (2, 1) } else { (1, 2) };
    let h = match (bits & 4 != 0, bits & right != 0) {
        (true, _) => HAlign::Center,
        (false, true) => HAlign::Right,
        (false, false) => HAlign::Left,
    };
    let v = match (bits & 8 != 0, bits & top != 0) {
        (true, _) => VAlign::Middle,
        (false, true) => VAlign::Top,
        (false, false) => VAlign::Bottom,
    };
    (h, v)
}

fn flip_h(align: HAlign) -> HAlign {
    match align {
        HAlign::Left => HAlign::Right,
        HAlign::Center => HAlign::Center,
        HAlign::Right => HAlign::Left,
    }
}

fn flip_v(align: VAlign) -> VAlign {
    match align {
        VAlign::Top => VAlign::Bottom,
        VAlign::Middle => VAlign::Middle,
        VAlign::Bottom => VAlign::Top,
    }
}

/// About where the middle of a text is.
pub(super) fn middle(text: &Text) -> Point {
    let height = text.style.height as f64;
    let width = text.text.chars().count() as f64 * height * ADVANCE;
    let along = match text.style.h_align {
        HAlign::Left => width / 2.0,
        HAlign::Center => 0.0,
        HAlign::Right => -width / 2.0,
    };
    let across = match text.style.v_align {
        VAlign::Bottom => height / 2.0,
        VAlign::Middle => 0.0,
        VAlign::Top => -height / 2.0,
    };
    let offset = Point::from_f64(along, across);
    text.position + offset.rotated(Point::ZERO, text.rotation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pads::logic::data::{Arc, Corner, mils};
    use HAlign::{Left, Right};
    use VAlign::{Bottom, Top};

    #[test]
    fn mirrored_texts_stay_readable() {
        // LG-PSCH-4.1
        let letters = Lettering { default_font: None };
        let place = |upright, justification| TextPlace {
            at: Point::new(100, 20),
            upright,
            justification,
            ..TextPlace::default()
        };
        let drawn = |rotation, mirror, upright, justification| {
            let frame = Frame::new(Point::ZERO, rotation, mirror);
            let text = letters.text(&frame, &place(upright, justification), "R1");
            let style = &text.style;
            (text.position, text.rotation, style.h_align, style.v_align)
        };
        assert_eq!(
            drawn(0.0, 0, false, 0),
            (Point::new(100, 20), 0.0, Left, Bottom)
        );
        assert_eq!(
            drawn(0.0, 1, false, 0),
            (Point::new(-100, 20), 0.0, Right, Bottom)
        );
        assert_eq!(
            drawn(0.0, 2, false, 0),
            (Point::new(100, -20), 0.0, Left, Top)
        );
        assert_eq!(
            drawn(180.0, 0, false, 0),
            (Point::new(-100, -20), 0.0, Right, Top)
        );
        assert_eq!(
            drawn(90.0, 0, false, 0),
            (Point::new(-20, 100), 90.0, Left, Bottom)
        );
        assert_eq!(
            drawn(270.0, 0, false, 0),
            (Point::new(20, -100), 90.0, Right, Top)
        );
        assert_eq!(
            drawn(0.0, 0, true, 2),
            (Point::new(100, 20), 90.0, Right, Bottom)
        );
        assert_eq!(
            drawn(0.0, 0, true, 1),
            (Point::new(100, 20), 90.0, Left, Top)
        );
    }

    #[test]
    fn arcs_keep_their_side_when_mirrored() {
        // LG-PSCH-3.4
        let arc = Some(Arc {
            min: Point::new(0, mils(-100.0)),
            max: Point::new(mils(200.0), mils(100.0)),
            clockwise: true,
        });
        let piece = Piece {
            corners: vec![
                Corner {
                    at: Point::ZERO,
                    arc,
                },
                Corner {
                    at: Point::new(mils(200.0), 0),
                    arc: None,
                },
            ],
            ..Piece::default()
        };
        let sweep = |mirror| match Frame::new(Point::ZERO, 0.0, mirror).graphics(&piece)[0].shape {
            Shape::Arc { sweep, .. } => sweep,
            _ => f64::NAN,
        };
        assert_eq!(
            [sweep(0), sweep(1), sweep(2), sweep(3)],
            [-180.0, 180.0, 180.0, -180.0]
        );
    }
}
