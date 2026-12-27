//! The design rules that the size of pads, vias, mask openings and stencil openings follows from.

use std::collections::HashMap;

use ecad_model::board::{PadCopper, PadShape};
use ecad_model::geometry::{Coord, Point, Size};

use super::values::{coordinate, length_of};
use crate::eagle::tree::Node;

/// The side of a regular octagon takes this much of its width away at each corner.
const OCTAGON_CUT: f64 = 1.0 - std::f64::consts::FRAC_1_SQRT_2;

/// A length that is a part of another one, inside limits.
#[derive(Debug, Clone, Copy)]
pub(super) struct Share {
    ratio: f64,
    least: Coord,
    most: Coord,
}

impl Share {
    pub fn of(&self, base: Coord) -> Coord {
        let length = coordinate(base as f64 * self.ratio);
        length.min(self.most.max(self.least)).max(self.least)
    }
}

/// The shape of a pad with a hole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Form {
    Square,
    Round,
    Octagon,
    Long,
    Offset,
}

impl Form {
    pub fn of(name: Option<&str>) -> Self {
        match name {
            Some("square") => Self::Square,
            Some("octagon") => Self::Octagon,
            Some("long") => Self::Long,
            Some("offset") => Self::Offset,
            _ => Self::Round,
        }
    }

    /// The shape that a rule names by number. -1 leaves the pads as they are in their library.
    fn of_rule(number: f64) -> Option<Self> {
        match number as i32 {
            0 => Some(Self::Square),
            1 => Some(Self::Round),
            2 => Some(Self::Octagon),
            _ => None,
        }
    }
}

/// The rules. What a file does not say is as in the rules that EAGLE starts with.
#[derive(Debug)]
pub(super) struct Rules {
    /// The rings around the holes of pads on the top, inside and at the bottom.
    pub pad_rings: [Share; 3],
    /// The rings around the holes of vias outside and inside.
    pub via_rings: [Share; 2],
    /// How much larger the openings of the solder mask are than the pads.
    pub stop: Share,
    /// How much smaller the openings of the stencil are.
    pub cream: Share,
    /// The radius of the corners of SMDs.
    pub corner: Share,
    /// Vias with a hole up to this one are covered by the mask.
    pub covered_via: Coord,
    /// The gap around a pad inside a pour of its net.
    pub thermal_gap: Coord,
    /// The rule `layerSetup`.
    pub setup: String,
    /// The thicknesses of the 16 copper layers, and of what is below each.
    pub copper: Vec<Coord>,
    pub isolate: Vec<Coord>,
    /// The shapes of pads on the top and at the bottom, and of those marked as the first of a part.
    forms: [Option<Form>; 3],
    /// How much longer than wide long pads and pads with an offset are, and how far the latter move, in percent.
    elongation: [f64; 2],
}

impl Rules {
    pub fn new(rules: Option<&Node>) -> Self {
        let params = rules.into_iter().flat_map(|r| r.all("param"));
        let values: HashMap<_, _> = params
            .filter_map(|p| Some((p.attr("name")?, p.attr("value")?)))
            .collect();
        let text = |name: &str| values.get(name).copied().unwrap_or_default();
        let number = |name: &str, usual: f64| {
            let value = text(name).trim().parse().ok();
            value.filter(|v: &f64| v.is_finite()).unwrap_or(usual)
        };
        let length = |name: &str, usual: Coord| length_of(text(name)).unwrap_or(usual);
        let share = |ratio: (&str, f64), least: (&str, Coord), most: (&str, Coord)| Share {
            ratio: number(ratio.0, ratio.1),
            least: length(least.0, least.1),
            most: length(most.0, most.1),
        };
        let lengths = |name: &str| {
            text(name)
                .split_whitespace()
                .filter_map(length_of)
                .collect()
        };
        let pad_ring = |ratio, least, most| share((ratio, 0.25), (least, 254_000), (most, 508_000));
        let via_ring = |ratio, least, most| share((ratio, 0.25), (least, 203_200), (most, 508_000));
        let corner = share(
            ("srRoundness", 0.0),
            ("srMinRoundness", 0),
            ("srMaxRoundness", 0),
        );
        Self {
            pad_rings: [
                pad_ring("rvPadTop", "rlMinPadTop", "rlMaxPadTop"),
                pad_ring("rvPadInner", "rlMinPadInner", "rlMaxPadInner"),
                pad_ring("rvPadBottom", "rlMinPadBottom", "rlMaxPadBottom"),
            ],
            via_rings: [
                via_ring("rvViaOuter", "rlMinViaOuter", "rlMaxViaOuter"),
                via_ring("rvViaInner", "rlMinViaInner", "rlMaxViaInner"),
            ],
            stop: share(
                ("mvStopFrame", 1.0),
                ("mlMinStopFrame", 101_600),
                ("mlMaxStopFrame", 101_600),
            ),
            cream: share(
                ("mvCreamFrame", 0.0),
                ("mlMinCreamFrame", 0),
                ("mlMaxCreamFrame", 0),
            ),
            corner: Share {
                // The roundness counts for the diameter of the corner.
                ratio: corner.ratio / 2.0,
                ..corner
            },
            covered_via: length("mlViaStopLimit", 0),
            thermal_gap: length("slThermalIsolate", 254_000),
            setup: text("layerSetup").to_owned(),
            copper: lengths("mtCopper"),
            isolate: lengths("mtIsolate"),
            forms: ["psTop", "psBottom", "psFirst"].map(|n| Form::of_rule(number(n, -1.0))),
            elongation: ["psElongationLong", "psElongationOffset"].map(|n| number(n, 100.0)),
        }
    }

    /// The shape that a pad has on a side: that of its library, unless a rule says another one. Long pads and pads with
    /// an offset keep theirs, except when they are marked as the first one.
    pub fn form(&self, own: Form, is_first: bool, is_top: bool) -> Form {
        let [top, bottom, first] = self.forms;
        let is_long = matches!(own, Form::Long | Form::Offset);
        let of_side = if is_top { top } else { bottom };
        first
            .filter(|_| is_first)
            .or(of_side.filter(|_| !is_long))
            .unwrap_or(own)
    }

    /// The copper of a pad with a width across its hole. The offset is from the hole.
    pub fn land(&self, form: Form, width: Coord) -> PadCopper {
        let share = |percent: f64, of: Coord| coordinate(of as f64 * percent.max(0.0) / 100.0);
        let [long, offset] = self.elongation;
        let square = |shape| PadCopper {
            shape,
            size: Size::new(width, width),
            offset: Point::ZERO,
        };
        let more = share(long, width);
        let stretched = |shift| PadCopper {
            shape: PadShape::Oval,
            size: Size::new(width + more, width),
            offset: Point::new(shift, 0),
        };
        match form {
            Form::Square => square(PadShape::Rect),
            Form::Round => square(PadShape::Circle),
            Form::Octagon => square(PadShape::Chamfered {
                chamfer: coordinate(width as f64 * OCTAGON_CUT),
                corners: [true; 4],
                corner_radius: 0,
            }),
            Form::Long => stretched(0),
            Form::Offset => stretched(share(offset, more / 2)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Form, Node, Rules};
    use ecad_model::board::PadShape;

    fn rules(params: &[(&str, &str)]) -> Rules {
        let param = |(name, value): &(&str, &str)| {
            Node::new("param").with("name", name).with("value", value)
        };
        Rules::new(Some(
            &Node::new("designrules").with_children(params.iter().map(param)),
        ))
    }

    #[test]
    fn a_ring_stays_inside_its_limits() {
        // LG-EPCB-4.1
        let ring = Rules::new(None).pad_rings[0];
        assert_eq!(ring.of(400_000), 254_000);
        assert_eq!(ring.of(1_200_000), 300_000);
        assert_eq!(ring.of(9_000_000), 508_000);
    }

    #[test]
    fn rules_change_the_shape_of_pads() {
        // LG-EPCB-4.2
        let rules = rules(&[("psTop", "2"), ("psFirst", "0")]);
        assert_eq!(rules.form(Form::Round, false, true), Form::Octagon);
        assert_eq!(rules.form(Form::Round, false, false), Form::Round);
        assert_eq!(rules.form(Form::Round, true, false), Form::Square);
        assert_eq!(rules.form(Form::Long, false, true), Form::Long);
    }

    #[test]
    fn long_pads_have_the_elongation_of_the_rules() {
        // LG-EPCB-4.3
        let rules = rules(&[("psElongationLong", "50"), ("psElongationOffset", "100")]);
        let long = rules.land(Form::Long, 1_000_000);
        assert_eq!((long.size.width, long.offset.x), (1_500_000, 0));
        assert_eq!(long.shape, PadShape::Oval);
        assert_eq!(rules.land(Form::Offset, 1_000_000).offset.x, 250_000);
    }
}
