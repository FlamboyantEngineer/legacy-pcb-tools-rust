//! Poured copper: what the user drew, what the program filled, the holes in it and the spokes of pads.

use ecad_model::Point;
use ecad_model::geometry::{Contour, PathSegment};

use super::nets::Nets;
use super::sections::{Row, Sections};
use super::table;
use crate::pads::layout::ascii::length;
use crate::pads::layout::model::{Path, Pour, PourKind, PourPiece};

/// The codes of a loop that is a circle and of a line that is not closed.
const CIRCLE: u8 = 51;
const LINE: u8 = 52;

/// Reads the poured areas. They are named by their place, because the names of the fills are not in use.
pub(super) fn pours(file: &Sections<'_>, nets: &Nets) -> Vec<Pour> {
    let owners = Owners::read(file);
    let mut arc = 0;
    let mut pours = Vec::new();
    for (index, row) in file.rows(table::POURS).enumerate() {
        let pieces = pieces(file, row, &mut arc);
        let Some(kind) = kind(row) else { continue };
        let net = row
            .index(12)
            .filter(|_| kind == PourKind::Outline)
            .and_then(|n| nets.name(n));
        pours.push(Pour {
            name: index.to_string(),
            kind,
            owner: owners.of(index, kind).map(|o| o.to_string()),
            net: net.map(ToOwned::to_owned),
            grid: 0,
            priority: Some(i32::from(row.byte(69))),
            pieces,
        });
    }
    pours
}

fn kind(row: Row<'_>) -> Option<PourKind> {
    Some(match row.byte(87) {
        50 => PourKind::Outline,
        51 => PourKind::Fill,
        52 => PourKind::Void,
        53 | 54 => PourKind::Thermal,
        _ => return None,
    })
}

/// Who a fill, a void or a relief belongs to. Those of one owner are a chain, and the last link is the owner, as a
/// number below zero.
struct Owners {
    links: Vec<[i32; 3]>,
    found: [Vec<Option<usize>>; 3],
}

impl Owners {
    fn read(file: &Sections<'_>) -> Self {
        let links: Vec<[i32; 3]> = file
            .rows(table::POURS)
            .map(|r| [12, 16, 20].map(|at| r.int(at)))
            .collect();
        let found = [0, 1, 2].map(|chain| resolve(&links, chain));
        Self { links, found }
    }

    /// The outline of a fill or a relief, the fill of a void.
    fn of(&self, index: usize, kind: PourKind) -> Option<usize> {
        let up = |chain: usize, at: usize| self.found.get(chain)?.get(at).copied().flatten();
        match kind {
            PourKind::Outline => None,
            PourKind::Void => up(0, index),
            PourKind::Fill => up(1, index),
            PourKind::Thermal => {
                let fill = up(2, index)?;
                self.links.get(fill)?;
                up(1, fill)
            }
        }
    }
}

/// Follows one of the links of all records to the end of its chain.
fn resolve(links: &[[i32; 3]], chain: usize) -> Vec<Option<usize>> {
    let link = |at: usize| links.get(at).and_then(|l| l.get(chain)).copied();
    let mut found: Vec<Option<usize>> = vec![None; links.len()];
    let mut visited = vec![false; links.len()];
    for start in 0..links.len() {
        let mut path = Vec::new();
        let mut at = start;
        let owner = loop {
            match visited.get_mut(at) {
                Some(seen) if !*seen => *seen = true,
                Some(_) => break found.get(at).copied().flatten(),
                None => break None,
            }
            path.push(at);
            match link(at) {
                Some(next) if next >= 0 => at = usize::try_from(next).unwrap_or(usize::MAX),
                Some(end) => break usize::try_from(-1 - i64::from(end)).ok(),
                None => break None,
            }
        };
        for at in path {
            if let Some(slot) = found.get_mut(at) {
                *slot = owner;
            }
        }
    }
    found
}

/// The loops and lines of a poured area. The arcs of all of them follow each other in one table.
fn pieces(file: &Sections<'_>, pour: Row<'_>, arc: &mut usize) -> Vec<PourPiece> {
    let origin = file.place(pour, 24);
    let mut corner = pour.index(4).unwrap_or(0);
    let mut pieces = Vec::new();
    for index in file.run(table::POUR_PIECES, pour.index(0), pour.index(64)) {
        let row = file.row(table::POUR_PIECES, index);
        let corners = file.run(table::POUR_CORNERS, Some(corner), row.index(0));
        corner = corners.end.max(corner);
        let arcs = file.run(table::POUR_ARCS, Some(*arc), row.index(4));
        *arc = arcs.end.max(*arc);
        let points: Vec<Point> = corners
            .map(|i| file.row(table::POUR_CORNERS, i).point(0))
            .collect();
        let arcs: Vec<Row<'_>> = arcs.map(|i| file.row(table::POUR_ARCS, i)).collect();
        let mut contour = match points.as_slice() {
            [a, b] if row.byte(12) == CIRCLE => {
                Contour::circle(a.lerp(*b, 0.5), length(a.distance(*b) / 2.0))
            }
            points => outline(points, &arcs),
        };
        contour.translate(origin);
        pieces.push(PourPiece {
            path: Path {
                contour,
                closed: row.byte(12) != LINE,
            },
            cut: false,
            width: row.length(8).max(0),
            level: i32::from(row.byte(13)),
        });
    }
    pieces
}

/// Lines through the corners, with arcs from those that an arc names. The arcs are in the order of the corners.
fn outline(points: &[Point], arcs: &[Row<'_>]) -> Contour {
    let Some((start, rest)) = points.split_first() else {
        return Contour::default();
    };
    let mut arcs = arcs.iter().peekable();
    let mut segments = Vec::with_capacity(points.len());
    for (from, to) in rest.iter().chain([start]).enumerate() {
        let arc = arcs.next_if(|a| a.index(8) == Some(from));
        // What closes a loop is only written when it is an arc.
        if arc.is_none() && from + 1 == points.len() {
            break;
        }
        segments.push(match arc {
            Some(row) => PathSegment::Arc {
                center: row.point(0),
                to: *to,
                sweep: f64::from(row.half(14).cast_signed()) / 10.0,
            },
            None => PathSegment::Line { to: *to },
        });
    }
    Contour {
        start: *start,
        segments,
    }
}
