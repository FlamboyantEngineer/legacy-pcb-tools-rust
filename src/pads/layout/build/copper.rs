//! Drawings, tracks, vias, jumpers and poured areas of the board.

use std::collections::HashMap;

use ecad_model::board::{
    Component, ComponentId, Graphic, Jumper, NetId, Pad, TestPoint, Track, Via, Zone,
};
use ecad_model::geometry::{Contour, Polygon, Shape, Stroke};
use ecad_model::layer::LayerSpan;
use ecad_model::outline::point_in_polygon;
use ecad_model::{Diagnostic, Layer, Point, Side};

use super::Builder;
use super::layers::Layers;
use super::pads::{Frame, land_on, pad, via_mask};
use super::parts::stroke;
use super::shapes::{Area, TOLERANCE, areas, closed, grown, is_drawn, sides, strokes};
use crate::pads::layout::model::{
    self, Drawing, DrawingKind, Layout, Net, Piece, PieceKind, Pour, PourKind, PourPiece,
    Restrictions, Segment,
};

/// A filled area on the board.
struct Filled {
    zone: usize,
    /// The place among the polygons of the zone.
    polygon: usize,
    points: Vec<Point>,
    /// The area of the box around it.
    size: i128,
}

/// The filled area that a hole is in: the smallest one, since an island can lie in the hole of another area.
fn around<'a>(fills: &'a [Filled], hole: &Contour) -> Option<&'a Filled> {
    if let [only] = fills {
        return Some(only);
    }
    let holds = |fill: &&Filled| point_in_polygon(hole.start, &fill.points);
    fills
        .iter()
        .filter(holds)
        .min_by_key(|fill| fill.size)
        .or(fills.first())
}

impl Builder {
    /// Adds a drawing. The lines of the board's edge are collected in `edge`.
    pub fn drawing(&mut self, drawing: &Drawing, edge: &mut Vec<Shape>) {
        let net = drawing.net.as_deref().and_then(|n| self.net(n));
        for piece in &drawing.pieces {
            match piece.kind {
                PieceKind::Line if drawing.kind == DrawingKind::Keepout => {
                    self.keepout_piece(piece, &drawing.name, Restrictions::ALL);
                }
                PieceKind::Line | PieceKind::BoardCut if drawing.kind == DrawingKind::Board => {
                    edge.extend(sides(&piece.path));
                }
                PieceKind::Line | PieceKind::CopperLine => self.lines(piece, net),
                PieceKind::BoardCut => edge.extend(sides(&piece.path)),
                PieceKind::Keepout => {
                    self.keepout_piece(piece, &drawing.name, piece.restrictions);
                }
                PieceKind::Copper
                | PieceKind::CopperCut
                | PieceKind::GroupStart
                | PieceKind::GroupEnd => {}
            }
        }
        let (areas, free) = areas(&drawing.pieces);
        for Area { piece, holes } in areas {
            let outline = closed(&piece.path.contour);
            let layer = self.layers.of(piece.level);
            self.board.graphics.push(Graphic {
                filled: true,
                net: net.filter(|_| layer.is_copper()),
                ..Graphic::new(
                    layer,
                    Shape::Polygon(Polygon { outline, holes }),
                    stroke(piece),
                )
            });
        }
        for piece in free {
            // A cut-out outside of copper keeps the poured copper out.
            let only_pours = Restrictions {
                pours: true,
                ..Restrictions::default()
            };
            self.keepout_piece(piece, &drawing.name, only_pours);
        }
    }

    fn keepout_piece(&mut self, piece: &Piece, name: &str, what: Restrictions) {
        let layer = match piece.level {
            0 => Layer::KeepOut,
            level => self.layers.of(level),
        };
        let outline = closed(&piece.path.contour);
        self.keepout(layer, outline, what, None, Some(name.to_owned()));
    }

    fn lines(&mut self, piece: &Piece, net: Option<NetId>) {
        let layer = self.layers.of(piece.level);
        let graphics = strokes(&piece.path).into_iter().map(|shape| Graphic {
            net: net.filter(|_| layer.is_copper()),
            ..Graphic::new(layer, shape, stroke(piece))
        });
        self.board.graphics.extend(graphics);
    }

    /// Adds the tracks, vias and jumpers of a net.
    pub fn routed(&mut self, net: &Net, layout: &Layout) {
        let id = self.net(&net.name);
        for segment in &net.tracks {
            self.track(segment, id);
        }
        for via in &net.vias {
            self.via(via, id, layout);
        }
        for jumper in &net.jumpers {
            self.jumper(jumper, id, layout);
        }
    }

    fn track(&mut self, segment: &Segment, net: Option<NetId>) {
        let Some(layer) = self.layers.copper(segment.layer) else {
            return;
        };
        let shape = match segment.arc {
            Some((center, ccw)) => Shape::arc_from_points(center, segment.start, segment.end, ccw),
            None => Shape::Line {
                start: segment.start,
                end: segment.end,
            },
        };
        self.board.tracks.push(Track {
            net,
            ..Track::new(layer, segment.width, shape)
        });
    }

    fn via(&mut self, via: &model::Via, net: Option<NetId>, layout: &Layout) {
        let Some(stack) = layout.vias.get(&via.kind) else {
            self.notes.add(
                Diagnostic::warning(
                    "pads.pcb.missing-via",
                    "The file does not say how a via looks, so it was left out.",
                ),
                via.kind.clone(),
            );
            return;
        };
        let Some(hole) = stack.drill else {
            // A via without a hole is a pad, such as a test point on one side.
            let frame = Frame::default();
            if let Some(made) = pad(stack, via.at, frame, &self.layers) {
                self.board.pads.push(Pad {
                    net,
                    paste: [false; 2],
                    number: via.kind.clone(),
                    ..made
                });
            }
            return;
        };
        let count = self.layers.copper_count();
        let (from, to) = stack.span.unwrap_or((1, count));
        let (from, to) = (from.clamp(1, count), to.clamp(1, count));
        let (from, to) = (from.min(to), from.max(to));
        let lands: Vec<(Layer, i64)> = self
            .layers
            .all_copper()
            .filter(|(number, _)| (from..=to).contains(number))
            .map(|(number, layer)| {
                let level = Layers::level_of(number, (from, to), false);
                let land = land_on(stack, number, level);
                (layer, land.map_or(0, |l| l.size))
            })
            .collect();
        let round = stack
            .lands
            .iter()
            .all(|l| l.size == 0 || matches!(l.form, model::Form::Round | model::Form::Odd));
        if !round {
            self.notes.add(
                Diagnostic::info(
                    "pads.pcb.via-shape",
                    "A via with a land that is not round is drawn round.",
                ),
                via.kind.clone(),
            );
        }
        let diameter = lands.first().map_or(0, |(_, d)| *d);
        let diameter = if diameter > 0 {
            diameter
        } else {
            lands.iter().map(|(_, d)| *d).max().unwrap_or(0)
        };
        self.board.vias.push(Via {
            span: match (lands.first(), lands.last()) {
                (Some(&(from, _)), Some(&(to, _))) => LayerSpan { from, to },
                _ => LayerSpan::THROUGH,
            },
            net,
            mask: via_mask(stack, &self.layers),
            layer_diameters: lands.into_iter().filter(|(_, d)| *d != diameter).collect(),
            ..Via::new(via.at, diameter, hole.diameter)
        });
    }

    /// Adds a wire bridge as a part with two pads.
    fn jumper(&mut self, jumper: &model::Jumper, net: Option<NetId>, layout: &Layout) {
        let kind = layout.jumpers.get(&jumper.name);
        self.board.components.push(Component {
            designator: jumper.name.clone(),
            value: "Jumper".to_owned(),
            position: jumper.start,
            exclude_from_bom: true,
            board_only: true,
            ..Component::default()
        });
        let component: ComponentId = self.board.components.len() - 1;
        let ends = [
            (jumper.start, kind.map(|k| &k.start), "1"),
            (jumper.end, kind.map(|k| &k.end), "2"),
        ];
        let mut pads = Vec::new();
        for (at, stack, number) in ends {
            let stack = stack.and_then(|name| layout.vias.get(name));
            let frame = Frame::default();
            let Some(made) = stack.and_then(|s| pad(s, at, frame, &self.layers)) else {
                continue;
            };
            pads.push(self.board.pads.len());
            self.board.pads.push(Pad {
                component: Some(component),
                number: number.to_owned(),
                net,
                ..made
            });
        }
        self.board.jumpers.push(Jumper { pads, drawn: true });
    }

    pub fn test_point(&mut self, point: &model::TestPoint) {
        let net = point.net.as_deref().filter(|n| *n != ".NONE.");
        let net = net.and_then(|n| self.net(n));
        let near = self.board.pads.iter().find(|p| {
            let hole = p.drill.map(|d| d.center(p.position, p.rotation));
            p.component.is_some() && (p.position == point.at || hole == Some(point.at))
        });
        let owner = near.and_then(|p| self.board.components.get(p.component?));
        self.board.test_points.push(TestPoint {
            designator: owner.map(|c| c.designator.clone()).unwrap_or_default(),
            pin: near.map(|p| p.number.clone()).unwrap_or_default(),
            net,
            position: point.at,
            side: Some(if point.bottom {
                Side::Bottom
            } else {
                Side::Top
            }),
        });
    }

    /// Adds the poured areas: what the user drew is a zone, and what the program filled is its fill.
    pub fn pours(&mut self, pours: &[Pour]) {
        let mut zones: HashMap<&str, usize> = HashMap::new();
        for pour in pours.iter().filter(|p| p.kind == PourKind::Outline) {
            if let Some(zone) = self.pour_outline(pour) {
                zones.insert(&pour.name, zone);
            }
        }
        let mut fills: HashMap<&str, Vec<Filled>> = HashMap::new();
        for pour in pours.iter().filter(|p| p.kind == PourKind::Fill) {
            let owner = pour.owner.as_deref().and_then(|o| zones.get(o).copied());
            let made = self.fill(pour, owner);
            fills.entry(&pour.name).or_default().extend(made);
        }
        for pour in pours {
            match pour.kind {
                PourKind::Void => {
                    let owner = pour.owner.as_deref().and_then(|o| fills.get(o));
                    let owner = owner.map(Vec::as_slice).unwrap_or_default();
                    self.holes(pour, pour.pieces.iter(), owner);
                }
                PourKind::Thermal => {
                    let owner = pour.owner.as_deref().and_then(|o| zones.get(o).copied());
                    self.spokes(pour, owner);
                }
                PourKind::Outline | PourKind::Fill => {}
            }
        }
        let mut outlines: Vec<usize> = zones.into_values().collect();
        outlines.sort_unstable();
        for zone in outlines {
            let Some(zone) = self.board.zones.get(zone) else {
                continue;
            };
            if zone.fill.is_empty() {
                self.notes.add(
                    Diagnostic::info(
                        "pads.pcb.pour-not-filled",
                        "A poured area is not filled in the file, so only its outline is shown.",
                    ),
                    zone.name.clone().unwrap_or_default(),
                );
            }
        }
    }

    fn pour_outline(&mut self, pour: &Pour) -> Option<usize> {
        let net = pour.net.as_deref().and_then(|n| self.net(n));
        let mut first: Option<usize> = None;
        for piece in &pour.pieces {
            if !is_drawn(&piece.path.contour) {
                continue;
            }
            let outline = closed(&piece.path.contour);
            if piece.cut
                && let Some(zone) = first.and_then(|z| self.board.zones.get_mut(z))
            {
                zone.holes.push(outline);
                continue;
            }
            first.get_or_insert(self.board.zones.len());
            self.board.zones.push(Zone {
                net,
                name: Some(pour.name.clone()),
                priority: pour.priority.unwrap_or(0).saturating_neg(),
                ..Zone::new(self.layers.of(piece.level), outline)
            });
        }
        first
    }

    fn fill(&mut self, pour: &Pour, zone: Option<usize>) -> Vec<Filled> {
        let mut made: Vec<Filled> = Vec::new();
        for piece in pour.pieces.iter().filter(|p| !p.cut) {
            if pour.grid > piece.width.max(1) {
                self.notes.add(
                    Diagnostic::info(
                        "pads.pcb.hatched-pour",
                        "A poured area is drawn solid, but its lines leave gaps.",
                    ),
                    pour.name.clone(),
                );
            }
            let Some(outline) = inked(piece, 1) else {
                continue;
            };
            let zone = zone.unwrap_or_else(|| {
                let net = pour.net.as_deref().and_then(|n| self.net(n));
                self.board.zones.push(Zone {
                    net,
                    name: Some(pour.name.clone()),
                    ..Zone::new(self.layers.of(piece.level), outline.clone())
                });
                self.board.zones.len() - 1
            });
            let Some(zone_of) = self.board.zones.get_mut(zone) else {
                continue;
            };
            let bounds = outline.bbox();
            let across = bounds.max - bounds.min;
            made.push(Filled {
                zone,
                polygon: zone_of.fill.len(),
                points: outline.flatten(TOLERANCE),
                size: i128::from(across.x) * i128::from(across.y),
            });
            zone_of.fill.push(Polygon::simple(outline));
        }
        self.holes(pour, pour.pieces.iter().filter(|p| p.cut), &made);
        made
    }

    /// Cuts holes out of the filled areas that they lie in.
    fn holes<'a>(
        &mut self,
        pour: &Pour,
        pieces: impl Iterator<Item = &'a PourPiece>,
        fills: &[Filled],
    ) {
        for piece in pieces {
            let Some(hole) = inked(piece, -1) else {
                continue;
            };
            let Some(fill) = around(fills, &hole) else {
                self.notes.add(
                    Diagnostic::warning(
                        "pads.pcb.void-without-fill",
                        "A hole in poured copper names no filled area, so it was left out.",
                    ),
                    pour.name.clone(),
                );
                return;
            };
            let zone = self.board.zones.get_mut(fill.zone);
            if let Some(polygon) = zone.and_then(|z| z.fill.get_mut(fill.polygon)) {
                polygon.holes.push(hole);
            }
        }
    }

    /// The spokes that join a pad or via to the poured copper around it.
    fn spokes(&mut self, pour: &Pour, zone: Option<usize>) {
        let net = zone
            .and_then(|z| self.board.zones.get(z))
            .and_then(|z| z.net);
        for piece in &pour.pieces {
            let layer = self.layers.of(piece.level);
            let graphics = strokes(&piece.path).into_iter().map(|shape| {
                let stroke = Stroke {
                    width: piece.width,
                    ..Stroke::default()
                };
                Graphic {
                    net,
                    ..Graphic::new(layer, shape, stroke)
                }
            });
            self.board.graphics.extend(graphics);
        }
    }
}

/// The edge of the copper along an outline that a pen was drawn along. `side` is 1 for copper inside the outline and
/// -1 for copper around it.
fn inked(piece: &PourPiece, side: i64) -> Option<Contour> {
    if !is_drawn(&piece.path.contour) {
        return None;
    }
    grown(&piece.path.contour, side * (piece.width / 2))
}
