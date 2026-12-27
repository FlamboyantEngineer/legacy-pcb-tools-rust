//! The values in the attributes of EAGLE's elements: lengths, rotations, alignments and marked-up names.

use ecad_model::Point;
use ecad_model::geometry::{Coord, HAlign, VAlign, mm, normalize_degrees};

use crate::eagle::tree::Node;

/// Farther out than any drawing, in millimetres. Damaged coordinates stop here, so that sums of them fit.
const FARTHEST: f64 = 1.0e6;

/// A number, when the attribute is there and holds one.
pub(super) fn number(node: &Node, name: &str) -> Option<f64> {
    let value: f64 = node.attr(name)?.trim().parse().ok()?;
    value.is_finite().then_some(value)
}

/// A length, which every EAGLE file gives in millimetres. Zero when it is missing or no number.
pub(super) fn length(node: &Node, name: &str) -> Coord {
    let value = number(node, name).unwrap_or_default();
    mm(value.clamp(-FARTHEST, FARTHEST))
}

/// The point in two attributes such as `x` and `y`.
pub(super) fn point(node: &Node, x: &str, y: &str) -> Point {
    Point::new(length(node, x), length(node, y))
}

/// Whether an attribute says `yes`.
pub(super) fn is_yes(node: &Node, name: &str) -> bool {
    node.attr(name) == Some("yes")
}

/// A rotation such as `R90`, `MR180` or `SR0`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct Turn {
    /// Mirrored about the Y axis after it is turned.
    pub mirror: bool,
    /// Degrees counter-clockwise.
    pub degrees: f64,
    /// Text keeps this angle even when it is upside down.
    pub spin: bool,
}

impl Turn {
    /// The rotation in the attribute `rot`.
    pub fn of(node: &Node) -> Self {
        node.attr("rot").map_or_else(Self::default, Self::parse)
    }

    fn parse(text: &str) -> Self {
        let (flags, degrees) = text.split_once('R').unwrap_or_default();
        let degrees = degrees.trim().parse().unwrap_or_default();
        Self {
            mirror: flags.contains('M'),
            degrees: normalize_degrees(degrees),
            spin: flags.contains('S'),
        }
    }

    /// This rotation of something that is already turned by `inner`.
    pub fn of_turned(self, inner: Self) -> Self {
        // Turning something that was mirrored is mirroring something that was turned the other way.
        let outside = if inner.mirror {
            -self.degrees
        } else {
            self.degrees
        };
        Self {
            mirror: self.mirror != inner.mirror,
            degrees: normalize_degrees(inner.degrees + outside),
            spin: self.spin || inner.spin,
        }
    }

    /// The direction that a direction of the unturned drawing gets.
    pub fn direction(self, degrees: f64) -> f64 {
        let turned = degrees + self.degrees;
        normalize_degrees(if self.mirror { 180.0 - turned } else { turned })
    }

    /// A point of the unturned drawing about the origin.
    pub fn point(self, p: Point) -> Point {
        let p = p.rotated(Point::ZERO, self.degrees);
        Point::new(if self.mirror { -p.x } else { p.x }, p.y)
    }

    /// The angle and the alignment that text is drawn with. EAGLE turns text that would be upside down by half a turn,
    /// and never writes it in mirror image on a sheet, both within the same box.
    pub fn text(self, h: HAlign, v: VAlign) -> (f64, HAlign, VAlign) {
        let run = self.direction(0.0);
        let back = if self.spin {
            self.mirror
        } else {
            run > 90.001 && run < 270.001
        };
        let h = match h {
            HAlign::Left if back => HAlign::Right,
            HAlign::Right if back => HAlign::Left,
            same => same,
        };
        // In a mirror image the top is on the other side of the direction that the text runs in.
        let v = match v {
            VAlign::Top if back != self.mirror => VAlign::Bottom,
            VAlign::Bottom if back != self.mirror => VAlign::Top,
            same => same,
        };
        let degrees = if back { run - 180.0 } else { run };
        (degrees, h, v)
    }
}

/// Where a drawing goes: turned about its origin, which then moves to a point.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct Place {
    pub at: Point,
    pub turn: Turn,
}

impl Place {
    /// The placement in the attributes `x`, `y` and `rot`.
    pub fn of(node: &Node) -> Self {
        Self {
            at: point(node, "x", "y"),
            turn: Turn::of(node),
        }
    }

    pub fn point(self, p: Point) -> Point {
        self.at + self.turn.point(p)
    }
}

/// The alignment in the attribute `align`.
pub(super) fn alignment(node: &Node) -> (HAlign, VAlign) {
    let align = node.attr("align").unwrap_or("bottom-left");
    let h = if align.ends_with("left") {
        HAlign::Left
    } else if align.ends_with("right") {
        HAlign::Right
    } else {
        HAlign::Center
    };
    let v = if align.starts_with("top") {
        VAlign::Top
    } else if align.starts_with("bottom") {
        VAlign::Bottom
    } else {
        VAlign::Middle
    };
    (h, v)
}

/// The text with its overlines as `~{...}`. EAGLE writes `!` where one begins and ends, and `\` before a character that
/// is meant as it is.
pub(super) fn overlined(text: &str) -> String {
    if !text.contains(['!', '\\']) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 4);
    let mut open = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.extend(chars.next()),
            '!' if open => {
                out.push('}');
                open = false;
            }
            '!' if chars
                .peek()
                .is_some_and(|next| !" \n)]}'\"".contains(*next)) =>
            {
                out.push_str("~{");
                open = true;
            }
            _ => {
                // The overline of one name of a list ends with that name.
                if open && matches!(c, ',' | '\n') {
                    out.push('}');
                    open = false;
                }
                out.push(c);
            }
        }
    }
    if open {
        out.push('}');
    }
    out
}

/// The name of a pin without the tag behind `@`, which only keeps pins of one name apart.
pub(super) fn untagged(name: &str) -> &str {
    match name.split_once('@') {
        Some((name, _)) if !name.is_empty() => name,
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::{HAlign, Point, Turn, VAlign, overlined, untagged};

    #[test]
    fn a_rotation_turns_before_it_mirrors() {
        // LG-ESCH-3.2
        let turned = |rot: &str| Turn::parse(rot).point(Point::new(3, 1));
        assert_eq!(turned("R90"), Point::new(-1, 3));
        assert_eq!(turned("MR0"), Point::new(-3, 1));
        assert_eq!(turned("MR90"), Point::new(1, 3));
        assert_eq!(turned("R-90"), Point::new(1, -3));
        assert_eq!(Turn::parse("MR90").direction(0.0), 90.0);
        for (outer, inner) in [("MR90", "R90"), ("R90", "MR0"), ("MR270", "MR90")] {
            let (outer, inner) = (Turn::parse(outer), Turn::parse(inner));
            let at_once = outer.of_turned(inner).point(Point::new(3, 1));
            assert_eq!(at_once, outer.point(inner.point(Point::new(3, 1))));
        }
        assert_eq!(Turn::parse("nonsense"), Turn::default());
    }

    #[test]
    fn text_stays_readable() {
        // LG-ESCH-6.3
        let text = |rot: &str| Turn::parse(rot).text(HAlign::Left, VAlign::Bottom);
        assert_eq!(text("R90"), (90.0, HAlign::Left, VAlign::Bottom));
        assert_eq!(text("R180"), (0.0, HAlign::Right, VAlign::Top));
        assert_eq!(text("R270"), (90.0, HAlign::Right, VAlign::Top));
        assert_eq!(text("MR0"), (0.0, HAlign::Right, VAlign::Bottom));
        assert_eq!(text("MR180"), (0.0, HAlign::Left, VAlign::Top));
        assert_eq!(text("MR90"), (90.0, HAlign::Left, VAlign::Top));
        assert_eq!(text("SR180"), (180.0, HAlign::Left, VAlign::Bottom));
    }

    #[test]
    fn overlines_and_tags_are_no_part_of_a_name() {
        // LG-ESCH-4.6
        assert_eq!(overlined("!RESET"), "~{RESET}");
        assert_eq!(overlined("R/!W!"), "R/~{W}");
        assert_eq!(overlined("!A,B"), "~{A},B");
        assert_eq!(overlined("Hello! You"), "Hello! You");
        assert_eq!(overlined("A\\!B"), "A!B");
        assert_eq!(untagged("GND@3"), "GND");
        assert_eq!(untagged("@"), "@");
    }
}
