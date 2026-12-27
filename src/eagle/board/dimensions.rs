//! Dimensions, drawn as lines and a text.

use ecad_model::board::TextRole;
use ecad_model::geometry::{Coord, Point, Shape, normalize_degrees, to_mil, to_mm};

use super::builder::{Builder, Owner};
use super::values::{coordinate, length, number, point, yes};
use crate::eagle::tree::Node;

/// The width of the lines when the file does not say it.
const USUAL_WIDTH: &str = "0.13";
/// The length and half the width of an arrow, as parts of the size of the text.
const ARROW: [f64; 2] = [0.8, 0.2];
/// How far the text is from its line, as a part of its size.
const TEXT_GAP: f64 = 0.4;

impl Builder<'_> {
    /// A dimension of the board.
    pub fn dimension(&mut self, node: &Node, owner: &Owner) {
        let [first, second, middle] =
            [("x1", "y1"), ("x2", "y2"), ("x3", "y3")].map(|(x, y)| point(node, x, y));
        let along = match node.attr("dtype") {
            None | Some("parallel") => second - first,
            Some("horizontal") => Point::new(1_000_000, 0),
            Some("vertical") => Point::new(0, 1_000_000),
            Some("radius" | "diameter") => {
                self.measure(node, first, second, middle, owner);
                return;
            }
            Some("leader") => {
                self.stroke(node, "width", first, second, owner);
                self.stroke(node, "width", second, middle, owner);
                self.arrow(node, first, second, owner);
                return;
            }
            Some(other) => {
                self.inform("dimension", "A dimension of this kind was left out.", other);
                return;
            }
        };
        let [start, end] = [first, second].map(|p| foot(p, middle, along));
        self.stroke(node, "extwidth", first, start, owner);
        self.stroke(node, "extwidth", second, end, owner);
        self.measure(node, start, end, start.lerp(end, 0.5), owner);
    }

    /// A line with arrows and its length at `middle`.
    fn measure(&mut self, node: &Node, start: Point, end: Point, middle: Point, owner: &Owner) {
        self.stroke(node, "width", start, end, owner);
        self.arrow(node, start, end, owner);
        self.arrow(node, end, start, owner);
        let half_turn = normalize_degrees(end.angle_from(start)) % 180.0;
        let degrees = if half_turn > 90.0 {
            half_turn + 180.0
        } else {
            half_turn
        };
        let size = text_size(node);
        let gap = Point::new(0, coordinate(size as f64 * TEXT_GAP));
        let at = middle + gap.rotated(Point::ZERO, degrees);
        let text = Node::new("text")
            .with("x", to_mm(at.x))
            .with("y", to_mm(at.y))
            .with("size", to_mm(size))
            .with("ratio", node.attr("textratio").unwrap_or("8"))
            .with("font", "vector")
            .with("layer", node.attr("layer").unwrap_or_default())
            .with("align", "bottom-center")
            .with("rot", format!("SR{degrees}"));
        self.write(
            &text,
            &measured(node, start.distance(end)),
            TextRole::Plain,
            owner,
        );
    }

    fn stroke(&mut self, node: &Node, width: &str, start: Point, end: Point, owner: &Owner) {
        if start == end {
            return;
        }
        let width = node
            .attr(width)
            .filter(|w| *w != "0")
            .unwrap_or(USUAL_WIDTH);
        let line = Node::new("wire")
            .with("width", width)
            .with("layer", node.attr("layer").unwrap_or_default());
        self.line(&line, &Shape::Line { start, end }, owner);
    }

    /// An arrow at `tip` of a line that comes from `from`.
    fn arrow(&mut self, node: &Node, tip: Point, from: Point, owner: &Owner) {
        let size = text_size(node) as f64;
        let [length, half_width] = ARROW.map(|part| coordinate(size * part));
        let degrees = from.angle_from(tip);
        for y in [half_width, -half_width] {
            let end = tip + Point::new(length, y).rotated(Point::ZERO, degrees);
            self.stroke(node, "width", tip, end, owner);
        }
    }
}

fn text_size(node: &Node) -> Coord {
    length(node, "textsize")
        .filter(|s| *s > 0)
        .unwrap_or(1_778_000)
}

/// Where the line from `p` at a right angle meets the line through `on` that runs `along`.
fn foot(p: Point, on: Point, along: Point) -> Point {
    let (ax, ay) = (along.x as f64, along.y as f64);
    let square = ax.mul_add(ax, ay * ay);
    if square == 0.0 {
        return p;
    }
    let share = ((p.x - on.x) as f64 * ax + (p.y - on.y) as f64 * ay) / square;
    on + Point::new(coordinate(ax * share), coordinate(ay * share))
}

/// A length in the unit of the dimension.
fn measured(node: &Node, nanometres: f64) -> String {
    let length = coordinate(nanometres);
    let unit = node.attr("unit").unwrap_or("mm");
    let value = match unit {
        "mic" => to_mm(length) * 1000.0,
        "mil" => to_mil(length),
        "inch" => to_mil(length) / 1000.0,
        _ => to_mm(length),
    };
    let digits = number(node, "precision").unwrap_or(2.0).clamp(0.0, 9.0) as usize;
    let shown = if yes(node, "visible", false) {
        unit
    } else {
        ""
    };
    format!("{value:.digits$}{shown}")
}
