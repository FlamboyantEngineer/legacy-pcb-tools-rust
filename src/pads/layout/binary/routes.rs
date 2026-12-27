//! Vias and tracks.
//!
//! Tracks do not say what net they are of. They start and end at junctions, and the file lists the junctions of each
//! net. The layer of a track follows from another list, which has the tracks of one layer after those of the next.

use std::collections::{BTreeMap, HashMap, HashSet};

use ecad_model::{Diagnostic, Point};

use super::decals::Library;
use super::nets::Nets;
use super::sections::{Row, Sections};
use super::table;
use crate::notes::Notes;
use crate::pads::layout::model::{LayerRow, Layout, Segment, Via};

/// The kind of a junction that is a via, and the state of one that has a hole.
const VIA: (u8, u8) = (0x0E, 0x17);
/// The bit of the state of a junction that has a hole.
const DRILLED: u8 = 0x02;
/// The bits of a track that is an arc, and of one that is no track but the edge of another thing.
const ARC: u32 = 0x100;
const NO_TRACK: u32 = 0x1000;
/// The bit of a node that is a track.
const TRACK_NODE: u32 = 0x0080_0000;
/// How far two nodes are from each other in the memory of the program.
const NODE_SIZE: u32 = 56;

/// Reads the vias.
pub(super) fn vias(file: &Sections<'_>, library: &Library, nets: &mut Nets, layout: &mut Layout) {
    let owners = junction_nets(file, nets);
    let mut seen = HashSet::new();
    for (index, row) in file.rows(table::JUNCTIONS).enumerate() {
        let drilled = (row.byte(27), row.byte(31)) == VIA && row.byte(32) & DRILLED != 0;
        let at = file.place(row, 0);
        let kind = usize::from(row.byte(24));
        if !drilled || !seen.insert((at, kind)) {
            continue;
        }
        let Some((name, stack)) = library.via(kind) else {
            layout.notes.add(
                Diagnostic::warning(
                    "pads.pcb.missing-via",
                    "A via without a pad stack was left out.",
                ),
                format!("via {kind}"),
            );
            continue;
        };
        if !layout.vias.contains_key(name) {
            layout.vias.insert(name.to_owned(), stack.clone());
        }
        let net = owners.get(&index).copied();
        let net = net.or_else(|| nets.of_record(usize::from(row.half(28))));
        let net = match net {
            Some(net) => nets.get_mut(net),
            None => nets.without_name(),
        };
        if let Some(net) = net {
            net.vias.push(Via {
                at,
                kind: name.to_owned(),
            });
        }
    }
}

/// The net of each junction: for each net the number of its junctions, then each one with the connections that it is
/// in, then the same for the connections.
fn junction_nets(file: &Sections<'_>, nets: &Nets) -> HashMap<usize, usize> {
    let list = file.whole(table::NET_JUNCTIONS);
    let mut found = HashMap::new();
    let mut at = 0;
    let mut next = || {
        let word = (at < list.len()).then(|| list.word(at));
        at += 4;
        word
    };
    for net in 0..nets.len() {
        for of_junctions in [true, false] {
            let count = next().unwrap_or(0);
            for _ in 0..count {
                let (Some(junction), Some(links)) = (next(), next()) else {
                    return found;
                };
                for _ in 0..links {
                    if next().is_none() {
                        return found;
                    }
                }
                if of_junctions && let Ok(index) = usize::try_from(junction & 0x00FF_FFFF) {
                    found.insert(index, net);
                }
            }
        }
    }
    found
}

/// Reads the tracks.
pub(super) fn tracks(file: &Sections<'_>, layers: &[LayerRow], nets: &mut Nets, notes: &mut Notes) {
    let nodes = Nodes::read(file);
    if nodes.track_layers.len() != file.count(table::TRACKS) {
        notes.add(
            Diagnostic::warning(
                "pads.pcb.tracks-unread",
                "The layers of the tracks could not be found, so the tracks were left out.",
            ),
            "",
        );
        return;
    }
    let mut finder = NetFinder::read(file, &nodes, nets);
    let mut corner = 0;
    let mut open = Vec::new();
    for (row, layer) in file.rows(table::TRACKS).zip(&nodes.track_layers) {
        let corners = file.run(table::TRACK_CORNERS, Some(corner), row.index(20));
        corner = corners.end.max(corner);
        let known = layers.iter().any(|l| l.number == *layer);
        // A width is written as a quarter.
        let width = row.length(4).max(0).saturating_mul(4);
        if row.word(16) & NO_TRACK != 0 || width == 0 || !known {
            continue;
        }
        let rows: Vec<Row<'_>> = corners.map(|i| file.row(table::TRACK_CORNERS, i)).collect();
        let upright =
            usize::try_from(*layer).is_ok_and(|l| file.row(table::LAYERS, l).int(32) == 1);
        let track = segments(file, &rows, row.word(16) & ARC != 0, upright);
        let track: Vec<Segment> = track
            .into_iter()
            .map(|(start, end, arc)| Segment {
                layer: *layer,
                width,
                start,
                end,
                arc,
            })
            .collect();
        if track.is_empty() {
            continue;
        }
        match finder.net(&track) {
            Some(net) => finder.keep(track, net, nets),
            None => open.push(track),
        }
    }
    finder.rest(open, nets, notes);
}

type Piece = (Point, Point, Option<(Point, bool)>);

/// The pieces of a track. Each row is a line along the direction of the layer, `from`, `across`, `to`, and the lines
/// are joined by others.
fn segments(file: &Sections<'_>, rows: &[Row<'_>], arc: bool, upright: bool) -> Vec<Piece> {
    let ends = |row: &Row<'_>| {
        let [from, across, to] = [0, 4, 8].map(|at| row.length(at));
        let place = |along| {
            let point = if upright {
                Point::new(along, across)
            } else {
                Point::new(across, along)
            };
            point - file.origin
        };
        [place(from), place(to)]
    };
    if arc && let [start, low, high, end] = rows {
        // The rows between the ends have the box around the circle, and in the place of `to` the angles.
        let center = ends(low)[0].lerp(ends(high)[0], 0.5);
        return vec![(
            ends(start)[0],
            ends(end)[0],
            Some((center, high.int(8) > 0)),
        )];
    }
    let points: Vec<Point> = rows.iter().flat_map(ends).collect();
    points
        .windows(2)
        .filter_map(|pair| match pair {
            [a, b] if a != b => Some((*a, *b, None)),
            _ => None,
        })
        .collect()
}

/// The nodes of the routes: a page of them is one block in the memory of the program, and the file names a node by its
/// address there.
#[derive(Debug, Default)]
struct Nodes {
    /// The layer of each track.
    track_layers: Vec<i32>,
    /// The layer of each node.
    layers: HashMap<u32, i32>,
}

impl Nodes {
    fn read(file: &Sections<'_>) -> Self {
        let pages = pages(file);
        let class = |address: u32| {
            let (base, (first, count)) = pages.range(..=address).next_back()?;
            let at = usize::try_from((address - base) / NODE_SIZE).ok()?;
            (at < *count).then(|| file.row(table::NODES, first + at).word(8))
        };
        let mut nodes = Self::default();
        let mut addresses = file.rows(table::NODES_BY_LAYER);
        for (index, row) in file.rows(table::LAYER_NODES).enumerate() {
            let layer = i32::from(file.row(table::LAYER_ORDER, index).half(0)) + 1;
            for _ in 0..row.word(0) {
                let Some(address) = addresses.next().map(|r| r.word(0)) else {
                    return nodes;
                };
                if class(address).is_some_and(|c| c & TRACK_NODE != 0) {
                    nodes.track_layers.push(layer);
                }
                nodes.layers.insert(address, layer);
            }
        }
        nodes
    }
}

/// The address of each page of nodes with the place of its first node and how many it has.
fn pages(file: &Sections<'_>) -> BTreeMap<u32, (usize, usize)> {
    let groups = file.whole(table::NODE_PAGES);
    let sizes = [180, 182, 184, 186].map(|at| usize::from(groups.half(at)));
    let [a, b, c, count] = sizes;
    let list = file.whole(table::PAGES);
    let mut pages = BTreeMap::new();
    let mut first = 0;
    for page in 0..count {
        let at = (a + b + c + page) * 12;
        // The size of a page is in the entry after its own. The last one has the rest.
        let size = if page + 1 < count {
            usize::try_from(list.word(at + 20)).unwrap_or(0)
        } else {
            file.count(table::NODES).saturating_sub(first)
        };
        pages.insert(list.word(at), (first, size));
        first = first.saturating_add(size);
    }
    pages
}

/// A junction with a net.
#[derive(Debug, Clone, Copy)]
struct Junction {
    net: usize,
    /// The layer, when it is on one alone.
    layer: Option<i32>,
    /// Whether a track is at it. Pads across from each other can be at one place, and only one of them has the track.
    used: bool,
}

/// Finds the net of a track by what is at its ends.
struct NetFinder {
    junctions: HashMap<Point, Vec<Junction>>,
    /// The nets of the tracks that are known.
    ends: HashMap<(i32, Point), usize>,
}

impl NetFinder {
    fn read(file: &Sections<'_>, nodes: &Nodes, nets: &Nets) -> Self {
        let owners = junction_nets(file, nets);
        let mut junctions: HashMap<Point, Vec<Junction>> = HashMap::new();
        for (index, row) in file.rows(table::JUNCTIONS).enumerate() {
            if let Some(net) = owners.get(&index) {
                let layer = nodes.layers.get(&row.word(8)).copied();
                let layer = layer.filter(|_| row.byte(27) != VIA.0);
                let here = junctions.entry(file.place(row, 0)).or_default();
                here.push(Junction {
                    net: *net,
                    layer,
                    used: row.word(8) != 0,
                });
            }
        }
        Self {
            junctions,
            ends: HashMap::new(),
        }
    }

    /// The net that most corners of a track have. A junction without a track only counts when there is no other.
    fn net(&self, track: &[Segment]) -> Option<usize> {
        /// The votes of a junction that has a track.
        const USED: usize = 1000;
        let mut votes: BTreeMap<usize, usize> = BTreeMap::new();
        for (layer, at) in corners(track) {
            for junction in self.junctions.get(&at).into_iter().flatten() {
                if junction.layer.is_none_or(|l| l == layer) {
                    let votes = votes.entry(junction.net).or_default();
                    *votes += if junction.used { USED } else { 1 };
                }
            }
            if let Some(net) = self.ends.get(&(layer, at)) {
                *votes.entry(*net).or_default() += USED;
            }
        }
        votes
            .into_iter()
            .max_by_key(|(_, count)| *count)
            .map(|v| v.0)
    }

    fn keep(&mut self, track: Vec<Segment>, net: usize, nets: &mut Nets) {
        self.ends
            .extend(corners(&track).map(|corner| (corner, net)));
        if let Some(net) = nets.get_mut(net) {
            net.tracks.extend(track);
        }
    }

    /// Gives the tracks without a junction the nets of those that they touch.
    fn rest(&mut self, mut open: Vec<Vec<Segment>>, nets: &mut Nets, notes: &mut Notes) {
        /// How many tracks without a junction can follow each other.
        const ROUNDS: usize = 8;
        for _ in 0..ROUNDS {
            for track in std::mem::take(&mut open) {
                match self.net(&track) {
                    Some(net) => self.keep(track, net, nets),
                    None => open.push(track),
                }
            }
        }
        for track in open {
            let at = track.first().map(|s| s.start).unwrap_or_default();
            notes.add(
                Diagnostic::warning(
                    "pads.pcb.track-without-net",
                    "The net of a track could not be found.",
                ),
                format!("{:.3}, {:.3} mm", at.x as f64 / 1e6, at.y as f64 / 1e6),
            );
            if let Some(net) = nets.without_name() {
                net.tracks.extend(track);
            }
        }
    }
}

/// The ends of the segments with their layer.
fn corners(track: &[Segment]) -> impl Iterator<Item = (i32, Point)> {
    let first = track.first().map(|s| (s.layer, s.start));
    first
        .into_iter()
        .chain(track.iter().map(|s| (s.layer, s.end)))
}
