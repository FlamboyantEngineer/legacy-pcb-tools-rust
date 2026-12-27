//! Reads the values of attributes.

use ecad_model::geometry::{Coord, Point};

use crate::eagle::tree::Node;

/// Nothing is farther from the origin than this. The drawing area of EAGLE has 1.6 m to each side, and a limit keeps
/// what is computed from damaged numbers in range.
const FARTHEST: f64 = 10_000_000_000.0;

/// Nanometres in the units that a value can name. One without a unit is in millimetres.
const UNITS: [(&str, f64); 5] = [
    ("mil", 25_400.0),
    ("mic", 1_000.0),
    ("inch", 25_400_000.0),
    ("mm", 1_000_000.0),
    ("", 1_000_000.0),
];

/// Nanometres as a coordinate, inside the limits.
pub(super) fn coordinate(nanometres: f64) -> Coord {
    if nanometres.is_nan() {
        return 0;
    }
    nanometres.clamp(-FARTHEST, FARTHEST).round() as Coord
}

/// A length such as `0.254`, `10mil` or `0.35mm`.
pub(super) fn length_of(text: &str) -> Option<Coord> {
    let text = text.trim();
    let (number, scale) = UNITS
        .iter()
        .find_map(|(unit, scale)| Some((text.strip_suffix(unit)?, scale)))?;
    let number: f64 = number.trim().parse().ok()?;
    number.is_finite().then(|| coordinate(number * scale))
}

pub(super) fn length(node: &Node, name: &str) -> Option<Coord> {
    node.attr(name).and_then(length_of)
}

/// A finite number.
pub(super) fn number(node: &Node, name: &str) -> Option<f64> {
    let value: f64 = node.attr(name)?.trim().parse().ok()?;
    value.is_finite().then_some(value)
}

/// The number of the layer of a drawing.
pub(super) fn layer(node: &Node) -> u8 {
    let value = node.attr("layer").and_then(|l| l.trim().parse().ok());
    value.unwrap_or_default()
}

/// A point from two attributes, such as `x1` and `y1`.
pub(super) fn point(node: &Node, x: &str, y: &str) -> Point {
    let of = |name| length(node, name).unwrap_or_default();
    Point::new(of(x), of(y))
}

/// An attribute that is `yes` or `no`, with the value of a missing one.
pub(super) fn yes(node: &Node, name: &str, usual: bool) -> bool {
    match node.attr(name) {
        Some("yes") => true,
        Some("no") => false,
        _ => usual,
    }
}

#[cfg(test)]
mod tests {
    use super::length_of;

    #[test]
    fn a_length_has_a_unit_or_is_in_millimetres() {
        // LG-EPCB-1.1
        assert_eq!(length_of("1.27"), Some(1_270_000));
        assert_eq!(length_of("10mil"), Some(254_000));
        assert_eq!(length_of("0.5inch"), Some(12_700_000));
        assert_eq!(length_of("35mic"), Some(35_000));
        assert_eq!(length_of("1e300"), Some(10_000_000_000));
        assert_eq!(length_of("NaN"), None);
        assert_eq!(length_of("wide"), None);
    }
}
