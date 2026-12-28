//! Nets: their pins, tracks, vias and jumpers.

use std::collections::{HashMap, HashSet};

use ecad_model::{Coord, Diagnostic, Point};

use super::lines::{Lines, Unit, integer, number, words};
use super::parts::{MOST_IN_RANGE, range};
use crate::notes::Notes;
use crate::pads::layout::model::{Jumper, Net, Segment, Via};

/// The most pins that all the ranges of a file may stand for. A large board has some ten thousand pins.
const MOST_PINS: usize = 1_000_000;

/// A corner of a route.
#[derive(Debug, Clone)]
struct Corner<'a> {
    at: Point,
    layer: i32,
    width: Coord,
    turn: Option<bool>,
    via: Option<&'a str>,
    /// The jumper that starts (`true`) or ends here.
    jumper: Option<(&'a str, bool)>,
}

/// Collects the nets of the sections that name them.
#[derive(Debug)]
pub(super) struct Nets {
    list: Vec<Net>,
    /// What each net has, because a net can be in several blocks.
    seen: Vec<Seen>,
    by_name: HashMap<String, usize>,
    /// How many pins ranges may still stand for.
    left: usize,
}

impl Default for Nets {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            seen: Vec::new(),
            by_name: HashMap::new(),
            left: MOST_PINS,
        }
    }
}

impl Nets {
    pub fn finish(self) -> Vec<Net> {
        self.list
    }

    fn net(&mut self, name: &str) -> usize {
        *self.by_name.entry(name.to_owned()).or_insert_with(|| {
            self.list.push(Net {
                name: name.to_owned(),
                ..Net::default()
            });
            self.seen.push(Seen::default());
            self.list.len() - 1
        })
    }

    /// Reads a section with nets. The section with the routes repeats the pins of the netlist.
    pub fn read(&mut self, lines: &mut Lines<'_>, unit: Unit, copper: i32, notes: &mut Notes) {
        let mut reader = Reader {
            unit,
            copper,
            seen: Seen::default(),
            left: self.left,
        };
        let mut current = None;
        while let Some(line) = lines.take() {
            let row = words(line);
            if is_signal(&row) {
                self.change(&mut reader.seen, current);
                current = row.get(1).map(|name| self.net(name));
                self.change(&mut reader.seen, current);
            } else if let Some(net) = current.and_then(|at| self.list.get_mut(at)) {
                reader.pins(&row, net, notes);
                reader.route(lines, net, notes);
            } else {
                notes.add(super::skipped(), line.trim());
            }
        }
        self.change(&mut reader.seen, current);
        self.left = reader.left;
    }

    /// Takes what a net has, or puts it back.
    fn change(&mut self, seen: &mut Seen, net: Option<usize>) {
        if let Some(kept) = net.and_then(|at| self.seen.get_mut(at)) {
            std::mem::swap(kept, seen);
        }
    }
}

fn is_signal(row: &[&str]) -> bool {
    row.first().is_some_and(|w| w.starts_with("*SIG"))
}

/// A piece of a track: the layer, the width, the ends in order, and the centre and the sense of an arc.
type Line = (i32, Coord, [Point; 2], Option<(Point, bool)>);

/// What a net already has: routes to several pins repeat the tracks that they share.
#[derive(Debug, Default)]
struct Seen {
    pins: HashSet<(String, String)>,
    segments: HashSet<Line>,
    vias: HashSet<(Point, String)>,
    jumpers: HashSet<(String, Point)>,
}

struct Reader {
    unit: Unit,
    copper: i32,
    seen: Seen,
    left: usize,
}

impl Reader {
    /// Reads `part.pin` words. Words after a reuse mark are its names.
    fn pins(&mut self, row: &[&str], net: &mut Net, notes: &mut Notes) {
        let mut words = row.iter();
        while let Some(word) = words.next() {
            if *word == ".REUSE." {
                words.nth(1);
                continue;
            }
            let Some((part, pin)) = word.rsplit_once('.') else {
                continue;
            };
            let (parts, pins) = (range(part), range(pin));
            let mut count = parts.len().saturating_mul(pins.len());
            if count > 1 {
                let most = self.left.min(MOST_IN_RANGE as usize + 1);
                if count > most {
                    let note = Diagnostic::warning(
                        "pads.pcb.too-many-pins",
                        "A range names more pins than a net can have. The rest of them was left out.",
                    );
                    notes.add(note, *word);
                    count = most;
                }
                self.left -= count;
            }
            let pins = pins
                .iter()
                .flat_map(|pin| parts.iter().map(move |part| (part.clone(), pin.clone())));
            for pin in pins.take(count) {
                if self.seen.pins.insert(pin.clone()) {
                    net.pins.push(pin);
                }
            }
        }
    }

    /// Reads the corners between two pins.
    fn route(&mut self, lines: &mut Lines<'_>, net: &mut Net, notes: &mut Notes) {
        let is_corner = |line: &str| {
            let row = words(line);
            row.len() >= 4 && number(row.first()).is_some() && number(row.get(1)).is_some()
        };
        let mut last: Option<Corner<'_>> = None;
        let mut arc = None;
        let mut jumper: Option<(&str, Point)> = None;
        while let Some(line) = lines.take_if(is_corner) {
            let Some(corner) = self.corner(line) else {
                continue;
            };
            if let Some(turn) = corner.turn {
                arc = Some((corner.at, turn));
                continue;
            }
            if let Some(from) = &last {
                self.segment(from, corner.at, arc.take(), net, notes);
            }
            match (corner.jumper, jumper) {
                (Some((name, _)), Some((open, start))) if name == open => {
                    jumper = None;
                    self.jumper(name, start, corner.at, net);
                }
                (Some((name, _)), _) => jumper = Some((name, corner.at)),
                (None, _) => {
                    if let Some(kind) = corner.via {
                        self.via(kind, corner.at, net);
                    }
                }
            }
            last = Some(corner);
        }
    }

    /// `x y layer width flags [CW|CCW|via] [THERMAL] [TEARDROP …] [JUMPER name S|E]`.
    fn corner<'a>(&self, line: &'a str) -> Option<Corner<'a>> {
        let row = words(line);
        let word = row.get(5).copied();
        let jumper = row.iter().position(|w| *w == "JUMPER");
        Some(Corner {
            at: self.unit.point(&row)?,
            layer: integer(row.get(2)).unwrap_or(0),
            width: self.unit.read(row.get(3)).max(0),
            turn: match word {
                Some("CW") => Some(false),
                Some("CCW") => Some(true),
                _ => None,
            },
            via: word.filter(|w| {
                !matches!(
                    *w,
                    "THERMAL" | "POWER" | "TEARDROP" | "REUSE" | ".REUSE." | "R" | "JUMPER"
                )
            }),
            jumper: jumper.and_then(|at| {
                let name = row.get(at + 1)?;
                Some((*name, row.get(at + 2) == Some(&"S")))
            }),
        })
    }

    fn segment(
        &mut self,
        from: &Corner<'_>,
        end: Point,
        arc: Option<(Point, bool)>,
        net: &mut Net,
        notes: &mut Notes,
    ) {
        // Layer 0 is a connection that is not routed. The layer after the last pin is no layer.
        if from.layer <= 0 || (from.at == end && arc.is_none()) {
            return;
        }
        if from.layer > self.copper {
            notes.add(super::no_copper(), format!("layer {}", from.layer));
            return;
        }
        let start = from.at;
        let ordered = if (start.x, start.y) <= (end.x, end.y) {
            [start, end]
        } else {
            [end, start]
        };
        let turned = arc.map(|(center, ccw)| (center, ccw == (ordered[0] == start)));
        if self
            .seen
            .segments
            .insert((from.layer, from.width, ordered, turned))
        {
            net.tracks.push(Segment {
                layer: from.layer,
                width: from.width,
                start,
                end,
                arc,
            });
        }
    }

    fn via(&mut self, kind: &str, at: Point, net: &mut Net) {
        if self.seen.vias.insert((at, kind.to_owned())) {
            net.vias.push(Via {
                at,
                kind: kind.to_owned(),
            });
        }
    }

    fn jumper(&mut self, name: &str, start: Point, end: Point, net: &mut Net) {
        let first = if (start.x, start.y) <= (end.x, end.y) {
            start
        } else {
            end
        };
        if self.seen.jumpers.insert((name.to_owned(), first)) {
            net.jumpers.push(Jumper {
                name: name.to_owned(),
                start,
                end,
            });
        }
    }
}
