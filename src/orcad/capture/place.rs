//! Places symbols on a sheet: turns and mirrors them and gives their primitives as shapes of the model.

use std::cell::Cell;

use ecad_model::Point;
use ecad_model::geometry::{Contour, Dash, Fill, Polygon, Shape, Stroke, Text, normalize_degrees};
use ecad_model::schematic::{SchGraphic, SchImage};

use super::drawing::{Extent, FARTHEST, Figure, Inside, Primitive, Spot};
use super::lettering::{self, Purpose};
use super::part::Context;
use super::picture;

/// Nanometres in a unit of the file, a hundredth of an inch.
pub(super) const UNIT: i64 = 254_000;
/// Nanometres in a mil.
const MIL: i64 = 25_400;

fn length(units: i64) -> i64 {
    units.clamp(-FARTHEST, FARTHEST) * UNIT
}

/// How a page lies in the sheet.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Paper {
    /// Height of the paper in nanometres: Y counts down in the file.
    pub height: i64,
}

impl Paper {
    pub fn point(self, spot: Spot) -> Point {
        Point::new(length(spot.x), self.height - length(spot.y))
    }
}

/// A turn, a mirroring and a place for a symbol.
#[derive(Debug, Clone, Copy)]
pub(super) struct Placement {
    /// Where the origin of the symbol comes to lie.
    pub origin: Spot,
    /// Quarter turns counter-clockwise.
    pub turns: u8,
    /// Mirrored left to right after the turn.
    pub is_mirrored: bool,
}

impl Placement {
    /// A symbol with its origin at a place, as drawn.
    pub fn at(origin: Spot) -> Self {
        Self {
            origin,
            turns: 0,
            is_mirrored: false,
        }
    }

    /// The box of the symbol, turned and mirrored, has its upper left corner at `corner`.
    pub fn of(corner: Spot, orientation: u8, extent: Extent) -> Self {
        let is_mirrored = orientation & 4 != 0;
        let turns = if is_mirrored {
            // The file mirrors first and turns then.
            (4 - (orientation & 3)) & 3
        } else {
            orientation & 3
        };
        let mut placement = Self {
            origin: Spot::default(),
            turns,
            is_mirrored,
        };
        let size = Spot::new(extent.high.x, extent.high.y);
        let turned = Extent::of(placement.spot(Spot::default()), placement.spot(size));
        placement.origin = Spot::new(corner.x - turned.low.x, corner.y - turned.low.y);
        placement
    }

    /// A place of the symbol on the page.
    pub fn spot(&self, Spot { x, y }: Spot) -> Spot {
        let turned = match self.turns {
            0 => Spot::new(x, y),
            1 => Spot::new(y, -x),
            2 => Spot::new(-x, -y),
            _ => Spot::new(-y, x),
        };
        let x = if self.is_mirrored {
            -turned.x
        } else {
            turned.x
        };
        self.origin.plus(Spot::new(x, turned.y))
    }

    /// Rotation of the model in degrees, which comes before its mirroring too.
    pub fn rotation(&self) -> f64 {
        f64::from(self.turns) * 90.0
    }

    pub fn is_sideways(&self) -> bool {
        self.turns % 2 == 1
    }
}

/// What a symbol draws on a sheet.
#[derive(Debug, Default)]
pub(super) struct Drawn {
    pub graphics: Vec<SchGraphic>,
    pub texts: Vec<Text>,
    pub images: Vec<SchImage>,
    /// Pictures of a kind that cannot be shown.
    pub lost_images: usize,
}

/// Most bytes that the drawings, pins and properties of all placed items take, 256 MiB. Each item has a copy of its
/// symbol, so that a small file could ask for any amount.
const MAX_COPIED: usize = 1 << 28;

/// What is left for copies of symbols.
#[derive(Debug)]
pub(super) struct Budget(Cell<Option<usize>>);

impl Default for Budget {
    fn default() -> Self {
        Self(Cell::new(Some(MAX_COPIED)))
    }
}

impl Budget {
    /// Takes what a copy costs. Once there is not enough, nothing more is copied.
    pub fn spend(&self, bytes: usize) -> bool {
        self.0
            .set(self.0.get().and_then(|left| left.checked_sub(bytes)));
        !self.is_spent()
    }

    pub fn is_spent(&self) -> bool {
        self.0.get().is_none()
    }
}

/// About how many bytes a primitive takes in the model.
fn cost(figure: &Figure) -> usize {
    256 + match figure {
        Figure::Text { text, .. } => text.len(),
        Figure::Picture { data, .. } => data.len(),
        Figure::Polygon(spots) | Figure::Polyline(spots) | Figure::Bezier(spots) => {
            spots.len().saturating_mul(64)
        }
        Figure::Arc(_) => 512,
        Figure::Rectangle(..) | Figure::Line(..) | Figure::Ellipse(..) => 0,
    }
}

/// Draws primitives at their place.
pub(super) fn draw(
    context: Context<'_>,
    placement: &Placement,
    primitives: &[Primitive],
    color: u32,
) -> Drawn {
    let (library, paper) = (context.library, context.paper);
    let mut drawn = Drawn::default();
    let point = |spot: Spot| paper.point(placement.spot(spot));
    for primitive in primitives {
        if !context.cache.budget.spend(cost(&primitive.figure)) {
            break;
        }
        match &primitive.figure {
            Figure::Text {
                corners,
                font,
                text,
            } => {
                let [a, b] = corners.map(|c| placement.spot(c));
                let corner = paper.point(Extent::of(a, b).low);
                let turns = u32::from(placement.is_sideways());
                let font = (*font, Purpose::Property);
                let mut text = lettering::text(library, text, corner, font, turns);
                text.style.color = lettering::color(color);
                drawn.texts.push(text);
            }
            Figure::Picture { corners, data, ole } => {
                let [a, b] = corners.map(point);
                match picture::image(data, *ole) {
                    Some((mime, data)) => drawn.images.push(SchImage {
                        min: Point::new(a.x.min(b.x), a.y.min(b.y)),
                        max: Point::new(a.x.max(b.x), a.y.max(b.y)),
                        mime: mime.to_owned(),
                        data,
                        ..SchImage::default()
                    }),
                    None => drawn.lost_images += 1,
                }
            }
            figure => {
                for shape in shapes(figure, &point, placement) {
                    drawn.graphics.push(SchGraphic {
                        shape,
                        stroke: stroke(primitive.line_style, primitive.line_width, color),
                        fill: fill(primitive.inside, color),
                    });
                }
            }
        }
    }
    drawn
}

/// A line of the file: its style, its width and its colour.
pub(super) fn stroke(style: u32, width: u32, color: u32) -> Stroke {
    Stroke {
        width: match width {
            1 => 30 * MIL,
            2 => 50 * MIL,
            _ => 0,
        },
        color: lettering::color(color),
        dash: match style {
            1 => Dash::Dash,
            2 => Dash::Dot,
            3 => Dash::DashDot,
            4 => Dash::DashDotDot,
            _ => Dash::Solid,
        },
        ..Stroke::default()
    }
}

fn fill(inside: Inside, color: u32) -> Fill {
    match inside {
        Inside::Solid => lettering::color(color).map_or(Fill::Outline, Fill::Color),
        Inside::Empty | Inside::Hatched => Fill::None,
    }
}

fn shapes(figure: &Figure, point: &impl Fn(Spot) -> Point, placement: &Placement) -> Vec<Shape> {
    let points = |spots: &[Spot]| -> Vec<Point> { spots.iter().map(|s| point(*s)).collect() };
    let one = match figure {
        Figure::Rectangle(a, b) => {
            let (a, b) = (point(*a), point(*b));
            Shape::Rect {
                min: Point::new(a.x.min(b.x), a.y.min(b.y)),
                max: Point::new(a.x.max(b.x), a.y.max(b.y)),
                corner_radius: 0,
            }
        }
        Figure::Line(a, b) => Shape::Line {
            start: point(*a),
            end: point(*b),
        },
        Figure::Ellipse(a, b) => ellipse(point(*a), point(*b)),
        Figure::Arc(corners) => arc(corners.map(point), placement.is_mirrored),
        Figure::Polygon(spots) => {
            Shape::Polygon(Polygon::simple(Contour::from_points(&points(spots))))
        }
        Figure::Polyline(spots) => Shape::Polyline {
            points: points(spots),
        },
        Figure::Bezier(spots) => return curves(&points(spots)),
        Figure::Text { .. } | Figure::Picture { .. } => return Vec::new(),
    };
    vec![one]
}

/// A chain of curves, in which each begins at the end of the last.
fn curves(points: &[Point]) -> Vec<Shape> {
    let chains = points.windows(4).step_by(3);
    let curves = chains.filter_map(|four| {
        let points = four.try_into().ok()?;
        Some(Shape::Bezier { points })
    });
    curves.collect()
}

/// The centre and the radii of the ellipse in a box.
fn radii(a: Point, b: Point) -> (Point, i64, i64) {
    let center = Point::new(a.x.midpoint(b.x), a.y.midpoint(b.y));
    (center, (a.x - b.x).abs() / 2, (a.y - b.y).abs() / 2)
}

fn ellipse(a: Point, b: Point) -> Shape {
    let (center, radius_x, radius_y) = radii(a, b);
    if radius_x == radius_y {
        return Shape::Circle {
            center,
            radius: radius_x,
        };
    }
    Shape::Ellipse {
        center,
        radius_x,
        radius_y,
        rotation: 0.0,
    }
}

/// An arc of the ellipse in a box. It runs counter-clockwise from the start to the end, which say only a direction
/// from the centre; mirroring turns that around.
fn arc([a, b, start, end]: [Point; 4], is_mirrored: bool) -> Shape {
    let (center, radius_x, radius_y) = radii(a, b);
    let (start, end) = if is_mirrored {
        (end, start)
    } else {
        (start, end)
    };
    if radius_x == 0 || radius_y == 0 {
        return Shape::Line { start, end };
    }
    // The angle on the circle that the ellipse is stretched from.
    let angle = |p: Point| {
        let x = (p.x - center.x) as f64 / radius_x as f64;
        let y = (p.y - center.y) as f64 / radius_y as f64;
        y.atan2(x).to_degrees()
    };
    let start_angle = angle(start);
    let sweep = match normalize_degrees(angle(end) - start_angle) {
        sweep if sweep < 1e-6 => 360.0,
        sweep => sweep,
    };
    if radius_x == radius_y {
        return Shape::Arc {
            center,
            radius: radius_x,
            start_angle: normalize_degrees(start_angle),
            sweep,
        };
    }
    let steps = 24;
    let at = |step: i32| {
        let angle = (start_angle + sweep * f64::from(step) / f64::from(steps)).to_radians();
        let (sin, cos) = angle.sin_cos();
        let x = center.x as f64 + radius_x as f64 * cos;
        Point::from_f64(x, center.y as f64 + radius_y as f64 * sin)
    };
    Shape::Polyline {
        points: (0..=steps).map(at).collect(),
    }
}
