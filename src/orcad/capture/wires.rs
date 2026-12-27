//! The wires of a page: which of them meet a place, and where they need a dot.

use std::collections::{BTreeSet, HashMap};

use super::drawing::{Extent, Spot};
use super::page::{Page, Wire};

/// Most wires of one net that are compared with each other.
const MAX_COMPARED: usize = 3000;

/// Whether a straight line goes through a place, its ends included.
pub(super) fn meets(ends: [Spot; 2], at: Spot) -> bool {
    let [a, b] = ends;
    let across = (b.x - a.x) * (at.y - a.y) - (b.y - a.y) * (at.x - a.x);
    across == 0 && Extent::of(a, b).contains(at)
}

/// Whether a wire of the net goes through a place. Every wire counts for the net 0.
pub(super) fn has_wire(page: &Page, net: u32, at: Spot) -> bool {
    let mut wires = page.wires.iter().filter(|w| net == 0 || w.net == net);
    wires.any(|w| meets(w.ends, at))
}

/// Where a level and an upright line cross.
fn crossing(a: &Wire, b: &Wire) -> Option<Spot> {
    let is_level = |w: &Wire| w.ends[0].y == w.ends[1].y;
    let is_upright = |w: &Wire| w.ends[0].x == w.ends[1].x;
    let (level, upright) = match (is_level(a) && is_upright(b), is_upright(a) && is_level(b)) {
        (true, _) => (a, b),
        (_, true) => (b, a),
        _ => return None,
    };
    let at = Spot::new(upright.ends[0].x, level.ends[0].y);
    (meets(level.ends, at) && meets(upright.ends, at)).then_some(at)
}

/// The places where a net has a dot: three or more lines or pins meet there, or two of its wires cross. The file does
/// not have the dots, but it says which net each wire is on.
pub(super) fn junctions(page: &Page) -> BTreeSet<Spot> {
    let mut nets: HashMap<u32, Vec<&Wire>> = HashMap::new();
    for wire in &page.wires {
        nets.entry(wire.net).or_default().push(wire);
    }
    let mut pins: HashMap<Spot, usize> = HashMap::new();
    let parts = page.parts.iter().flat_map(|p| &p.pins);
    for pin in parts.chain(page.blocks.iter().flat_map(|b| &b.pins)) {
        *pins.entry(pin.at).or_default() += 1;
    }
    let mut dots = BTreeSet::new();
    for wires in nets.values().filter(|w| w.len() <= MAX_COMPARED) {
        let ends: BTreeSet<Spot> = wires.iter().flat_map(|w| w.ends).collect();
        for at in ends {
            let lines = wires.iter().map(|w| {
                let is_end = w.ends.contains(&at);
                usize::from(is_end) + 2 * usize::from(!is_end && meets(w.ends, at))
            });
            if lines.sum::<usize>() + pins.get(&at).copied().unwrap_or(0) > 2 {
                dots.insert(at);
            }
        }
        for (index, a) in wires.iter().enumerate() {
            let others = wires.iter().skip(index + 1);
            dots.extend(others.filter_map(|b| {
                let at = crossing(a, b)?;
                (!a.ends.contains(&at) && !b.ends.contains(&at)).then_some(at)
            }));
        }
    }
    dots
}
