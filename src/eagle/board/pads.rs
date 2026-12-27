//! Pads with holes, SMDs and vias.

use ecad_model::board::{Drill, Pad, PadCopper, PadKind, PadShape, Via, ViaMask, ViaProtection};
use ecad_model::geometry::{Coord, Point, Size};
use ecad_model::layer::{Layer, LayerSpan, Side};

use super::builder::{Builder, Owner};
use super::layers::Place;
use super::rules::Form;
use super::turn::Turn;
use super::values::{coordinate, length, number, point, yes};
use crate::eagle::tree::Node;

impl Builder<'_> {
    /// A pad with a hole.
    pub fn pad(&mut self, node: &Node, owner: &Owner) {
        let turn = Turn::of(node.attr("rot")).inside(owner.frame.turn);
        let hole = owner.frame.point(point(node, "x", "y"));
        let drill = length(node, "drill").unwrap_or_default().max(0);
        let [top, inside, bottom] = self.lands(node, drill);
        let offset = Point::new(-top.offset.x, 0);
        // The copper of the other layers is measured from that of the top.
        let moved = |land: PadCopper| PadCopper {
            offset: land.offset + offset,
            ..land
        };
        let mut layer_overrides = Vec::new();
        let inner = self.inner_copper();
        if inside != top {
            layer_overrides.extend(inner.map(|layer| (layer, moved(inside.clone()))));
        }
        if bottom != top {
            layer_overrides.push((Layer::BOTTOM_COPPER, moved(bottom)));
        }
        let stop = yes(node, "stop", true);
        self.board.pads.push(Pad {
            component: owner.component,
            number: node.attr("name").unwrap_or_default().to_owned(),
            kind: PadKind::ThroughHole,
            position: hole + turn.vector(top.offset),
            rotation: turn.on_its_side(),
            mask_margin: Some(self.rules.stop.of(top.size.width.min(top.size.height))),
            shape: top.shape,
            size: top.size,
            layer_overrides,
            copper: Some(LayerSpan::THROUGH),
            mask: [stop; 2],
            drill: Some(Drill {
                diameter: drill,
                offset,
                plated: true,
                ..Drill::default()
            }),
            net: owner.net,
            ..Pad::default()
        });
    }

    /// The copper of a pad on the top, inside and at the bottom. The rings of the rules are the least that it has, and
    /// inside it is always round.
    fn lands(&self, node: &Node, drill: Coord) -> [PadCopper; 3] {
        let own = Form::of(node.attr("shape"));
        let is_first = yes(node, "first", false);
        let least = length(node, "diameter").unwrap_or_default();
        let [top, inner, bottom] = &self.rules.pad_rings;
        let form = |is_top| self.rules.form(own, is_first, is_top);
        let outside = |ring: &super::rules::Share| least.max(drill + 2 * ring.of(drill));
        [
            self.rules.land(form(true), outside(top)),
            self.rules.land(Form::Round, drill + 2 * inner.of(drill)),
            self.rules.land(form(false), outside(bottom)),
        ]
    }

    fn inner_copper(&self) -> impl Iterator<Item = Layer> + use<> {
        let count = self.layers.copper().len().saturating_sub(2);
        (1..=u8::try_from(count).unwrap_or_default()).map(Layer::Copper)
    }

    /// A pad without a hole.
    pub fn smd(&mut self, node: &Node, owner: &Owner) {
        let Some(Place::Copper(layer)) = self.place(node, owner) else {
            return;
        };
        let turn = Turn::of(node.attr("rot")).inside(owner.frame.turn);
        let side_length = |name| length(node, name).unwrap_or_default().max(0);
        let size = Size::new(side_length("dx"), side_length("dy"));
        let shorter = size.width.min(size.height);
        let on = |side, wanted| layer.side() == Some(side) && wanted;
        let sides = |wanted: bool| [on(Side::Top, wanted), on(Side::Bottom, wanted)];
        self.board.pads.push(Pad {
            component: owner.component,
            number: node.attr("name").unwrap_or_default().to_owned(),
            kind: PadKind::Smd,
            position: owner.frame.point(point(node, "x", "y")),
            rotation: turn.on_its_side(),
            shape: self.smd_shape(node, size),
            size,
            copper: Some(LayerSpan {
                from: layer,
                to: layer,
            }),
            mask: sides(yes(node, "stop", true)),
            paste: sides(yes(node, "cream", true)),
            mask_margin: Some(self.rules.stop.of(shorter)),
            paste_margin: Some(-self.rules.cream.of(shorter)),
            net: owner.net,
            ..Pad::default()
        });
    }

    /// The roundness of an SMD is in percent: with 100 its shorter sides are half circles.
    fn smd_shape(&self, node: &Node, size: Size) -> PadShape {
        let shorter = size.width.min(size.height);
        let roundness = number(node, "roundness")
            .unwrap_or_default()
            .clamp(0.0, 100.0);
        let own = coordinate(shorter as f64 * roundness / 200.0);
        let corner_radius = own.max(self.rules.corner.of(shorter)).min(shorter / 2);
        if corner_radius == 0 {
            PadShape::Rect
        } else if corner_radius < shorter / 2 {
            PadShape::RoundRect { corner_radius }
        } else if size.width == size.height {
            PadShape::Circle
        } else {
            PadShape::Oval
        }
    }

    /// A via of a signal.
    pub fn via(&mut self, node: &Node, owner: &Owner) {
        let extent = node.attr("extent").and_then(|e| e.split_once('-'));
        let numbers =
            extent.and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?)));
        let (first, last) = numbers.unwrap_or((1, 16));
        let Some([from, to]) = self.layers.span(first, last) else {
            self.warn(
                "via-without-layers",
                "A via between layers that the board does not have was left out.",
                format!("{first}-{last}"),
            );
            return;
        };
        if matches!(node.attr("shape"), Some("square" | "octagon")) {
            self.inform(
                "via-shape",
                "Square and octagonal vias are shown round.",
                node.attr("shape").unwrap_or_default(),
            );
        }
        let drill = length(node, "drill").unwrap_or_default().max(0);
        let least = length(node, "diameter").unwrap_or_default();
        let [outer, inner] = self.rules.via_rings;
        let diameter = least.max(drill + 2 * outer.of(drill));
        let inside = drill + 2 * inner.of(drill);
        let span = LayerSpan { from, to };
        let layer_diameters = self
            .inner_copper()
            .filter(|layer| inside != diameter && span.contains(*layer))
            .map(|layer| (layer, inside))
            .collect();
        let is_open = drill > self.rules.covered_via || yes(node, "alwaysstop", false);
        let opening = ViaMask::Open {
            diameter: diameter + 2 * self.rules.stop.of(diameter),
        };
        self.board.vias.push(Via {
            position: owner.frame.point(point(node, "x", "y")),
            diameter,
            drill,
            span,
            net: owner.net,
            mask: [Layer::TOP_COPPER, Layer::BOTTOM_COPPER].map(|side| {
                if is_open && span.contains(side) {
                    opening
                } else {
                    ViaMask::Covered
                }
            }),
            layer_diameters,
            protection: ViaProtection::default(),
            component: owner.component,
            id: None,
        });
    }
}
