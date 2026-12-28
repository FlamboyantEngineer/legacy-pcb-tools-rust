//! What the parts of a board have in common while it is put together.

use ecad_model::Diagnostic;
use ecad_model::board::{
    Board, ComponentId, Drill, Graphic, Hole, Islands, KeepOut, NetId, NetInterner, PadJoin,
    Thermal, Track, Zone, ZoneSettings,
};
use ecad_model::geometry::{
    Contour, Coord, Dash, PathSegment, Point, Polygon, Shape, Stroke, normalize_degrees,
};
use ecad_model::layer::Layer;

use super::layers::{Layers, Place};
use super::rules::Rules;
use super::turn::{Frame, Turn};
use super::values::{coordinate, layer, length, number, point, yes};
use crate::eagle::budget::Budget;
use crate::eagle::tree::Node;
use crate::notes::Notes;

/// A curve with less than this many degrees is a straight line. Its radius would be thousands of times its length.
const LEAST_CURVE: f64 = 0.01;
/// A stroke that is not drawn, for areas without a line around them.
const NO_STROKE: Coord = -1;
/// The rank of an area that is filled last.
const LAST_RANK: i32 = 6;

/// Most elements that the packages on a board draw, counting them for each part. A real board has tens of thousands.
const MOST_ELEMENTS: usize = 1_000_000;

/// What a drawing belongs to and where it is.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Owner {
    pub frame: Frame,
    pub component: Option<ComponentId>,
    pub net: Option<NetId>,
}

/// A line of the layer Dimension.
#[derive(Debug, Clone)]
pub(super) struct Edge {
    pub shape: Shape,
    pub width: Coord,
    component: Option<ComponentId>,
}

/// A board that is put together.
pub(super) struct Builder<'a> {
    pub board: Board,
    pub layers: Layers,
    pub rules: Rules,
    pub nets: NetInterner,
    /// How much the packages of the parts may still draw.
    pub budget: Budget,
    /// The lines of the board outline and of cut-outs.
    pub edges: Vec<Edge>,
    /// What the texts of the drawing can refer to.
    pub drawing: super::texts::Drawing<'a>,
    /// `pcb` or `lib`, for the codes of the notes.
    pub kind: &'static str,
    notes: &'a mut Notes,
}

impl<'a> Builder<'a> {
    pub fn new(
        kind: &'static str,
        layers: Layers,
        rules: Rules,
        drawing: super::texts::Drawing<'a>,
        notes: &'a mut Notes,
    ) -> Self {
        let board = Board::default();
        Self {
            nets: NetInterner::new(&board),
            board,
            layers,
            rules,
            budget: Budget::of(MOST_ELEMENTS),
            edges: Vec::new(),
            drawing,
            kind,
            notes,
        }
    }

    pub fn inform(&mut self, code: &str, message: &str, item: impl Into<String>) {
        let code = format!("eagle.{}.{code}", self.kind);
        self.notes.add(Diagnostic::info(code, message), item);
    }

    pub fn warn(&mut self, code: &str, message: &str, item: impl Into<String>) {
        let code = format!("eagle.{}.{code}", self.kind);
        self.notes.add(Diagnostic::warning(code, message), item);
    }

    /// Where the layer of a drawing is. None, with a note, when the board does not have it.
    pub fn place(&mut self, node: &Node, owner: &Owner) -> Option<Place> {
        let number = layer(node);
        match self.layers.place(number, owner.frame.turn.mirrored) {
            Place::Airwire => None,
            Place::Missing => {
                self.warn(
                    "layer-missing",
                    "A drawing on a layer that the board does not have was left out.",
                    self.layers.name(number),
                );
                None
            }
            place => Some(place),
        }
    }

    /// Adds a drawing: a wire, a circle and so on. An element that is something else gets a note.
    pub fn draw(&mut self, node: &Node, owner: &Owner) {
        match node.name.as_str() {
            "wire" => {
                let shape = wire(node);
                self.line(node, &shape, owner);
            }
            "circle" => self.circle(node, owner),
            "rectangle" => {
                let shape = rectangle(node);
                self.area(node, &shape, NO_STROKE, owner);
            }
            "polygon" => self.polygon(node, owner),
            "frame" => {
                let (min, max) = (point(node, "x1", "y1"), point(node, "x2", "y2"));
                let corner_radius = 0;
                let shape = Shape::Rect {
                    min,
                    max,
                    corner_radius,
                };
                self.line(node, &shape, owner);
            }
            "hole" => self.hole(node, owner),
            "description" => {}
            other => self.inform("unknown-element", "An unknown element was left out.", other),
        }
    }

    /// A line of the width of the element.
    pub fn line(&mut self, node: &Node, shape: &Shape, owner: &Owner) {
        let Some(place) = self.place(node, owner) else {
            return;
        };
        let shape = owner.frame.shape(shape);
        let stroke = Stroke {
            width: length(node, "width").unwrap_or_default().max(0),
            dash: match node.attr("style") {
                Some("longdash") => Dash::Dash,
                Some("shortdash") => Dash::Dot,
                Some("dashdot") => Dash::DashDot,
                _ => Dash::Solid,
            },
            ..Stroke::default()
        };
        let is_track = matches!(shape, Shape::Line { .. } | Shape::Arc { .. }) && stroke.width > 0;
        match place {
            Place::Copper(layer) if is_track => self.board.tracks.push(Track {
                layer,
                width: stroke.width,
                shape,
                net: owner.net,
                component: owner.component,
                id: None,
            }),
            _ => self.graphic(place, shape, stroke, false, owner),
        }
    }

    fn graphic(&mut self, place: Place, shape: Shape, stroke: Stroke, filled: bool, owner: &Owner) {
        let (layer, keepout) = match place {
            Place::Copper(layer) | Place::Drawing(layer) => (layer, None),
            Place::Restrict(layer, keepout) => (layer, Some(keepout)),
            Place::Edge => {
                self.edges.push(Edge {
                    shape: shape.clone(),
                    width: stroke.width,
                    component: owner.component,
                });
                (Layer::BoardOutline, None)
            }
            Place::Airwire | Place::Missing => return,
        };
        self.board.graphics.push(Graphic {
            filled: filled && place != Place::Edge,
            component: owner.component,
            net: owner.net,
            keepout,
            ..Graphic::new(layer, shape, stroke)
        });
    }

    /// A circle. One without a width is a disc.
    fn circle(&mut self, node: &Node, owner: &Owner) {
        let shape = Shape::Circle {
            center: point(node, "x", "y"),
            radius: length(node, "radius").unwrap_or_default().max(0),
        };
        let width = length(node, "width").unwrap_or_default();
        if width > 0 {
            self.line(node, &shape, owner);
        } else {
            self.area(node, &shape, NO_STROKE, owner);
        }
    }

    /// A filled area, with a line of this width around it.
    fn area(&mut self, node: &Node, shape: &Shape, width: Coord, owner: &Owner) {
        let Some(place) = self.place(node, owner) else {
            return;
        };
        if let Place::Restrict(layer, keepout) = place {
            self.keep_out(layer, keepout, &owner.frame.contour(&outline(shape)), owner);
            return;
        }
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        let shape = owner.frame.shape(shape);
        self.graphic(place, shape, stroke, true, owner);
    }

    fn keep_out(&mut self, layer: Layer, keepout: KeepOut, outline: &Contour, owner: &Owner) {
        self.board.zones.push(Zone {
            keepout: Some(keepout),
            component: owner.component,
            ..zone(layer, outline.clone())
        });
    }

    /// A polygon, which is a pour when it belongs to a net.
    fn polygon(&mut self, node: &Node, owner: &Owner) {
        let Some(outline) = corners(node) else {
            self.warn(
                "polygon-without-area",
                "A polygon with fewer than three corners was left out.",
                self.layers.name(layer(node)),
            );
            return;
        };
        let width = length(node, "width").unwrap_or_default().max(0);
        let pour = node.attr("pour");
        if pour == Some("cutout") {
            let Some(Place::Copper(layer)) = self.place(node, owner) else {
                return;
            };
            let no_pours = KeepOut {
                tracks: false,
                vias: false,
                pads: false,
                pours: true,
                footprints: false,
            };
            self.keep_out(layer, no_pours, &owner.frame.contour(&outline), owner);
            return;
        }
        if pour == Some("hatch") {
            self.inform(
                "hatched-area",
                "Hatched areas are shown as solid ones.",
                self.layers.name(layer(node)),
            );
        }
        if owner.net.is_some() {
            self.pour(node, outline, width, owner);
        } else {
            let shape = Shape::Polygon(Polygon::simple(outline));
            self.area(node, &shape, width, owner);
        }
    }

    fn pour(&mut self, node: &Node, outline: Contour, width: Coord, owner: &Owner) {
        let Some(Place::Copper(layer)) = self.place(node, owner) else {
            return;
        };
        let net = owner.net.and_then(|n| self.board.nets.get(n));
        let net = net.map(|n| n.name.clone()).unwrap_or_default();
        self.inform(
            "pours-without-copper",
            "Copper pours show their outline only: EAGLE computes their copper when it draws them and does not save it.",
            net,
        );
        let thermal = Thermal {
            gap: self.rules.thermal_gap,
            spoke: width,
        };
        // The areas of rank 1 are filled first.
        let rank = number(node, "rank").unwrap_or(1.0).clamp(1.0, 7.0) as i32;
        self.board.zones.push(Zone {
            net: owner.net,
            component: owner.component,
            priority: (LAST_RANK - rank).max(0),
            settings: Some(ZoneSettings {
                clearance: length(node, "isolate").filter(|c| *c > 0),
                min_width: Some(width).filter(|w| *w > 0),
                pads: Some(if yes(node, "thermals", true) {
                    PadJoin::Thermal(thermal)
                } else {
                    PadJoin::Solid
                }),
                islands: Some(if yes(node, "orphans", false) {
                    Islands::Keep
                } else {
                    Islands::Remove
                }),
            }),
            ..zone(layer, outline)
        });
    }

    /// The hole that a mill leaves along a line.
    pub fn slot(&mut self, edge: &Edge) {
        let Shape::Line { start, end } = edge.shape else {
            return;
        };
        let length = coordinate(start.distance(end)) + edge.width;
        self.board.holes.push(Hole {
            position: start.lerp(end, 0.5),
            drill: Drill {
                diameter: edge.width,
                slot_length: Some(length).filter(|l| *l > edge.width),
                slot_rotation: normalize_degrees(end.angle_from(start)),
                ..Drill::default()
            },
            component: edge.component,
            ..Hole::default()
        });
    }

    fn hole(&mut self, node: &Node, owner: &Owner) {
        let mut hole = Hole {
            position: owner.frame.point(point(node, "x", "y")),
            component: owner.component,
            ..Hole::default()
        };
        hole.drill.diameter = length(node, "drill").unwrap_or_default().max(0);
        self.board.holes.push(hole);
    }
}

fn zone(layer: Layer, outline: Contour) -> Zone {
    Zone {
        layer,
        net: None,
        outline,
        holes: Vec::new(),
        fill: Vec::new(),
        priority: 0,
        keepout: None,
        component: None,
        name: None,
        id: None,
        settings: None,
    }
}

/// The outline of a closed shape.
fn outline(shape: &Shape) -> Contour {
    match shape {
        Shape::Circle { center, radius } => Contour::circle(*center, *radius),
        Shape::Rect { min, max, .. } => Contour::rect(*min, *max),
        Shape::Polygon(polygon) => polygon.outline.clone(),
        Shape::Line { .. }
        | Shape::Arc { .. }
        | Shape::Ellipse { .. }
        | Shape::Polyline { .. }
        | Shape::Bezier { .. } => Contour::default(),
    }
}

/// The centre of the arc from one point to another that turns by this many degrees. None when it is a straight line.
fn centre(start: Point, end: Point, curve: f64) -> Option<Point> {
    let curve = curve % 360.0;
    if curve.abs() < LEAST_CURVE || start == end {
        return None;
    }
    let (dx, dy) = ((end.x - start.x) as f64, (end.y - start.y) as f64);
    // How far the centre is to the left of the middle of the chord, as a part of its length.
    let left = 0.5 / (curve.to_radians() / 2.0).tan();
    Some(Point::new(
        coordinate((dx / 2.0).mul_add(1.0, start.x as f64) - dy * left),
        coordinate((dy / 2.0).mul_add(1.0, start.y as f64) + dx * left),
    ))
}

/// The line or the arc of a wire.
fn wire(node: &Node) -> Shape {
    let (start, end) = (point(node, "x1", "y1"), point(node, "x2", "y2"));
    let curve = number(node, "curve").unwrap_or_default() % 360.0;
    match centre(start, end, curve) {
        Some(center) => Shape::Arc {
            center,
            radius: coordinate(start.distance(center)),
            start_angle: start.angle_from(center),
            sweep: curve,
        },
        None => Shape::Line { start, end },
    }
}

/// A rectangle, which turns about its centre.
fn rectangle(node: &Node) -> Shape {
    let (a, b) = (point(node, "x1", "y1"), point(node, "x2", "y2"));
    let degrees = Turn::of(node.attr("rot")).degrees;
    if normalize_degrees(degrees) == 0.0 {
        return Shape::Rect {
            min: Point::new(a.x.min(b.x), a.y.min(b.y)),
            max: Point::new(a.x.max(b.x), a.y.max(b.y)),
            corner_radius: 0,
        };
    }
    let middle = a.lerp(b, 0.5);
    let corners = [a, Point::new(b.x, a.y), b, Point::new(a.x, b.y)];
    let corners = corners.map(|c| c.rotated(middle, degrees));
    Shape::Polygon(Polygon::simple(Contour::from_points(&corners)))
}

/// The outline of a polygon. A corner says how the side to the next one is bent.
fn corners(node: &Node) -> Option<Contour> {
    let corners: Vec<_> = node
        .all("vertex")
        .map(|v| {
            let curve = number(v, "curve").unwrap_or_default() % 360.0;
            (point(v, "x", "y"), curve)
        })
        .collect();
    let bent = corners.iter().any(|(_, curve)| curve.abs() >= LEAST_CURVE);
    if corners.len() < 2 || (corners.len() < 3 && !bent) {
        return None;
    }
    let ends = corners.iter().cycle().skip(1);
    let segments =
        corners
            .iter()
            .zip(ends)
            .map(|(&(from, curve), &(to, _))| match centre(from, to, curve) {
                Some(center) => PathSegment::Arc {
                    center,
                    to,
                    sweep: curve,
                },
                None => PathSegment::Line { to },
            });
    Some(Contour {
        start: corners.first()?.0,
        segments: segments.collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::{Node, wire};
    use ecad_model::geometry::{Point, Shape};

    #[test]
    fn a_wire_with_a_curve_is_an_arc() {
        // LG-EPCB-5.2
        let node = Node::new("wire")
            .with("x1", 1)
            .with("y1", 0)
            .with("x2", 0)
            .with("y2", 1);
        let bent = |curve| wire(&node.clone().with("curve", curve));
        let arc = |center, start_angle, sweep| Shape::Arc {
            center,
            radius: 1_000_000,
            start_angle,
            sweep,
        };
        assert_eq!(bent(90.0), arc(Point::ZERO, 0.0, 90.0));
        let corner = Point::new(1_000_000, 1_000_000);
        assert_eq!(bent(-90.0), arc(corner, 270.0, -90.0));
        assert!(matches!(bent(0.0), Shape::Line { .. }));
        assert!(matches!(bent(1e-9), Shape::Line { .. }));
    }
}
