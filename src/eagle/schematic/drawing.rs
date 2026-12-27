//! Lines, areas, frames and text of a symbol or a sheet.

use std::collections::BTreeSet;

use ecad_model::geometry::{
    Contour, Coord, Dash, Fill, HAlign, PathSegment, Polygon, Shape, Stroke, Text, TextStyle,
    VAlign, mil,
};
use ecad_model::schematic::SchGraphic;
use ecad_model::{Diagnostic, Point};

use super::values::{Place, Turn, alignment, is_yes, length, number, point};
use crate::eagle::tree::Node;
use crate::notes::Notes;

/// Width of the strip with the zone names along the border of a frame.
const FRAME_STRIP: f64 = 150.0;
/// Height of the zone names of a frame.
const ZONE_NAME: f64 = 90.0;
/// Most zones along one side of a frame. More would be a damaged file.
const MOST_ZONES: i64 = 200;
/// Ink of an area that has no outline of its own.
const NO_OUTLINE: Coord = -1;

/// What the file says about how it is drawn.
#[derive(Debug, Default)]
pub(super) struct Look {
    hidden_layers: BTreeSet<String>,
    /// All text is in the vector font, whatever its own font.
    vector_font: bool,
}

impl Look {
    /// Reads the layers and the settings of the drawing.
    pub fn of(drawing: &Node) -> Self {
        let off = |l: &&Node| l.attr("visible") == Some("no") || l.attr("active") == Some("no");
        let number = |l: &Node| l.attr("number").map(str::to_owned);
        let hidden = drawing.list("layers").filter(off).filter_map(number);
        Self {
            hidden_layers: hidden.collect(),
            vector_font: drawing
                .list("settings")
                .any(|s| is_yes(s, "alwaysvectorfont")),
        }
    }

    /// Whether the layer of an element is shown.
    pub fn show(&self, node: &Node) -> bool {
        node.attr("layer")
            .is_none_or(|l| !self.hidden_layers.contains(l))
    }
}

/// A text of a drawing before its words are known.
#[derive(Debug, Clone)]
pub(super) struct Lettering {
    /// The text as the file has it.
    pub words: String,
    /// The text without words, placed on the sheet.
    pub text: Text,
}

impl Lettering {
    /// The name behind `>`, in capitals, when the text stands for a value.
    pub fn placeholder(&self) -> Option<String> {
        placeholder(&self.words)
    }

    /// The placed text with these words.
    pub fn with(&self, words: impl Into<String>) -> Text {
        Text {
            text: words.into(),
            ..self.text.clone()
        }
    }
}

/// The name behind `>` in capitals, when the whole text stands for a value.
fn placeholder(words: &str) -> Option<String> {
    let name = words.trim().strip_prefix('>')?;
    let is_name = !name.is_empty() && !name.contains(char::is_whitespace);
    is_name.then(|| name.to_uppercase())
}

/// What a symbol or a sheet has drawn on it.
#[derive(Debug, Default)]
pub(super) struct Drawn {
    pub graphics: Vec<SchGraphic>,
    pub letterings: Vec<Lettering>,
}

/// Draws the elements of a symbol or of the plain part of a sheet.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pen<'a> {
    pub look: &'a Look,
    pub place: Place,
}

impl Pen<'_> {
    pub fn draw(self, elements: &[Node], notes: &mut Notes) -> Drawn {
        let mut drawn = Drawn::default();
        for node in elements {
            let graphic = match node.name.as_str() {
                "wire" => line(node),
                "circle" => circle(node),
                "rectangle" => rectangle(node),
                "polygon" => polygon(node),
                "text" => {
                    drawn.letterings.extend(self.lettering(node));
                    continue;
                }
                "frame" => {
                    self.frame(node, &mut drawn);
                    continue;
                }
                "dimension" | "spline" | "hole" => {
                    notes.add(
                        Diagnostic::info(
                            "eagle.sch.drawing-left-out",
                            "Dimensions, splines and holes on a sheet are not shown.",
                        ),
                        node.name.as_str(),
                    );
                    continue;
                }
                // Pins and descriptions are read elsewhere.
                _ => continue,
            };
            if self.look.show(node) {
                drawn.graphics.push(self.placed(graphic));
            }
        }
        drawn
    }

    fn placed(self, mut graphic: SchGraphic) -> SchGraphic {
        let Turn {
            degrees, mirror, ..
        } = self.place.turn;
        let to_sheet = |p| self.place.point(p);
        graphic.shape = graphic.shape.mapped(to_sheet, degrees, mirror);
        graphic
    }

    /// A text element. None when it is empty.
    fn lettering(self, node: &Node) -> Option<Lettering> {
        let lines = node.text.lines().map(str::trim_end);
        let words = lines.collect::<Vec<_>>().join("\n");
        if words.trim().is_empty() {
            return None;
        }
        let turn = self.place.turn.of_turned(Turn::of(node));
        let at = self.place.point(point(node, "x", "y"));
        let mut text = placed_text(node, self.look, at, turn);
        text.visible = self.look.show(node);
        Some(Lettering { words, text })
    }

    /// The border of a drawing with its zones: numbers from the left, letters from the top.
    fn frame(self, node: &Node, drawn: &mut Drawn) {
        if !self.look.show(node) {
            return;
        }
        let (a, b) = (point(node, "x1", "y1"), point(node, "x2", "y2"));
        let min = Point::new(a.x.min(b.x), a.y.min(b.y));
        let max = Point::new(a.x.max(b.x), a.y.max(b.y));
        let strip = mil(FRAME_STRIP);
        let inner = (
            min + Point::new(strip, strip),
            max - Point::new(strip, strip),
        );
        let mut line = |start, end| {
            let shape = Shape::Line { start, end };
            drawn.graphics.push(self.placed(outline(shape, 0)));
        };
        for (a, b) in sides(min, max) {
            line(a, b);
        }
        let shown = |side: &str| node.attr(side) != Some("no");
        let borders = ["border-bottom", "border-right", "border-top", "border-left"].map(shown);
        for ((a, b), _) in sides(inner.0, inner.1)
            .into_iter()
            .zip(borders)
            .filter(|(_, shown)| *shown)
        {
            line(a, b);
        }
        let zones = |name: &str| (number(node, name).unwrap_or(1.0) as i64).clamp(1, MOST_ZONES);
        let (columns, rows) = (zones("columns"), zones("rows"));
        let mut names = Vec::new();
        let [bottom, right, top, left] = borders;
        for i in 0..columns {
            let x = |part: i64, of: i64| min.x + (max.x - min.x) / of * part;
            for (_, y) in [(bottom, min.y), (top, inner.1.y)].iter().filter(|s| s.0) {
                if i > 0 {
                    line(
                        Point::new(x(i, columns), *y),
                        Point::new(x(i, columns), y + strip),
                    );
                }
                let middle = Point::new(x(2 * i + 1, 2 * columns), y + strip / 2);
                names.push(((i + 1).to_string(), middle));
            }
        }
        for i in 0..rows {
            let y = |part: i64, of: i64| max.y - (max.y - min.y) / of * part;
            for (_, x) in [(left, min.x), (right, inner.1.x)].iter().filter(|s| s.0) {
                if i > 0 {
                    line(
                        Point::new(*x, y(i, rows)),
                        Point::new(x + strip, y(i, rows)),
                    );
                }
                let middle = Point::new(x + strip / 2, y(2 * i + 1, 2 * rows));
                let name = ecad_model::schematic::unit_letters(i as u32 + 1);
                names.push((name, middle));
            }
        }
        for (words, at) in names {
            let mut text = Text::new(String::new(), self.place.point(at));
            let (angle, h, v) = self.place.turn.text(HAlign::Center, VAlign::Middle);
            text.rotation = angle;
            text.style.height = mil(ZONE_NAME);
            (text.style.h_align, text.style.v_align) = (h, v);
            drawn.letterings.push(Lettering { words, text });
        }
    }
}

/// The sides of a box: bottom, right, top, left.
fn sides(min: Point, max: Point) -> [(Point, Point); 4] {
    let (right, left) = (Point::new(max.x, min.y), Point::new(min.x, max.y));
    [(min, right), (right, max), (max, left), (left, min)]
}

/// The size, font and alignment of a text, a label or a shown attribute, at a place and turned by all that turns it.
pub(super) fn placed_text(node: &Node, look: &Look, at: Point, turn: Turn) -> Text {
    let (h, v) = alignment(node);
    let (rotation, h_align, v_align) = turn.text(h, v);
    let font = match node.attr("font") {
        _ if look.vector_font => None,
        Some("vector") => None,
        Some("fixed") => Some("Courier New".to_owned()),
        _ => Some("Arial".to_owned()),
    };
    // The line of vector text is this part of its height, in percent.
    let ratio = number(node, "ratio").unwrap_or(8.0).clamp(0.0, 31.0);
    let height = length(node, "size").max(0);
    let vector = font.is_none();
    Text {
        rotation,
        style: TextStyle {
            height,
            thickness: if vector {
                (height as f64 * ratio / 100.0) as Coord
            } else {
                0
            },
            font,
            h_align,
            v_align,
            ..TextStyle::default()
        },
        ..Text::new(String::new(), at)
    }
}

fn outline(shape: Shape, width: Coord) -> SchGraphic {
    SchGraphic {
        shape,
        stroke: Stroke {
            width,
            ..Stroke::default()
        },
        fill: Fill::None,
    }
}

fn filled(shape: Shape, width: Coord) -> SchGraphic {
    SchGraphic {
        fill: Fill::Outline,
        ..outline(shape, width)
    }
}

/// The stroke of a wire on a sheet or in a symbol.
pub(super) fn stroke(node: &Node) -> Stroke {
    Stroke {
        width: length(node, "width").max(0),
        dash: match node.attr("style") {
            Some("longdash" | "shortdash") => Dash::Dash,
            Some("dashdot") => Dash::DashDot,
            _ => Dash::Solid,
        },
        ..Stroke::default()
    }
}

/// A line, or an arc when the wire has a curve.
fn line(node: &Node) -> SchGraphic {
    let (start, end) = (point(node, "x1", "y1"), point(node, "x2", "y2"));
    let shape = match arc(start, end, number(node, "curve")) {
        Some((center, sweep)) => Shape::Arc {
            center,
            radius: center.distance(start).round() as Coord,
            start_angle: start.angle_from(center),
            sweep,
        },
        None => Shape::Line { start, end },
    };
    SchGraphic {
        stroke: stroke(node),
        ..outline(shape, 0)
    }
}

/// The centre and the sweep of a curved wire. `curve` is the angle of its arc, positive counter-clockwise.
fn arc(start: Point, end: Point, curve: Option<f64>) -> Option<(Point, f64)> {
    let sweep = curve?;
    if start == end || sweep.abs() < 0.01 || sweep.abs() > 359.99 {
        return None;
    }
    // From the middle of the chord the centre is this far to the left, in half chords.
    let aside = 1.0 / (sweep.to_radians() / 2.0).tan();
    let (dx, dy) = ((end.x - start.x) as f64, (end.y - start.y) as f64);
    let center = Point::from_f64(
        f64::midpoint(start.x as f64, end.x as f64) - dy * aside / 2.0,
        f64::midpoint(start.y as f64, end.y as f64) + dx * aside / 2.0,
    );
    Some((center, sweep))
}

fn circle(node: &Node) -> SchGraphic {
    let width = length(node, "width").max(0);
    let shape = Shape::Circle {
        center: point(node, "x", "y"),
        radius: length(node, "radius").abs(),
    };
    // A circle without a line is a disc.
    if width == 0 {
        filled(shape, NO_OUTLINE)
    } else {
        outline(shape, width)
    }
}

/// A filled rectangle, which `rot` turns about its centre.
fn rectangle(node: &Node) -> SchGraphic {
    let (a, b) = (point(node, "x1", "y1"), point(node, "x2", "y2"));
    let center = Point::new(a.x.midpoint(b.x), a.y.midpoint(b.y));
    let turn = Turn::of(node);
    let shape = Shape::Rect {
        min: Point::new(a.x.min(b.x), a.y.min(b.y)),
        max: Point::new(a.x.max(b.x), a.y.max(b.y)),
        corner_radius: 0,
    };
    let turned = |p: Point| p.rotated(center, turn.degrees);
    filled(shape.mapped(turned, turn.degrees, false), NO_OUTLINE)
}

fn polygon(node: &Node) -> SchGraphic {
    let vertices: Vec<(Point, Option<f64>)> = node
        .all("vertex")
        .map(|v| (point(v, "x", "y"), number(v, "curve")))
        .collect();
    let start = vertices.first().map(|v| v.0).unwrap_or_default();
    let nexts = vertices.iter().skip(1).map(|v| v.0).chain([start]);
    let segments = vertices.iter().zip(nexts).map(|(&(from, curve), to)| {
        arc(from, to, curve).map_or(PathSegment::Line { to }, |(center, sweep)| {
            PathSegment::Arc { center, to, sweep }
        })
    });
    let shape = Shape::Polygon(Polygon::simple(Contour {
        start,
        segments: segments.collect(),
    }));
    let width = length(node, "width").max(0);
    match node.attr("pour") {
        None | Some("solid") => filled(shape, width),
        Some(_) => outline(shape, width),
    }
}

/// How an attribute is shown beside its symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Display {
    Off,
    Value,
    Name,
    Both,
}

impl Display {
    /// What the element says. Attributes show their value unless it says otherwise.
    pub fn of(node: &Node) -> Self {
        match node.attr("display") {
            Some("off" | "no") => Self::Off,
            Some("name") => Self::Name,
            Some("both") => Self::Both,
            _ => Self::Value,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Coord, Point, arc, placeholder};

    #[test]
    fn a_curve_bends_to_the_right_of_a_left_turn() {
        // LG-ESCH-6.1
        let r: Coord = 1_000_000;
        // A quarter counter-clockwise about the origin.
        let (center, sweep) = arc(Point::new(r, 0), Point::new(0, r), Some(90.0)).unwrap();
        assert_eq!((center, sweep), (Point::ZERO, 90.0));
        // The same points the long way round, clockwise.
        let (center, _) = arc(Point::new(r, 0), Point::new(0, r), Some(-270.0)).unwrap();
        assert_eq!(center, Point::ZERO);
        assert_eq!(arc(Point::ZERO, Point::ZERO, Some(90.0)), None);
        assert_eq!(arc(Point::ZERO, Point::new(r, 0), Some(0.0)), None);
    }

    #[test]
    fn a_placeholder_is_a_whole_text() {
        // LG-ESCH-6.4
        assert_eq!(placeholder(">Name").as_deref(), Some("NAME"));
        assert_eq!(placeholder("> 5 V"), None);
        assert_eq!(placeholder(">"), None);
        assert_eq!(placeholder("NAME"), None);
    }
}
