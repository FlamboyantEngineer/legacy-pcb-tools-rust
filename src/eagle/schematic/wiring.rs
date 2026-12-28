//! Makes the drawing of a sheet connect what the file says is connected, and nothing else.
//!
//! EAGLE lists the pins of each net and joins nets by name, however the wires run. A viewer goes by what touches and by
//! the labels it finds. So each piece of a net gets a label with the name of the net, which is hidden unless the sheet
//! draws one, and a point that touches another net without belonging to it moves aside by a nanometre or two.

use std::cell::Cell;
use std::collections::HashMap;

use ecad_model::Point;

/// Most comparisons of points with wires on one sheet. A real sheet needs thousands.
const MOST_WORK: u64 = 400_000_000;
/// How often moved points are checked again for what they touch at their new place.
const ROUNDS: usize = 4;
/// Where a point moves, nearest first.
const ASIDE: [(i64, i64); 24] = [
    (0, 1),
    (1, 0),
    (0, -1),
    (-1, 0),
    (1, 1),
    (1, -1),
    (-1, -1),
    (-1, 1),
    (0, 2),
    (2, 0),
    (0, -2),
    (-2, 0),
    (1, 2),
    (2, 1),
    (2, -1),
    (1, -2),
    (-1, -2),
    (-2, -1),
    (-2, 1),
    (-1, 2),
    (2, 2),
    (2, -2),
    (-2, -2),
    (-2, 2),
];

/// Identifies a net on one sheet.
pub(super) type NetId = usize;

/// A straight wire of a net.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct NetWire {
    pub net: NetId,
    pub ends: [Point; 2],
}

impl NetWire {
    /// Whether the point is on the wire, to the nanometre.
    fn holds(&self, p: Point) -> bool {
        let [a, b] = self.ends;
        let within = |a: i64, b: i64, p: i64| p >= a.min(b) && p <= a.max(b);
        let cross = i128::from(b.x - a.x) * i128::from(p.y - a.y)
            - i128::from(b.y - a.y) * i128::from(p.x - a.x);
        cross == 0 && within(a.x, b.x, p.x) && within(a.y, b.y, p.y)
    }
}

/// What a contact is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Item {
    /// Pin of a symbol, by their indices on the sheet.
    Pin(usize, usize),
    /// Pin of a gate that is on no sheet. It says itself which net it is on.
    HiddenPin(usize, usize),
    /// Entry of a sheet symbol, by their indices.
    Port(usize, usize),
    Junction(usize),
    /// A label that names its net. The other labels only show a name.
    NameLabel(usize),
    Label(usize),
}

/// A point of a net that is no end of a wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Contact {
    pub net: NetId,
    pub at: Point,
    pub item: Item,
}

/// The wires and contacts of a sheet. Pins that are on no net each have a net of their own.
#[derive(Debug, Default)]
pub(super) struct Wiring {
    pub wires: Vec<NetWire>,
    pub contacts: Vec<Contact>,
}

/// What came of [`Wiring::settle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Settled {
    /// No net touches another.
    Apart,
    /// Points moved, and no net touches another now.
    Moved,
    /// Some still touch, or the sheet has too much on it to tell.
    Touching,
}

impl Wiring {
    /// Moves points aside until no net touches another.
    pub fn settle(&mut self) -> Settled {
        let mut moved = false;
        for _ in 0..ROUNDS {
            let index = Index::of(&self.wires);
            let (moves, is_stuck) = self.moves(&index);
            if index.is_exhausted() {
                return Settled::Touching;
            }
            if moves.is_empty() {
                return if is_stuck {
                    Settled::Touching
                } else if moved {
                    Settled::Moved
                } else {
                    Settled::Apart
                };
            }
            moved = true;
            let place = |net: NetId, p: &mut Point| {
                if let Some(to) = moves.get(&(net, *p)) {
                    *p = *to;
                }
            };
            for wire in &mut self.wires {
                let net = wire.net;
                wire.ends.iter_mut().for_each(|p| place(net, p));
            }
            for contact in &mut self.contacts {
                place(contact.net, &mut contact.at);
            }
        }
        Settled::Touching
    }

    /// The points of each net, contacts first: a pin moves before a wire does.
    fn points(&self) -> impl Iterator<Item = (NetId, Point)> {
        let contacts = self.contacts.iter().map(|c| (c.net, c.at));
        let ends = |w: &NetWire| w.ends.map(|p| (w.net, p));
        contacts.chain(self.wires.iter().flat_map(ends))
    }

    /// The points that touch another net and where they go, and whether some have no free place around them.
    fn moves(&self, index: &Index<'_>) -> (HashMap<(NetId, Point), Point>, bool) {
        let mut is_stuck = false;
        let mut owners: HashMap<Point, NetId> = HashMap::new();
        for (net, p) in self.points() {
            owners.entry(p).or_insert(net);
        }
        let mut moves: HashMap<(NetId, Point), Point> = HashMap::new();
        for (net, p) in self.points() {
            if moves.contains_key(&(net, p)) {
                continue;
            }
            let free = |p: Point, owners: &HashMap<Point, NetId>| {
                let left = |w: &NetWire| w.ends.contains(&p) && moves.contains_key(&(w.net, p));
                let others = |w: &NetWire| w.net != net && !left(w);
                owners.get(&p).is_none_or(|owner| *owner == net) && !index.at(p).any(others)
            };
            if free(p, &owners) {
                owners.entry(p).or_insert(net);
                continue;
            }
            let steps = ASIDE.iter().map(|&(x, y)| p + Point::new(x, y));
            let Some(to) = steps.into_iter().find(|&to| free(to, &owners)) else {
                is_stuck = true;
                continue;
            };
            if owners.get(&p) == Some(&net) {
                owners.remove(&p);
            }
            owners.insert(to, net);
            moves.insert((net, p), to);
        }
        (moves, is_stuck)
    }

    /// A point of each piece of a net that no label names. A piece is what touches. Labels alone are no piece.
    pub fn nameless(&self) -> Vec<(NetId, Point)> {
        let index = Index::of(&self.wires);
        let mut pieces = Pieces::new(self.wires.len());
        let mut nodes: HashMap<(NetId, Point), usize> = HashMap::new();
        for (net, p) in self.points() {
            if nodes.contains_key(&(net, p)) {
                continue;
            }
            let node = pieces.add();
            nodes.insert((net, p), node);
            for (wire, _) in index.numbered(p).filter(|(_, w)| w.net == net) {
                pieces.join(node, wire);
            }
        }
        let mut named = vec![false; pieces.parents.len()];
        for contact in &self.contacts {
            if let (Item::NameLabel(_), Some(&node)) =
                (contact.item, nodes.get(&(contact.net, contact.at)))
            {
                named[pieces.root(node)] = true;
            }
        }
        let starts = self.wires.iter().map(|w| (w.net, w.ends[0]));
        let connects = |c: &&Contact| matches!(c.item, Item::Pin(..) | Item::Port(..));
        let pins = self.contacts.iter().filter(connects);
        let mut found = Vec::new();
        for (net, p) in starts.chain(pins.map(|c| (c.net, c.at))) {
            let Some(&node) = nodes.get(&(net, p)) else {
                continue;
            };
            let piece = pieces.root(node);
            if !std::mem::replace(&mut named[piece], true) {
                found.push((net, p));
            }
        }
        found
    }
}

/// Finds the wires at a point.
struct Index<'a> {
    wires: &'a [NetWire],
    level: HashMap<i64, Vec<usize>>,
    upright: HashMap<i64, Vec<usize>>,
    slanted: Vec<usize>,
    work: Cell<u64>,
}

impl<'a> Index<'a> {
    fn of(wires: &'a [NetWire]) -> Self {
        let mut index = Self {
            wires,
            level: HashMap::new(),
            upright: HashMap::new(),
            slanted: Vec::new(),
            work: Cell::new(0),
        };
        for (i, NetWire { ends: [a, b], .. }) in wires.iter().enumerate() {
            if a.y == b.y {
                index.level.entry(a.y).or_default().push(i);
            } else if a.x == b.x {
                index.upright.entry(a.x).or_default().push(i);
            } else {
                index.slanted.push(i);
            }
        }
        index
    }

    fn is_exhausted(&self) -> bool {
        self.work.get() > MOST_WORK
    }

    fn numbered(&self, p: Point) -> impl Iterator<Item = (usize, &'a NetWire)> {
        let level = self.level.get(&p.y).map_or(&[][..], Vec::as_slice);
        let upright = self.upright.get(&p.x).map_or(&[][..], Vec::as_slice);
        let lists = [level, upright, &self.slanted];
        let work = lists.iter().map(|l| l.len() as u64).sum::<u64>();
        self.work.set(self.work.get().saturating_add(work));
        let lists = if self.is_exhausted() {
            [&[][..]; 3]
        } else {
            lists
        };
        let wire = |i: &usize| Some((*i, self.wires.get(*i)?));
        let all = lists.into_iter().flatten().filter_map(wire);
        all.filter(move |(_, w)| w.holds(p))
            .collect::<Vec<_>>()
            .into_iter()
    }

    fn at(&self, p: Point) -> impl Iterator<Item = &'a NetWire> {
        self.numbered(p).map(|(_, wire)| wire)
    }
}

/// Which things hang together.
struct Pieces {
    parents: Vec<usize>,
}

impl Pieces {
    fn new(count: usize) -> Self {
        Self {
            parents: (0..count).collect(),
        }
    }

    fn add(&mut self) -> usize {
        self.parents.push(self.parents.len());
        self.parents.len() - 1
    }

    fn root(&mut self, mut i: usize) -> usize {
        while self.parents[i] != i {
            self.parents[i] = self.parents[self.parents[i]];
            i = self.parents[i];
        }
        i
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        self.parents[a] = b;
    }
}

#[cfg(test)]
mod tests {
    use super::{Contact, Item, NetId, NetWire, Point, Settled, Wiring};

    fn wire(net: NetId, a: (i64, i64), b: (i64, i64)) -> NetWire {
        NetWire {
            net,
            ends: [Point::new(a.0, a.1), Point::new(b.0, b.1)],
        }
    }

    fn contact(net: NetId, at: (i64, i64), item: Item) -> Contact {
        let at = Point::new(at.0, at.1);
        Contact { net, at, item }
    }

    #[test]
    fn a_pin_under_a_foreign_wire_moves_off_it() {
        // LG-ESCH-5.4
        let mut wiring = Wiring {
            wires: vec![wire(0, (0, 0), (100, 0)), wire(1, (50, 0), (50, 80))],
            contacts: vec![contact(2, (20, 0), Item::Pin(0, 0))],
        };
        assert_eq!(wiring.settle(), Settled::Moved);
        assert_eq!(wiring.contacts[0].at, Point::new(20, 1));
        // The end of the other wire leaves too, and the wire it lay on stays as drawn.
        assert_eq!(wiring.wires[0], wire(0, (0, 0), (100, 0)));
        assert_eq!(wiring.wires[1].ends[0], Point::new(50, 1));
        assert_eq!(wiring.settle(), Settled::Apart);
    }

    #[test]
    fn a_pin_without_a_free_place_is_told() {
        // LG-ESCH-5.4
        let mut wiring = Wiring {
            wires: (-3..=3).map(|y| wire(0, (-9, y), (9, y))).collect(),
            contacts: vec![contact(1, (0, 0), Item::Pin(0, 0))],
        };
        assert_eq!(wiring.settle(), Settled::Touching);
    }

    #[test]
    fn wires_of_two_nets_on_one_line_part() {
        // LG-ESCH-5.4
        let mut wiring = Wiring {
            wires: vec![wire(0, (0, 0), (100, 0)), wire(1, (50, 0), (200, 0))],
            contacts: Vec::new(),
        };
        assert_eq!(wiring.settle(), Settled::Moved);
        let [first, second] = [wiring.wires[0], wiring.wires[1]];
        assert!(first.ends.iter().all(|p| !second.holds(*p)));
        assert!(second.ends.iter().all(|p| !first.holds(*p)));
    }

    #[test]
    fn each_piece_without_a_label_is_found_once() {
        // LG-ESCH-5.3
        let wiring = Wiring {
            wires: vec![
                wire(0, (0, 0), (100, 0)),
                wire(0, (50, 0), (50, 80)),
                wire(0, (0, 500), (100, 500)),
                wire(0, (0, 900), (100, 900)),
            ],
            contacts: vec![
                contact(0, (100, 500), Item::NameLabel(0)),
                contact(0, (700, 700), Item::Pin(0, 0)),
                contact(0, (800, 800), Item::Label(1)),
            ],
        };
        let points = [(0, 0), (0, 900), (700, 700)].map(|(x, y)| (0, Point::new(x, y)));
        assert_eq!(wiring.nameless(), points);
    }
}
