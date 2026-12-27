//! Lands that the design leaves away on inner layers, because nothing connects to them there.
//!
//! The file has the full padstack of every pad and via. A flag of each copper layer says that the program draws, and
//! the factory gets, only the lands with a connection. A land has one where a track of its net ends inside it, or where
//! it lies in a filled area of its net.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ecad_model::board::{NetId, PadCopper, PadKind, PadShape};
use ecad_model::geometry::{Shape, Size};
use ecad_model::{Coord, Layer, Point};

use super::Reader;

/// How far the straight lines that stand for an arc of a filled area may be from it, in nanometres.
const ARC_TOLERANCE: f64 = 5_000.0;

/// Copper of one net on one layer.
type Place = (Layer, Option<NetId>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Item {
    Via(usize),
    Pad(usize),
}

#[derive(Debug, Clone, Copy)]
struct Land {
    at: Point,
    radius: Coord,
    item: Item,
}

impl Reader<'_> {
    /// Takes the lands without a connection from the vias and the pads. It needs all the copper of the board.
    pub(super) fn remove_unused_lands(&mut self) {
        let layers = self.layers.without_unused_lands();
        if layers.is_empty() {
            return;
        }
        let mut lands = self.lands(&layers);
        self.keep_where_tracks_end(&mut lands);
        self.keep_in_fills(&mut lands);
        if self.db.exhausted() {
            return;
        }
        for ((layer, _), lands) in lands {
            for land in lands {
                self.remove_land(layer, land.item);
            }
        }
    }

    /// The lands on these layers, those of one net and layer together.
    fn lands(&self, layers: &BTreeSet<Layer>) -> BTreeMap<Place, Vec<Land>> {
        let mut lands: BTreeMap<Place, Vec<Land>> = BTreeMap::new();
        let mut add = |layer, net, at, size: Coord, item| {
            let radius = size / 2;
            let land = Land { at, radius, item };
            lands.entry((layer, net)).or_default().push(land);
        };
        for (i, via) in self.board.vias.iter().enumerate() {
            for layer in layers.iter().filter(|l| via.span.contains(**l)) {
                let own = via.layer_diameters.iter().find(|(l, _)| l == layer);
                let size = own.map_or(via.diameter, |(_, diameter)| *diameter);
                add(*layer, via.net, via.position, size, Item::Via(i));
            }
        }
        for (i, pad) in self.board.pads.iter().enumerate() {
            if pad.kind != PadKind::ThroughHole {
                continue;
            }
            for layer in layers {
                if let Some(copper) = pad.copper_on(*layer) {
                    let size = copper.size.width.max(copper.size.height);
                    add(*layer, pad.net, pad.position, size, Item::Pad(i));
                }
            }
        }
        lands
    }

    /// Takes the lands from the list that a track of their net ends in.
    fn keep_where_tracks_end(&self, lands: &mut BTreeMap<Place, Vec<Land>>) {
        let mut ends: HashMap<Place, Vec<Point>> = HashMap::new();
        for track in &self.board.tracks {
            if lands.contains_key(&(track.layer, track.net)) {
                let list = ends.entry((track.layer, track.net)).or_default();
                list.extend(ends_of(&track.shape).into_iter().flatten());
            }
        }
        for (place, lands) in lands {
            let Some(ends) = ends.get_mut(place) else {
                continue;
            };
            ends.sort_unstable_by_key(|p| p.x);
            lands.retain(|land| {
                let from = ends.partition_point(|p| p.x < land.at.x - land.radius);
                let near = ends.iter().skip(from);
                let mut near = near.take_while(|p| p.x <= land.at.x + land.radius);
                !near.any(|p| self.db.spend(1) && p.distance(land.at) <= land.radius as f64)
            });
        }
    }

    /// Takes the lands from the list that lie in a filled area of their net.
    fn keep_in_fills(&self, lands: &mut BTreeMap<Place, Vec<Land>>) {
        for lands in lands.values_mut() {
            lands.sort_unstable_by_key(|land| land.at.y);
        }
        for zone in &self.board.zones {
            let Some(lands) = lands.get_mut(&(zone.layer, zone.net)) else {
                continue;
            };
            for fill in &zone.fill {
                let mut inside = vec![false; lands.len()];
                for ring in std::iter::once(&fill.outline).chain(&fill.holes) {
                    self.cross(&ring.flatten(ARC_TOLERANCE), lands, &mut inside);
                }
                let mut inside = inside.into_iter();
                lands.retain(|_| inside.next() != Some(true));
            }
        }
    }

    /// Turns the mark of each land over for each edge of the ring to the right of it. `lands` are in order from bottom
    /// to top.
    fn cross(&self, ring: &[Point], lands: &[Land], inside: &mut [bool]) {
        let next = ring.iter().cycle().skip(1);
        for (a, b) in ring.iter().zip(next) {
            let (low, high) = if a.y <= b.y { (a, b) } else { (b, a) };
            let from = lands.partition_point(|land| land.at.y < low.y);
            let to = lands.partition_point(|land| land.at.y < high.y);
            if !self.db.spend(1 + to.saturating_sub(from)) {
                return;
            }
            let slope = (high.x - low.x) as f64 / (high.y - low.y).max(1) as f64;
            let span = lands.iter().zip(inside.iter_mut());
            for (land, inside) in span.skip(from).take(to.saturating_sub(from)) {
                let x = low.x as f64 + slope * (land.at.y - low.y) as f64;
                *inside ^= x > land.at.x as f64;
            }
        }
    }

    fn remove_land(&mut self, layer: Layer, item: Item) {
        match item {
            Item::Via(i) => {
                if let Some(via) = self.board.vias.get_mut(i) {
                    via.layer_diameters.retain(|(l, _)| *l != layer);
                    via.layer_diameters.push((layer, 0));
                }
            }
            Item::Pad(i) => {
                if let Some(pad) = self.board.pads.get_mut(i) {
                    pad.layer_overrides.retain(|(l, _)| *l != layer);
                    pad.layer_overrides.push((layer, no_copper()));
                }
            }
        }
    }
}

fn ends_of(shape: &Shape) -> Option<[Point; 2]> {
    shape.start_mid_end().map(|[start, _, end]| [start, end])
}

/// The copper of a pad on a layer where it has none.
pub(super) fn no_copper() -> PadCopper {
    PadCopper {
        shape: PadShape::Circle,
        size: Size::new(0, 0),
        offset: Point::ZERO,
    }
}
