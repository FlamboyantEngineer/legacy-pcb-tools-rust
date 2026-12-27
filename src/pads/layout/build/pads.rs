//! Pads and vias from their stacks.

use ecad_model::board::{Drill, Pad, PadCopper, PadKind, PadShape, ViaMask};
use ecad_model::geometry::normalize_degrees;
use ecad_model::geometry::{Contour, Polygon, Size};
use ecad_model::layer::LayerSpan;
use ecad_model::{Coord, Layer, Point};

use super::layers::Layers;
use crate::pads::layout::model::{Finger, Form, Land, Stack};

/// Where a decal is on the board.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Frame {
    pub at: Point,
    pub rotation: f64,
    pub bottom: bool,
}

impl Frame {
    /// A point of the decal on the board. A part on the bottom is turned as if it were on the top, then mirrored.
    pub fn point(&self, p: Point) -> Point {
        let turned = p.rotated(Point::ZERO, self.rotation);
        let x = if self.bottom { -turned.x } else { turned.x };
        self.at + Point::new(x, turned.y)
    }

    /// The direction of an axis of the decal on the board.
    pub fn angle(&self, degrees: f64) -> f64 {
        let turned = self.rotation + degrees;
        let turned = if self.bottom { 180.0 - turned } else { turned };
        normalize_degrees(turned)
    }

    /// The rotation of the part in the model, where a part on the bottom is turned over its X axis.
    pub fn part_rotation(&self) -> f64 {
        self.angle(0.0)
    }

    pub fn contour(&self, contour: &Contour) -> Contour {
        contour.mapped(|p| self.point(p), self.bottom)
    }
}

/// The land that a stack has on a copper layer.
///
/// `named` is the number of the layer in the stack, `level` the level that counts when no row names the layer.
pub(super) fn land_on(stack: &Stack, named: i32, level: i32) -> Option<&Land> {
    let at = |level: i32| stack.lands.iter().find(|l| l.level == level);
    at(named).or_else(|| at(level)).filter(|l| l.size > 0)
}

/// Makes a pad from its stack. `None` when the stack has neither copper nor a hole.
pub(super) fn pad(stack: &Stack, at: Point, frame: Frame, layers: &Layers) -> Option<Pad> {
    let count = layers.copper_count();
    let lands: Vec<(Layer, Option<&Land>)> = layers
        .all_copper()
        .map(|(number, layer)| {
            let level = Layers::level_of(number, (1, count), frame.bottom);
            let named = layers.mirrored(number, frame.bottom);
            (layer, land_on(stack, named, level))
        })
        .collect();
    let near = if frame.bottom {
        lands.last()
    } else {
        lands.first()
    };
    let base = near
        .and_then(|(_, land)| *land)
        .or_else(|| lands.iter().find_map(|(_, land)| *land));
    let drill = stack.drill;
    if base.is_none() && drill.is_none() {
        return None;
    }
    let turn = base.map_or(0.0, |l| finger(l).rotation);
    let rotation = frame.angle(turn);
    let center = at + base.map_or(Point::ZERO, offset);
    let origin = frame.point(at);
    let position = frame.point(center);
    let in_pad = |p: Point| (frame.point(p) - position).rotated(Point::ZERO, -rotation);
    let place = Place {
        at,
        rotation,
        frame,
        position,
    };
    let copper = base.map_or_else(no_copper, |l| place.copper(l));
    let with: Vec<Layer> = lands
        .iter()
        .filter(|(_, land)| land.is_some())
        .map(|(layer, _)| *layer)
        .collect();
    let span = match (with.first(), with.last()) {
        _ if drill.is_some() => Some(LayerSpan::THROUGH),
        (Some(&from), Some(&to)) => Some(LayerSpan { from, to }),
        _ => None,
    };
    let overrides = lands
        .iter()
        .filter(|(layer, _)| span.is_some_and(|s| s.contains(*layer)))
        .filter_map(|(layer, land)| {
            let own = land.map_or_else(no_copper, |l| place.copper(l));
            (own != copper).then_some((*layer, own))
        });
    let kind = match drill {
        None => PadKind::Smd,
        Some(hole) if hole.plated => PadKind::ThroughHole,
        Some(_) => PadKind::NonPlated,
    };
    let sides = [
        with.contains(&Layer::TOP_COPPER),
        with.contains(&Layer::BOTTOM_COPPER),
    ];
    Some(Pad {
        kind,
        position,
        rotation,
        shape: copper.shape.clone(),
        size: copper.size,
        layer_overrides: overrides.collect(),
        copper: span,
        mask: sides,
        paste: if drill.is_none() {
            sides
        } else {
            [false, false]
        },
        drill: drill.map(|hole| {
            let slot = hole.slot;
            let place = slot.map_or(at, |s| at + along(s));
            Drill {
                diameter: hole.diameter,
                slot_length: slot.map(|s| s.length),
                slot_rotation: slot.map_or(0.0, |s| {
                    normalize_degrees(frame.angle(s.rotation) - rotation)
                }),
                offset: if slot.is_none() && position == origin {
                    Point::ZERO
                } else {
                    in_pad(place)
                },
                plated: hole.plated,
            }
        }),
        ..Pad::default()
    })
}

/// A pad on the side of its part whose copper is not known yet.
pub(super) fn bare_pad(at: Point, frame: Frame) -> Pad {
    let layer = if frame.bottom {
        Layer::BOTTOM_COPPER
    } else {
        Layer::TOP_COPPER
    };
    Pad {
        kind: PadKind::Smd,
        position: frame.point(at),
        rotation: frame.angle(0.0),
        shape: PadShape::Circle,
        size: Size::default(),
        copper: Some(LayerSpan {
            from: layer,
            to: layer,
        }),
        ..Pad::default()
    }
}

/// A layer that the pad goes through without a land.
fn no_copper() -> PadCopper {
    PadCopper {
        shape: PadShape::Circle,
        size: Size::default(),
        offset: Point::ZERO,
    }
}

/// Where a pad is, to bring other lands into its frame.
struct Place {
    at: Point,
    rotation: f64,
    frame: Frame,
    position: Point,
}

impl Place {
    /// The copper of a land in the frame of the pad.
    fn copper(&self, land: &Land) -> PadCopper {
        let own = finger(land);
        let angle = self.frame.angle(own.rotation) - self.rotation;
        let angle = normalize_degrees(angle);
        let center = self.frame.point(self.at + offset(land)) - self.position;
        let copper = PadCopper {
            shape: shape(land),
            size: size(land),
            offset: center.rotated(Point::ZERO, -self.rotation),
        };
        let off = angle.rem_euclid(180.0);
        if copper.shape == PadShape::Circle || off.min(180.0 - off) < 0.01 {
            return copper;
        }
        if (off - 90.0).abs() < 0.01 {
            return PadCopper {
                size: Size {
                    width: copper.size.height,
                    height: copper.size.width,
                },
                ..copper
            };
        }
        // A land with a turn of its own is given as its outline.
        let turned = |c: &Contour| c.mapped(|p| p.rotated(copper.offset, angle), false);
        let polygons = copper.polygons().into_iter().map(|p| Polygon {
            outline: turned(&p.outline),
            holes: p.holes.iter().map(turned).collect(),
        });
        PadCopper {
            shape: PadShape::Custom {
                polygons: polygons.collect(),
            },
            size: copper.size,
            offset: Point::ZERO,
        }
    }
}

/// The turn, length and offset of a long land. Others have none.
fn finger(land: &Land) -> Finger {
    match land.form {
        Form::Oval(finger) | Form::Rectangle(finger, _) => finger,
        Form::Round | Form::Square(_) | Form::Annular(_) | Form::Odd => Finger::default(),
    }
}

/// How far the middle of a land is from its terminal.
fn offset(land: &Land) -> Point {
    along(finger(land))
}

fn along(finger: Finger) -> Point {
    Point::new(finger.offset, 0).rotated(Point::ZERO, finger.rotation)
}

fn size(land: &Land) -> Size {
    let length = finger(land).length;
    Size {
        width: if length > 0 { length } else { land.size },
        height: land.size,
    }
}

fn shape(land: &Land) -> PadShape {
    let cornered = |corner: Coord| match corner {
        0 => PadShape::Rect,
        r if r > 0 => PadShape::RoundRect { corner_radius: r },
        c => PadShape::Chamfered {
            chamfer: c.saturating_neg(),
            corners: [true; 4],
            corner_radius: 0,
        },
    };
    match land.form {
        Form::Round | Form::Odd => PadShape::Circle,
        Form::Annular(inner) if inner > 0 && inner < land.size => PadShape::Custom {
            polygons: vec![Polygon {
                outline: Contour::circle(Point::ZERO, land.size / 2),
                holes: vec![Contour::circle(Point::ZERO, inner / 2)],
            }],
        },
        Form::Annular(_) => PadShape::Circle,
        Form::Oval(_) => PadShape::Oval,
        Form::Square(corner) | Form::Rectangle(_, corner) => cornered(corner),
    }
}

/// Applies the rows of a stack on the mask and paste layers to a pad. Such a row gives the whole opening.
pub(super) fn apply_mask(pad: &mut Pad, stack: &Stack, layers: &Layers, bottom: bool) {
    let mut masks: [Option<Coord>; 2] = [None; 2];
    let mut pastes: [Option<Coord>; 2] = [None; 2];
    for land in &stack.lands {
        if land.level <= layers.copper_count() {
            continue;
        }
        let layer = layers.of(land.level);
        let layer = if bottom { layer.flipped() } else { layer };
        let (Layer::SolderMask(side) | Layer::SolderPaste(side)) = layer else {
            continue;
        };
        let grown = (land.size - pad.surface_geometry(side).size.height) / 2;
        match layer {
            Layer::SolderMask(side) => {
                pad.mask[side as usize] = land.size > 0;
                if land.size > 0 {
                    masks[side as usize] = Some(grown);
                }
            }
            Layer::SolderPaste(side) => {
                pad.paste[side as usize] = land.size > 0;
                if land.size > 0 {
                    pastes[side as usize] = Some(grown);
                }
            }
            _ => {}
        }
    }
    pad.mask_margin = masks[0].or(masks[1]);
    pad.paste_margin = pastes[0].or(pastes[1]);
}

/// The openings in the mask over a via: covered, unless its stack has a row on the mask layer.
pub(super) fn via_mask(stack: &Stack, layers: &Layers) -> [ViaMask; 2] {
    let mut mask = [ViaMask::Covered; 2];
    for land in &stack.lands {
        if land.level > layers.copper_count()
            && let Layer::SolderMask(side) = layers.of(land.level)
        {
            mask[side as usize] = ViaMask::open_with_margin(land.size, 0);
        }
    }
    mask
}
