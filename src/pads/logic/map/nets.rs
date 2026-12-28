//! Wires, buses, junctions and the names that join them.
//!
//! PADS says which connections are one net, whatever is drawn. The model finds nets by what touches and by names, so
//! every group of wires that touch gets a label with the name of its net. A label that the sheet does not show is
//! hidden.

use std::collections::{BTreeSet, HashMap, HashSet};

use ecad_model::Diagnostic;
use ecad_model::geometry::{Coord, Dash, Point, Text, mil};
use ecad_model::schematic::{self as model, Junction, LabelKind, LabelShape, NetLabel};

use super::super::data::{Bus, NetName, PartKind, Reference, ReferenceKind, Sheet, Signal};
use super::frame::{Frame, Lettering, middle, stroke};
use super::{Library, SheetMap};
use crate::notes::Notes;

/// How far above its wire a net name may stand and still be drawn as a label on it.
const LABEL_GAP: f64 = 60.0;
/// How far a wire may end from the pin it names, in mils. Files of other programs round the two on their own.
const LOOSE_END: f64 = 5.0;
/// Height of a net name when neither it nor the design says one, in mils.
const NAME_HEIGHT: f64 = 100.0;

/// Finds the groups of points that wires join.
#[derive(Default)]
struct Groups {
    of: HashMap<Point, usize>,
    parent: Vec<usize>,
}

impl Groups {
    fn index(&mut self, p: Point) -> usize {
        let next = self.parent.len();
        let index = *self.of.entry(p).or_insert(next);
        if index == next {
            self.parent.push(next);
        }
        index
    }

    fn root(&mut self, mut index: usize) -> usize {
        while let Some(&up) = self.parent.get(index) {
            if up == index {
                break;
            }
            let above = self.parent.get(up).copied().unwrap_or(up);
            if let Some(slot) = self.parent.get_mut(index) {
                *slot = above;
            }
            index = above;
        }
        index
    }

    fn join(&mut self, a: Point, b: Point) {
        let (a, b) = (self.index(a), self.index(b));
        let (a, b) = (self.root(a), self.root(b));
        if let Some(slot) = self.parent.get_mut(a) {
            *slot = b;
        }
    }

    fn group(&mut self, p: Point) -> Option<usize> {
        let index = self.of.get(&p).copied()?;
        Some(self.root(index))
    }
}

/// Adds all that carries nets.
pub(super) fn add(
    map: &mut SheetMap<'_, '_>,
    source: &Sheet,
    library: &Library<'_>,
    pins: &HashMap<String, Point>,
) {
    let names = Names {
        by_owner: by_owner(&source.net_names),
        letters: map.letters,
        height: map.net_name_height,
    };
    for bus in &source.buses {
        add_bus(map, bus, source, &names);
    }
    let mut positions: HashMap<&str, Vec<Point>> = HashMap::new();
    for reference in &source.references {
        positions
            .entry(&reference.net)
            .or_default()
            .push(reference.at);
    }
    // Names look for the wires where they are drawn.
    let snapped: Vec<Signal> = source
        .signals
        .iter()
        .map(|signal| snapped(signal, pins, map.notes))
        .collect();
    let signals: HashMap<&str, &Signal> = snapped.iter().map(|s| (s.name.as_str(), s)).collect();
    for reference in &source.references {
        let signal = signals.get(reference.net.as_str()).copied();
        add_reference(map, reference, signal, library, &names);
    }
    for signal in &snapped {
        let labelled = positions.get(signal.name.as_str());
        add_signal(map, signal, labelled.map_or(&[], Vec::as_slice));
    }
    add_pin_names(map, source, &signals, pins, &names);
    let dots: BTreeSet<Point> = source.dots.iter().map(|(_, at)| *at).collect();
    let junction = |position| Junction {
        position,
        diameter: map.dot_size,
        color: None,
    };
    map.sheet.junctions = dots.into_iter().map(junction).collect();
}

fn by_owner(names: &[NetName]) -> HashMap<&str, &NetName> {
    names
        .iter()
        .map(|name| (name.owner.as_str(), name))
        .collect()
}

/// The net names that a sheet shows, by what they stand beside.
struct Names<'a> {
    by_owner: HashMap<&'a str, &'a NetName>,
    letters: &'a Lettering,
    height: Coord,
}

impl Names<'_> {
    /// The name as drawn beside the owner, which is at `at`.
    fn text(&self, owner: &str, at: Point, shown: &str) -> Option<Text> {
        self.by_owner
            .get(owner)
            .map(|name| self.draw(name, at, shown))
    }

    fn draw(&self, name: &NetName, at: Point, shown: &str) -> Text {
        let mut place = name.place.clone();
        if place.height <= 0 {
            place.height = if self.height > 0 {
                self.height
            } else {
                mil(NAME_HEIGHT)
            };
        }
        self.letters.text(&Frame::moved(at), &place, shown)
    }
}

/// A label with the name of a net that the sheet does not show.
fn hidden_label(net: &str, at: Point) -> NetLabel {
    let mut text = Text::new(net, at);
    text.visible = false;
    NetLabel::new(LabelKind::Global, text)
}

/// Whether a wire that ends at `end` reaches a pin.
pub(super) fn meets(pin: Point, end: Point) -> bool {
    pin.distance(end) <= mil(LOOSE_END) as f64
}

/// The signal with its wires ending at the pins that they name.
fn snapped(signal: &Signal, pins: &HashMap<String, Point>, notes: &mut Notes) -> Signal {
    let mut signal = signal.clone();
    for wire in &mut signal.wires {
        let names = [wire.from.as_str(), wire.to.as_str()];
        let [first, .., last] = wire.corners.as_mut_slice() else {
            continue;
        };
        for (name, end) in names.into_iter().zip([first, last]) {
            let Some(&pin) = pins.get(name) else {
                continue;
            };
            if meets(pin, *end) {
                *end = pin;
            } else {
                let note = Diagnostic::warning(
                    "pads.sch.loose-wire",
                    "A wire ends away from the pin that it names. The two are not joined.",
                );
                notes.add(note, format!("{name} ({})", signal.name));
            }
        }
    }
    signal
}

/// The wires of a net, and a label for each group of them that has none yet at one of the `labelled` points.
fn add_signal(map: &mut SheetMap<'_, '_>, signal: &Signal, labelled: &[Point]) {
    let mut groups = Groups::default();
    let mut order = Vec::new();
    for wire in &signal.wires {
        let Some((&from, rest)) = wire.corners.split_first() else {
            continue;
        };
        let to = rest.last().copied().unwrap_or(from);
        groups.join(from, to);
        order.push(from);
        let mut points = wire.corners.clone();
        points.dedup();
        // Two items at one point are connected without a wire.
        if points.len() > 1 {
            map.sheet.wires.push(model::Wire {
                points,
                stroke: stroke(0, Dash::Solid),
            });
        }
    }
    let named = labelled.iter().filter_map(|&p| groups.group(p));
    let mut named: BTreeSet<usize> = named.collect();
    for point in order {
        if groups.group(point).is_some_and(|group| named.insert(group)) {
            map.sheet.labels.push(hidden_label(&signal.name, point));
        }
    }
}

/// A bus with its name. The members of a name that is no range are an alias of the sheet.
fn add_bus(map: &mut SheetMap<'_, '_>, bus: &Bus, source: &Sheet, names: &Names<'_>) {
    let Some(&start) = bus.corners.first() else {
        return;
    };
    map.sheet.buses.push(model::Wire {
        points: bus.corners.clone(),
        stroke: stroke(map.bus_width, Dash::Solid),
    });
    let signal = source.signals.iter().find(|s| s.name == bus.net);
    let mut members: Vec<String> = signal.map(|s| s.members.clone()).unwrap_or_default();
    if members.is_empty() {
        let entries = source.references.iter();
        let entries = entries.filter(|r| {
            r.kind == ReferenceKind::BusEntry && r.bus.as_deref() == Some(bus.id.as_str())
        });
        members = entries.map(|r| r.net.clone()).collect();
        members.sort();
        members.dedup();
    }
    map.sheet.texts.extend(names.text(&bus.id, start, &bus.net));
    if members.is_empty() {
        return;
    }
    let plain = |c: char| if c.is_alphanumeric() { c } else { '_' };
    let alias: String = bus.net.chars().map(plain).collect();
    let label = hidden_label(&format!("{{{alias}}}"), start);
    map.sheet.labels.push(label);
    map.sheet.bus_aliases.insert(alias, members);
}

/// A supply or off-page symbol, a bus entry or a wire end: each names its net.
fn add_reference(
    map: &mut SheetMap<'_, '_>,
    reference: &Reference,
    signal: Option<&Signal>,
    library: &Library<'_>,
    names: &Names<'_>,
) {
    let text = names.text(&reference.id, reference.at, &reference.net);
    let ReferenceKind::Symbol(part_type, variant) = &reference.kind else {
        match text {
            Some(text) => add_wire_name(map, text, reference.at, signal),
            None => map
                .sheet
                .labels
                .push(hidden_label(&reference.net, reference.at)),
        }
        return;
    };
    let mut label = hidden_label(&reference.net, reference.at);
    let part_type = library.part_type(part_type);
    let kind = part_type.map(|t| t.kind);
    (label.kind, label.shape) = match kind {
        Some(PartKind::Power) => (LabelKind::Power, LabelShape::PowerBar),
        Some(PartKind::Ground) => (LabelKind::Power, LabelShape::Ground),
        _ => (LabelKind::Global, LabelShape::None),
    };
    let decal = part_type
        .and_then(|t| t.variants.get(*variant).or(t.variants.first()))
        .and_then(|v| library.decal(&v.decal));
    if decal.is_none() {
        map.notes.add(super::missing_decal(), &reference.net);
    }
    if let Some(decal) = decal.filter(|decal| library.affords(decal, map.notes)) {
        let frame = Frame::new(reference.at, reference.rotation, reference.mirror);
        label.graphics = decal
            .pieces
            .iter()
            .flat_map(|p| frame.graphics(p))
            .collect();
        let texts = decal.texts.iter();
        let texts = texts.map(|t| map.letters.text(&frame, &t.place, &t.text));
        map.sheet.texts.extend(texts);
    }
    if let Some(text) = text {
        if !attach_name(&mut label, &text) {
            map.sheet.texts.push(text);
        }
    } else if label.graphics.is_empty() {
        label.text.visible = true;
        label.text.style.height = map.net_name_height.max(mil(NAME_HEIGHT) / 2);
    }
    map.sheet.labels.push(label);
}

/// Lets the label draw its name when it does so at about the place of `text`: straight away from the symbol. The
/// name can then be picked together with the symbol.
fn attach_name(label: &mut NetLabel, text: &Text) -> bool {
    let offset = text.position - label.text.position;
    let level = offset.x.saturating_abs() >= offset.y.saturating_abs();
    let (angle, length) = match (level, offset.x >= 0, offset.y >= 0) {
        (true, true, _) => (0.0, offset.x),
        (true, false, _) => (180.0, offset.x.saturating_neg()),
        (false, _, true) => (90.0, offset.y),
        (false, _, false) => (270.0, offset.y.saturating_neg()),
    };
    let mut attached = label.clone();
    attached.text.style = text.style.clone();
    attached.text.rotation = angle;
    attached.text.visible = true;
    attached.length = Some(length);
    let near = |drawn: Text| {
        let gap = middle(&drawn).distance(middle(text));
        (drawn.rotation - text.rotation).abs() < 1e-6 && gap <= text.style.height as f64 * 0.6
    };
    let fits = length > 0 && attached.artwork_text().is_some_and(near);
    if fits {
        *label = attached;
    }
    fits
}

/// A net name beside a wire. It is a label on the wire when it stands just above it, else a text of its own.
fn add_wire_name(map: &mut SheetMap<'_, '_>, text: Text, at: Point, signal: Option<&Signal>) {
    let net = text.text.clone();
    let gap = mil(LABEL_GAP);
    let on_wire = signal.and_then(|signal| {
        let corners = signal.wires.iter().flat_map(|w| w.corners.windows(2));
        corners
            .filter_map(|pair| below(pair, &text))
            .find(|p| p.distance(text.position) <= gap as f64)
    });
    if let Some(position) = on_wire {
        map.sheet
            .labels
            .push(NetLabel::new(LabelKind::Global, Text { position, ..text }));
        return;
    }
    map.sheet.labels.push(hidden_label(&net, at));
    map.sheet.texts.push(text);
}

/// The point of a wire segment that is right below a text that runs along it.
fn below(segment: &[Point], text: &Text) -> Option<Point> {
    let &[a, b] = segment else {
        return None;
    };
    let p = text.position;
    if text.rotation == 0.0 {
        let within = a.y == b.y && (a.x.min(b.x)..=a.x.max(b.x)).contains(&p.x) && p.y >= a.y;
        within.then_some(Point::new(p.x, a.y))
    } else {
        let within = a.x == b.x && (a.y.min(b.y)..=a.y.max(b.y)).contains(&p.y) && p.x <= a.x;
        within.then_some(Point::new(a.x, p.y))
    }
}

/// Net names that stand beside a pin such as `U1-A.3` or a tie dot. References and buses have theirs already.
fn add_pin_names(
    map: &mut SheetMap<'_, '_>,
    source: &Sheet,
    signals: &HashMap<&str, &Signal>,
    pins: &HashMap<String, Point>,
    names: &Names<'_>,
) {
    let references = source.references.iter().map(|r| r.id.as_str());
    let named: HashSet<&str> = references
        .chain(source.buses.iter().map(|b| b.id.as_str()))
        .collect();
    let dots: HashMap<&str, Point> = source
        .dots
        .iter()
        .map(|(id, at)| (id.as_str(), *at))
        .collect();
    let others = source.net_names.iter();
    for name in others.filter(|n| !named.contains(n.owner.as_str())) {
        let own = pins.get(&name.owner).or(dots.get(name.owner.as_str()));
        let Some(&at) = own else {
            map.notes.add(
                Diagnostic::warning(
                    "pads.sch.loose-name",
                    "A net name stands beside a pin or a dot that is not on the sheet. It is left out.",
                ),
                format!("{} ({})", name.net, name.owner),
            );
            continue;
        };
        let text = names.draw(name, at, &name.net);
        add_wire_name(map, text, at, signals.get(name.net.as_str()).copied());
    }
}
