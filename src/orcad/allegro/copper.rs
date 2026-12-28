//! Tracks, vias and copper areas.

use std::collections::HashMap;

use ecad_model::board::{Track, Via, ViaMask, Zone};
use ecad_model::geometry::Polygon;
use ecad_model::outline::point_in_polygon;
use ecad_model::{Diagnostic, Layer};

use super::blocks::{Block, LayerCode, kind};
use super::layers::{BOUNDARY, ETCH};
use super::padstack::Aperture;
use super::parts::via_span;
use super::paths::turned_rect;
use super::{Owner, Reader};

/// The class of the lines that cut into a negative plane.
const ANTI_ETCH: u8 = 0x14;

impl Reader<'_> {
    pub(super) fn read_copper(&mut self) {
        self.read_tracks();
        self.read_vias();
        self.read_zones();
        self.read_copper_rects();
    }

    fn read_tracks(&mut self) {
        let g = self.db.wide();
        for block in self.blocks_of(kind::TRACK) {
            let owner = self.owner(block.word(3));
            if owner == Owner::Definition {
                continue;
            }
            let code = block.layer();
            if code.class == ANTI_ETCH {
                let text = "A line that cuts into a plane is left out.";
                let note = Diagnostic::info(self.code("anti-etch"), text);
                self.notes.add(note, "");
                continue;
            }
            let Some(layer) = self.layers.copper_of(code).filter(|_| code.class == ETCH) else {
                continue;
            };
            let net = self.net_of(block.word(3));
            let chain = self.db.segments(block.word(12 + 2 * g), block.key());
            for segment in chain {
                self.board
                    .tracks
                    .extend(segment.halves().map(|shape| Track {
                        net,
                        component: owner.part(),
                        ..Track::new(layer, segment.width, shape)
                    }));
            }
        }
    }

    fn read_vias(&mut self) {
        let g = self.db.wide();
        for block in self.blocks_of(kind::VIA) {
            let owner = self.owner(block.word(3));
            if owner == Owner::Definition {
                continue;
            }
            let Some(stack) = self
                .padstacks
                .get(&self.db.padstack_key(block.word(9 + 2 * g)))
            else {
                self.warn(
                    "via-without-padstack",
                    "A via without a padstack is left out.",
                    "",
                );
                continue;
            };
            let width = |a: &Option<Aperture>| a.as_ref().map(|a| a.size.width.min(a.size.height));
            let lands: Vec<_> = stack.copper.iter().map(width).collect();
            let land = lands.iter().flatten().next().copied();
            let hole = stack.bore.map_or(0, |bore| bore.diameter);
            let diameter = land.unwrap_or(hole);
            let mut via = Via::new(self.db.point(&block, 6 + 2 * g), diameter, hole);
            via.span = via_span(stack, &self.layers);
            let others = lands
                .iter()
                .enumerate()
                .filter(|(_, d)| **d != Some(diameter));
            // A land no wider than the hole is none.
            let others = others
                .filter_map(|(i, d)| Some((self.layers.copper(stack.first + i)?, d.unwrap_or(0))));
            via.layer_diameters = others.collect();
            via.mask = [0, 1].map(|side| match width(&stack.mask[side]) {
                Some(diameter) => ViaMask::Open { diameter },
                None => ViaMask::Covered,
            });
            via.net = self.net_of(block.word(3));
            // From 17.2 on a via with a net names the part that it came with too.
            let part = if g == 1 { block.word(7) } else { 0 };
            via.component = owner.part().or_else(|| self.owner(part).part());
            self.board.vias.push(via);
        }
    }

    /// Copper areas. A pour has a boundary, and the copper that the program filled it with is separate shapes. Copper
    /// that is in no pour is an area of its own.
    fn read_zones(&mut self) {
        let shapes = self.blocks_of(kind::SHAPE);
        let zones = self.read_boundaries(&shapes);
        for block in &shapes {
            let LayerCode { class, .. } = block.layer();
            let owner = self.owner(block.word(3));
            let layer = self.layers.copper_of(block.layer());
            let Some(layer) = layer.filter(|_| class == ETCH && owner != Owner::Definition) else {
                continue;
            };
            let Some(polygon) = self.db.polygon(block).filter(|_| self.is_filled(block)) else {
                continue;
            };
            if block.word(9 + 2 * self.db.wide()) != 0 {
                let text = "A hatched copper area is shown as solid copper.";
                self.warn("hatched-area", text, self.layers.name(layer));
            }
            let net = self.net_of(block.word(3));
            let table = self
                .db
                .table(block.word(12 + self.db.wide()))
                .map(|t| t.key());
            let candidates = zones
                .by_fill
                .get(&block.key())
                .or_else(|| zones.by_table.get(&table?));
            let home = candidates.and_then(|zones| self.zone_around(zones, layer, &polygon));
            if let Some(zone) = home.and_then(|home| self.board.zones.get_mut(home)) {
                zone.net = zone.net.or(net);
                zone.fill.push(polygon);
                continue;
            }
            self.board.zones.push(Zone {
                net,
                holes: polygon.holes.clone(),
                component: owner.part(),
                fill: vec![polygon.clone()],
                ..Zone::new(layer, polygon.outline)
            });
        }
    }

    pub(super) fn is_filled(&self, shape: &Block<'_>) -> bool {
        shape.word(if self.db.wide() == 1 { 5 } else { 10 }) & 1 != 0
    }

    fn read_boundaries(&mut self, shapes: &[Block<'_>]) -> Boundaries {
        let mut found = Boundaries::default();
        for block in shapes {
            let layer = self.layers.copper_of(block.layer());
            let owner = self.owner(block.word(3));
            let is_boundary = block.layer().class == BOUNDARY && owner != Owner::Definition;
            let Some(layer) = layer.filter(|_| is_boundary) else {
                continue;
            };
            let Some(polygon) = self.db.polygon(block) else {
                continue;
            };
            let zone = self.board.zones.len();
            let mut net = None;
            if let Some(table) = self.db.table(block.word(12 + self.db.wide())) {
                found.by_table.entry(table.key()).or_default().push(zone);
                for listed in self.db.listed(&table) {
                    match listed.kind {
                        kind::NET => net = net.or(self.net_named_by(listed.key())),
                        kind::SHAPE => found.by_fill.entry(listed.key()).or_default().push(zone),
                        _ => {}
                    }
                }
            }
            self.board.zones.push(Zone {
                net,
                holes: polygon.holes,
                component: owner.part(),
                ..Zone::new(layer, polygon.outline)
            });
        }
        found
    }

    /// The zone on this layer that a piece of copper fills. Several boundaries can share a table.
    fn zone_around(&self, zones: &[usize], layer: Layer, fill: &Polygon) -> Option<usize> {
        let on_layer = |zone: &&usize| {
            self.board
                .zones
                .get(**zone)
                .is_some_and(|z| z.layer == layer)
        };
        let zones: Vec<usize> = zones.iter().filter(on_layer).copied().collect();
        let [first, _, ..] = zones[..] else {
            return zones.first().copied();
        };
        let middle = fill.outline.bbox().center();
        let around = |zone: &usize| {
            let outline = self.board.zones.get(*zone).map(|z| &z.outline);
            outline.is_some_and(|outline| {
                self.db.spend(outline.segments.len())
                    && point_in_polygon(middle, &outline.flatten(10_000.0))
            })
        };
        zones.iter().copied().find(around).or(Some(first))
    }

    /// Rectangles of copper that belong to no track or shape.
    fn read_copper_rects(&mut self) {
        for block in self.blocks_of(kind::RECT) {
            let owner = self.owner(block.word(3));
            let layer = self.layers.copper_of(block.layer());
            let Some(layer) =
                layer.filter(|_| block.layer().class == ETCH && owner != Owner::Definition)
            else {
                continue;
            };
            let (corners, angle) = self.db.rectangle(&block);
            let outline = turned_rect(corners, angle);
            self.board.zones.push(Zone {
                net: self.net_of(block.word(3)),
                component: owner.part(),
                fill: vec![Polygon {
                    outline: outline.clone(),
                    holes: Vec::new(),
                }],
                ..Zone::new(layer, outline)
            });
        }
    }
}

/// Which zones a piece of copper can belong to.
#[derive(Debug, Default)]
struct Boundaries {
    by_table: HashMap<u32, Vec<usize>>,
    by_fill: HashMap<u32, Vec<usize>>,
}
