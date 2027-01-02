//! Parts: their decals, pads, copper and drawings.

use std::collections::BTreeMap;

use ecad_model::board::{
    Component, ComponentId, Graphic, KeepOut, NetId, PadCopper, PadShape, Zone,
};
use ecad_model::geometry::{Polygon, Shape, Size, Stroke};
use ecad_model::{Diagnostic, Layer, Point, Side};

use super::Builder;
use super::pads::{Frame, apply_mask, bare_pad, pad};
use super::shapes::{areas, closed, strokes};
use super::texts::Shown;
use crate::pads::layout::ascii::{Unit, measure};
use crate::pads::layout::model::{Decal, Layout, Part, PartType, Piece, PieceKind, Restrictions};

/// The nets of the pins, by part and pin.
pub(super) type PinNets<'a> = BTreeMap<(&'a str, &'a str), NetId>;

impl Builder {
    /// Adds a part with everything that its decal has.
    pub fn part(&mut self, part: &Part, layout: &Layout, pins: &PinNets<'_>) {
        let kind = layout.types.get(&part.kind);
        let name = decal_name(part, kind, layout);
        let decal = layout.decals.get(name);
        if decal.is_none() && part.at.is_some() {
            self.notes.add(
                Diagnostic::warning(
                    "pads.pcb.missing-decal",
                    "A part has no decal in the file, so it has no pads.",
                ),
                part.name.clone(),
            );
        }
        let frame = Frame {
            at: part.at.unwrap_or_default(),
            rotation: part.rotation,
            bottom: part.bottom,
        };
        let shown = Shown { part, decal, kind };
        let component = self.component(&shown, name, frame);
        if let Some(decal) = decal {
            self.decal(decal, kind, frame, component, |pin| {
                let net = |pin: &str| pins.get(&(part.name.as_str(), pin)).copied();
                // Other programs write one pad for several pins as a list.
                net(pin).or_else(|| {
                    let (first, rest) = pin.split_once(',')?;
                    net(first).or_else(|| rest.split(',').find_map(net))
                })
            });
        }
        self.labels(&shown, &part.labels, frame, component);
    }

    /// Adds the part itself, without its decal.
    pub fn component(&mut self, shown: &Shown<'_>, footprint: &str, frame: Frame) -> ComponentId {
        let part = shown.part;
        let mut properties = BTreeMap::new();
        for source in [shown.kind.map(|k| &k.attributes), Some(&part.attributes)] {
            properties.extend(
                source
                    .into_iter()
                    .flatten()
                    .map(|(k, v)| (k.clone(), v.clone())),
            );
        }
        properties.insert("Part Type".to_owned(), part.kind.clone());
        if let Some(reuse) = &part.reuse {
            properties.insert("Reuse".to_owned(), reuse.clone());
        }
        let value = ["Value", "VALUE", "value"]
            .iter()
            .find_map(|key| shown.attribute(key))
            .filter(|v| !v.is_empty());
        let height = shown.attribute("Geometry.Height");
        self.board.components.push(Component {
            designator: part.name.clone(),
            value: value.unwrap_or(&part.kind).to_owned(),
            footprint: footprint.to_owned(),
            position: frame.at,
            rotation: frame.part_rotation(),
            side: if frame.bottom {
                Side::Bottom
            } else {
                Side::Top
            },
            properties,
            height: height
                .and_then(|h| measure(h, Unit::MIL))
                .filter(|h| *h > 0),
            ..Component::default()
        });
        self.board.components.len() - 1
    }

    /// Adds the pads and drawings of a decal. `net` finds the net of a pin.
    pub fn decal(
        &mut self,
        decal: &Decal,
        kind: Option<&PartType>,
        frame: Frame,
        component: ComponentId,
        net: impl Fn(&str) -> Option<NetId>,
    ) {
        // The place of each terminal's pad in the board, to give it more copper below.
        let mut pads: Vec<Option<usize>> = Vec::with_capacity(decal.terminals.len());
        let names = kind
            .filter(|k| k.pins.len() == decal.terminals.len())
            .map(|k| k.pins.as_slice())
            .unwrap_or_default();
        for (index, terminal) in decal.terminals.iter().enumerate() {
            let own = decal.stacks.get(&(index + 1));
            let made = own.or_else(|| decal.stacks.get(&0)).and_then(|stack| {
                let mut pad = pad(stack, terminal.at, frame, &self.layers)?;
                apply_mask(&mut pad, stack, &self.layers, frame.bottom);
                Some(pad)
            });
            // The copper of a pin can be drawn instead of being in its stack.
            let made = made.or_else(|| {
                decal
                    .pieces
                    .iter()
                    .any(|p| p.kind == PieceKind::Copper && p.terminal == Some(index))
                    .then(|| bare_pad(terminal.at, frame))
            });
            let number = names.get(index).unwrap_or(&terminal.name);
            let Some(mut pad) = made else {
                pads.push(None);
                self.notes.add(
                    Diagnostic::warning(
                        "pads.pcb.pad-without-stack",
                        "A pin has neither copper nor a hole, so it was left out.",
                    ),
                    number.clone(),
                );
                continue;
            };
            pad.component = Some(component);
            pad.number = number.clone();
            pad.net = net(number);
            pad.function = kind.and_then(|k| k.functions.get(number)).cloned();
            pads.push(Some(self.board.pads.len()));
            self.board.pads.push(pad);
        }
        self.decal_drawings(&decal.pieces, frame, component, &pads);
        for text in &decal.texts {
            self.decal_text(text, frame, component);
        }
    }

    fn decal_drawings(
        &mut self,
        pieces: &[Piece],
        frame: Frame,
        component: ComponentId,
        pads: &[Option<usize>],
    ) {
        for piece in pieces {
            match piece.kind {
                PieceKind::Line => {
                    let layer = self.layers.of_part(piece.level, frame.bottom);
                    let graphics = strokes(&piece.path).into_iter().map(|shape| Graphic {
                        component: Some(component),
                        ..Graphic::new(layer, on_board(&shape, frame), stroke(piece))
                    });
                    self.board.graphics.extend(graphics);
                }
                PieceKind::CopperLine => self.copper_line(piece, frame, component, pads),
                PieceKind::Keepout => self.decal_keepout(piece, frame, component),
                PieceKind::BoardCut
                | PieceKind::Copper
                | PieceKind::CopperCut
                | PieceKind::GroupStart
                | PieceKind::GroupEnd => {}
            }
        }
        let (areas, free) = areas(pieces);
        for area in areas {
            let polygon = Polygon {
                outline: frame.contour(&closed(&area.piece.path.contour)),
                holes: area.holes.iter().map(|h| frame.contour(h)).collect(),
            };
            let pad = area
                .piece
                .terminal
                .and_then(|t| pads.get(t).copied().flatten());
            for layer in self.layers.copper_of_part(area.piece.level, frame.bottom) {
                self.decal_copper(polygon.clone(), area.piece, layer, component, pad);
            }
        }
        for _ in free {
            self.notes.add(
                Diagnostic::warning(
                    "pads.pcb.decal-cutout",
                    "A cut-out for poured copper in a decal was left out.",
                ),
                "",
            );
        }
    }

    /// Copper of a decal: it becomes part of its pad on the layers of the pad, or a drawing with the net of the pad.
    fn decal_copper(
        &mut self,
        polygon: Polygon,
        piece: &Piece,
        layer: Layer,
        component: ComponentId,
        pad: Option<usize>,
    ) {
        let net = pad.and_then(|p| self.board.pads.get(p)).and_then(|p| p.net);
        if let Some(pad) = pad.and_then(|p| self.board.pads.get_mut(p))
            && let Some(copper) = pad.copper_on(layer)
        {
            let into = |p: Point| (p - pad.position).rotated(Point::ZERO, -pad.rotation);
            // A pad whose stack has no land here was closed until now.
            if copper.size == Size::default() {
                for (side, outer) in [Layer::TOP_COPPER, Layer::BOTTOM_COPPER].iter().enumerate() {
                    if *outer == layer {
                        pad.mask[side] = true;
                        pad.paste[side] = pad.drill.is_none();
                    }
                }
            }
            let mut polygons = copper.polygons();
            polygons.push(Polygon {
                outline: polygon.outline.mapped(into, false),
                holes: polygon
                    .holes
                    .iter()
                    .map(|h| h.mapped(into, false))
                    .collect(),
            });
            let joined = joined(polygons, copper.size);
            if pad.copper.is_some_and(|s| s.from == s.to) {
                pad.shape = joined.shape;
                pad.size = joined.size;
            } else {
                pad.layer_overrides.retain(|(l, _)| *l != layer);
                pad.layer_overrides.push((layer, joined));
            }
            return;
        }
        self.board.graphics.push(Graphic {
            filled: true,
            component: Some(component),
            net: net.filter(|_| layer.is_copper()),
            ..Graphic::new(layer, Shape::Polygon(polygon), stroke(piece))
        });
    }

    fn copper_line(
        &mut self,
        piece: &Piece,
        frame: Frame,
        component: ComponentId,
        pads: &[Option<usize>],
    ) {
        let pad = piece.terminal.and_then(|t| pads.get(t).copied().flatten());
        let net = pad.and_then(|p| self.board.pads.get(p)).and_then(|p| p.net);
        for layer in self.layers.copper_of_part(piece.level, frame.bottom) {
            let graphics = strokes(&piece.path).into_iter().map(|shape| Graphic {
                component: Some(component),
                net: net.filter(|_| layer.is_copper()),
                ..Graphic::new(layer, on_board(&shape, frame), stroke(piece))
            });
            self.board.graphics.extend(graphics);
        }
    }

    fn decal_keepout(&mut self, piece: &Piece, frame: Frame, component: ComponentId) {
        let layers = match piece.level {
            0 => vec![Layer::KeepOut],
            level => self.layers.copper_of_part(level, frame.bottom),
        };
        let outline = frame.contour(&closed(&piece.path.contour));
        for layer in layers {
            self.keepout(
                layer,
                outline.clone(),
                piece.restrictions,
                Some(component),
                None,
            );
        }
    }

    /// Adds an area that keeps something out.
    pub fn keepout(
        &mut self,
        layer: Layer,
        outline: ecad_model::geometry::Contour,
        what: Restrictions,
        component: Option<ComponentId>,
        name: Option<String>,
    ) {
        if what.height || what.other {
            self.notes.add(
                Diagnostic::info(
                    "pads.pcb.keepout-kind",
                    "A keep-out also limits heights, test points or accordions, which is not shown.",
                ),
                name.clone().unwrap_or_default(),
            );
        }
        self.board.zones.push(Zone {
            keepout: Some(KeepOut {
                tracks: what.tracks,
                vias: what.vias,
                pads: false,
                pours: what.pours || what.tracks,
                footprints: what.parts,
            }),
            component,
            name,
            ..Zone::new(layer, outline)
        });
    }
}

/// The pen of a piece.
pub(super) fn stroke(piece: &Piece) -> Stroke {
    Stroke {
        width: piece.width,
        dash: piece.dash,
        ..Stroke::default()
    }
}

/// A shape of a decal on the board.
fn on_board(shape: &Shape, frame: Frame) -> Shape {
    let turn = if frame.bottom {
        180.0 - frame.rotation
    } else {
        frame.rotation
    };
    shape.mapped(|p| frame.point(p), turn, frame.bottom)
}

/// Polygons as the copper of a pad, with the size of the box around them.
fn joined(polygons: Vec<Polygon>, least: Size) -> PadCopper {
    let mut bounds = ecad_model::geometry::BBox::EMPTY;
    for polygon in &polygons {
        bounds.union(&polygon.outline.bbox());
    }
    let reach = |low: i64, high: i64| low.abs().max(high.abs()).saturating_mul(2);
    PadCopper {
        size: Size {
            width: reach(bounds.min.x, bounds.max.x).max(least.width),
            height: reach(bounds.min.y, bounds.max.y).max(least.height),
        },
        shape: PadShape::Custom { polygons },
        offset: Point::ZERO,
    }
}

/// The name of the decal that a part has.
fn decal_name<'a>(part: &'a Part, kind: Option<&'a PartType>, layout: &Layout) -> &'a str {
    let decals = kind.map(|k| k.decals.as_slice()).unwrap_or_default();
    let numbered = decals.get(part.alternate).or_else(|| decals.first());
    let own = part.decal.as_ref();
    // A part whose pads were changed names its own copy of the type, not a decal.
    let own = own.filter(|name| numbered.is_none() || layout.decals.contains_key(*name));
    own.or(numbered).unwrap_or(&part.kind)
}
