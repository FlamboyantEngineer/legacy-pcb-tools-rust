//! One sheet: its symbols, module instances, nets, busses and drawings.

use std::collections::{HashMap, HashSet};

use ecad_model::geometry::{
    Contour, Coord, Fill, HAlign, Polygon, Shape, Size, Stroke, Text, VAlign, mm,
};
use ecad_model::schematic::{
    Junction, LabelKind, LabelShape, NetLabel, SchGraphic, Sheet, SheetSymbol, Wire,
};
use ecad_model::{Diagnostic, Point};

use super::drawing::{Look, Pen, placed_text, stroke};
use super::library::{Part, name};
use super::scope::{Definition, Scope, part_key};
use super::symbol::{Placed, Values, words};
use super::values::{Place, Turn, is_yes, length, overlined, point};
use super::wiring::{Contact, Item, NetId, NetWire, Settled, Wiring};
use crate::eagle::budget::Budget;
use crate::eagle::tree::Node;
use crate::notes::Notes;

/// How far a port reaches out of the box of a module instance, to where a net meets it.
const PORT_LENGTH: Coord = 5_080_000;
/// Height of the names at the ports and of a module instance.
const PORT_TEXT: f64 = 1.27;
/// Line of the flag around a label with a cross-reference.
const FLAG_LINE: Coord = 152_400;
/// Average width of a letter in such a flag, in text heights.
const FLAG_LETTER: f64 = 0.95;

/// What all sheets of the file share.
pub(super) struct Shared<'r> {
    pub look: &'r Look,
    pub notes: &'r mut Notes,
    pub budget: &'r Budget,
    /// Names that the global labels of any sheet show, and the nets that they stand for.
    pub shown: &'r mut HashMap<String, String>,
}

/// The sheet that is being read.
pub(super) struct Page<'r, 'a> {
    pub definition: &'r Definition<'a>,
    pub scope: &'r Scope,
    /// The index of the sheet in its schematic or module.
    pub index: usize,
    pub values: &'r dyn Values,
    pub shared: Shared<'r>,
    pub sheet: Sheet,
    wiring: Wiring,
    /// The names of the nets on the sheet. None for a pin on no net.
    nets: Vec<Option<String>>,
    /// Each name that is written on the sheet and the net that it means.
    names: HashMap<String, NetId>,
    /// The pins on the sheet by part, gate and pin.
    pins: HashMap<(String, &'a str, &'a str), PlacedPin>,
    /// The entries of the module instances by instance and port.
    ports: HashMap<(&'a str, &'a str), Port>,
    labels: Vec<Drawn<'a>>,
}

/// A pin of a symbol on the sheet, by their indices.
#[derive(Debug, Clone, Copy)]
struct PlacedPin {
    symbol: usize,
    pin: usize,
    /// It is the pin of a supply symbol.
    supplies: bool,
    /// The net that it is on, once that is known.
    net: Option<NetId>,
}

/// An entry of a module instance, by the indices of its point and its wire in the wiring.
#[derive(Debug, Clone, Copy)]
struct Port {
    contact: usize,
    wire: usize,
}

/// A label that the sheet shows.
struct Drawn<'a> {
    node: &'a Node,
    net: NetId,
    /// The name of the net inside its module.
    own_name: &'a str,
}

impl<'r, 'a> Page<'r, 'a> {
    pub fn new(
        definition: &'r Definition<'a>,
        scope: &'r Scope,
        index: usize,
        values: &'r dyn Values,
        shared: Shared<'r>,
    ) -> Self {
        Self {
            definition,
            scope,
            index,
            values,
            shared,
            sheet: Sheet::default(),
            wiring: Wiring::default(),
            nets: Vec::new(),
            names: HashMap::new(),
            pins: HashMap::new(),
            ports: HashMap::new(),
            labels: Vec::new(),
        }
    }

    /// Reads the sheet element. The sheet symbols of module instances are already on the page.
    pub fn read(mut self, node: &'a Node) -> Sheet {
        self.plain(node);
        for (i, instance) in node.list("instances").enumerate() {
            self.instance(i, instance);
        }
        for net in node.list("nets") {
            self.net(net);
        }
        self.join_open_ports();
        for bus in node.list("busses") {
            self.bus(bus);
        }
        for label in std::mem::take(&mut self.labels) {
            self.label(&label);
        }
        self.finish()
    }

    /// The number of a net on this sheet by its name in the whole design.
    fn net_id(&mut self, name: String) -> NetId {
        if let Some(&id) = self.names.get(&name) {
            return id;
        }
        let id = self.nets.len();
        self.names.insert(name.clone(), id);
        self.nets.push(Some(name));
        id
    }

    /// A net that only one thing is on.
    fn no_net(&mut self) -> NetId {
        self.nets.push(None);
        self.nets.len() - 1
    }

    fn plain(&mut self, node: &'a Node) {
        let Some(plain) = node.child("plain") else {
            return;
        };
        let pen = Pen {
            look: self.shared.look,
            place: Place::default(),
        };
        let drawn = pen.draw(&plain.children, self.shared.notes);
        self.sheet.graphics = drawn.graphics;
        let text =
            |l: &super::drawing::Lettering| Some(l.with(words(l, |n| self.values.value(n))?));
        self.sheet.texts = drawn.letterings.iter().filter_map(text).collect();
    }

    /// Puts a gate of a part on the sheet.
    fn instance(&mut self, index: usize, node: &'a Node) {
        let key = part_key(node, "part");
        let gate_name = node.attr("gate").unwrap_or_default();
        let definition = self.definition;
        let part = definition.part(&key);
        let gate = part.and_then(|p| p.device.gates().position(|g| name(g) == gate_name));
        let designator = self.scope.part(node.attr("part").unwrap_or_default());
        let placed = part.zip(gate).map(|(part, gate)| Placed {
            part,
            designator: &designator,
            gate,
            instance: node,
        });
        let is_host = definition.is_host(&key, self.index, index);
        if placed.is_some_and(|p| !self.shared.budget.take(p.part.size(p.gate, is_host))) {
            return;
        }
        let drawn = placed.and_then(|placed| {
            let symbol = placed.draw(self.shared.look, self.values, self.shared.notes)?;
            Some((placed, symbol))
        });
        let Some((placed, mut symbol)) = drawn else {
            self.shared.notes.add(
                Diagnostic::warning(
                    "eagle.sch.missing-symbol",
                    "The libraries in the file do not have the symbol of a part, so it is not shown.",
                ),
                designator,
            );
            return;
        };
        let at = self.sheet.symbols.len();
        let own = placed.part.symbols.get(placed.gate).copied().flatten();
        for (pin, element) in own.into_iter().flat_map(|s| s.all("pin")).enumerate() {
            let implied = self.implied_net(placed.part, &key, gate_name, element);
            let net = implied.map(|net| self.net_id(net));
            if let Some((net, p)) = net.zip(symbol.pins.get(pin)) {
                self.touch(net, p.position, Item::Pin(at, pin));
            }
            let pin = PlacedPin {
                symbol: at,
                pin,
                supplies: symbol.power && element.attr("direction") == Some("sup"),
                net,
            };
            self.pins
                .insert((key.clone(), gate_name, name(element)), pin);
        }
        if is_host {
            for pin in self.unplaced_pins(placed, &key) {
                let net = self.net_id(pin.hidden_net.clone().unwrap_or_default());
                self.touch(net, pin.position, Item::HiddenPin(at, symbol.pins.len()));
                symbol.pins.push(pin);
            }
        }
        self.sheet.symbols.push(symbol);
    }

    /// The net of a power pin that no net lists.
    fn implied_net(
        &mut self,
        part: &Part<'_>,
        key: &str,
        gate: &str,
        pin: &Node,
    ) -> Option<String> {
        part.device.package()?;
        let net = self.definition.implied_net(key, gate, pin)?;
        self.shared.notes.add(
            Diagnostic::info(
                "eagle.sch.implied-power",
                "Power pins that no net lists are on the net with their name, as in EAGLE.",
            ),
            format!("{}.{}", self.scope.part(key), name(pin)),
        );
        Some(self.scope.net(net))
    }

    /// The power pins of the gates of a part that are on no sheet.
    fn unplaced_pins(
        &mut self,
        placed: Placed<'_, '_>,
        key: &str,
    ) -> Vec<ecad_model::schematic::Pin> {
        let definition = self.definition;
        let mut pins = Vec::new();
        for (gate, node) in placed.part.device.gates().enumerate() {
            if definition.is_placed(key, name(node)) {
                continue;
            }
            let nets: HashMap<&str, String> = placed
                .part
                .symbols
                .get(gate)
                .copied()
                .flatten()
                .into_iter()
                .flat_map(|s| s.all("pin"))
                .filter_map(|p| {
                    let net = self.implied_net(placed.part, key, name(node), p)?;
                    Some((name(p), net))
                })
                .collect();
            let gate = Placed { gate, ..placed };
            pins.extend(gate.hidden_pins(|p| nets.get(name(p)).cloned()));
        }
        pins
    }

    fn touch(&mut self, net: NetId, at: Point, item: Item) {
        self.wiring.contacts.push(Contact { net, at, item });
    }

    fn wire(&mut self, net: NetId, ends: [Point; 2], stroke: Stroke) {
        self.wiring.wires.push(NetWire { net, ends });
        self.sheet.wires.push(Wire {
            points: ends.to_vec(),
            stroke,
        });
    }

    /// Places a module instance as a sheet symbol for each of its sheets, one upon the other: `files` are the names of
    /// the child sheets. The first has the ports.
    pub fn module(&mut self, node: &'a Node, module: &'a Node, files: &[String]) {
        let place = Place::of(node);
        let half = Point::new(length(module, "dx") / 2, length(module, "dy") / 2);
        let corners = [half, -half].map(|p| place.point(p));
        let min = Point::new(
            corners[0].x.min(corners[1].x),
            corners[0].y.min(corners[1].y),
        );
        let max = Point::new(
            corners[0].x.max(corners[1].x),
            corners[0].y.max(corners[1].y),
        );
        let own = name(node);
        let caption = |text: &str, at: Point, v_align: VAlign| {
            let mut text = Text::new(text, at);
            text.style.height = mm(PORT_TEXT);
            text.style.v_align = v_align;
            text
        };
        for (i, file) in files.iter().enumerate() {
            let first = i == 0;
            let mut title = caption(own, Point::new(min.x, max.y), VAlign::Bottom);
            let mut kind = caption(name(module), min, VAlign::Top);
            (title.visible, kind.visible) = (first, first);
            self.sheet.sheet_symbols.push(SheetSymbol {
                position: Point::new(min.x, max.y),
                size: Size::new(max.x - min.x, max.y - min.y),
                name: page_name(own, i),
                file_name: file.clone(),
                name_text: Some(title),
                file_text: Some(kind),
                ..SheetSymbol::default()
            });
        }
        let at = self.sheet.sheet_symbols.len() - files.len();
        for port in module.list("ports") {
            self.port(at, own, port, half, place);
        }
    }

    fn port(&mut self, symbol: usize, own: &'a str, port: &'a Node, half: Point, place: Place) {
        let along = length(port, "coord");
        let (edge, out) = match port.attr("side") {
            Some("right") => (Point::new(half.x, along), Point::new(PORT_LENGTH, 0)),
            Some("top") => (Point::new(along, half.y), Point::new(0, PORT_LENGTH)),
            Some("bottom") => (Point::new(along, -half.y), Point::new(0, -PORT_LENGTH)),
            _ => (Point::new(-half.x, along), Point::new(-PORT_LENGTH, 0)),
        };
        let ends = [place.point(edge), place.point(edge + out)];
        let mut text = Text::new(overlined(name(port)), ends[0]);
        text.rotation = ends[0].angle_from(ends[1]);
        text.style.height = mm(PORT_TEXT);
        let mut entry = NetLabel::new(LabelKind::SheetPin, text);
        entry.shape = match port.attr("direction") {
            Some("in") => LabelShape::Input,
            Some("out") => LabelShape::Output,
            Some("io") | None => LabelShape::Bidirectional,
            Some("hiz") => LabelShape::TriState,
            Some(_) => LabelShape::Passive,
        };
        let Some(sheet_symbol) = self.sheet.sheet_symbols.get_mut(symbol) else {
            return;
        };
        let pin = sheet_symbol.pins.len();
        sheet_symbol.pins.push(entry);
        let entry = Port {
            contact: self.wiring.contacts.len(),
            wire: self.wiring.wires.len(),
        };
        self.ports.insert((own, name(port)), entry);
        // The net is known when the port is met on it; until then the wire has none.
        let net = self.no_net();
        self.touch(net, ends[0], Item::Port(symbol, pin));
        self.wire(net, ends, Stroke::default());
    }

    /// Moves a port and its wire to a net.
    fn join_port(&mut self, port: Port, net: NetId) {
        if let Some(contact) = self.wiring.contacts.get_mut(port.contact) {
            contact.net = net;
        }
        if let Some(wire) = self.wiring.wires.get_mut(port.wire) {
            wire.net = net;
        }
    }

    /// Ports that no net meets are on the net of the module.
    fn join_open_ports(&mut self) {
        let mut open: Vec<_> = std::mem::take(&mut self.ports).into_iter().collect();
        open.sort_unstable_by_key(|(name, _)| *name);
        for ((own, port), at) in open {
            let net = self.net_id(format!("{}{own}:{port}", self.scope.path));
            self.join_port(at, net);
        }
    }

    fn net(&mut self, node: &'a Node) {
        let own_name = name(node);
        let net = self.net_id(self.scope.net(own_name));
        for item in node.all("segment").flat_map(|segment| &segment.children) {
            match item.name.as_str() {
                "wire" => {
                    let ends = [point(item, "x1", "y1"), point(item, "x2", "y2")];
                    self.wire(net, ends, stroke(item));
                }
                "junction" => {
                    let at = point(item, "x", "y");
                    self.touch(net, at, Item::Junction(self.sheet.junctions.len()));
                    self.sheet.junctions.push(Junction {
                        position: at,
                        diameter: 0,
                        color: None,
                    });
                }
                "pinref" => self.pin_on(net, item),
                "portref" => {
                    let key = (
                        item.attr("moduleinst").unwrap_or_default(),
                        name_of_port(item),
                    );
                    match self.ports.remove(&key) {
                        Some(at) => self.join_port(at, net),
                        None => self.lost(own_name, key.0, key.1),
                    }
                }
                "label" => self.labels.push(Drawn {
                    node: item,
                    net,
                    own_name,
                }),
                // Probes only show the net of another item.
                _ => {}
            }
        }
    }

    fn pin_on(&mut self, net: NetId, item: &'a Node) {
        let attr = |name| item.attr(name).unwrap_or_default();
        let key = (part_key(item, "part"), attr("gate"), attr("pin"));
        let found = self.pins.get_mut(&key).and_then(|pin| {
            let known = *pin.net.get_or_insert(net) == net;
            let symbol = self.sheet.symbols.get(pin.symbol)?;
            known.then_some((*pin, symbol.pins.get(pin.pin)?.position))
        });
        let Some((pin, at)) = found else {
            self.lost(
                item.attr("part").unwrap_or_default(),
                attr("gate"),
                attr("pin"),
            );
            return;
        };
        self.touch(net, at, Item::Pin(pin.symbol, pin.pin));
        if pin.supplies {
            self.name_net(net, at, LabelKind::Power);
        }
    }

    fn lost(&mut self, first: &str, second: &str, third: &str) {
        self.shared.notes.add(
            Diagnostic::warning(
                "eagle.sch.lost-connection",
                "A net lists a pin or port that is not on its sheet, or that another net has.",
            ),
            format!("{first} {second} {third}"),
        );
    }

    /// Adds a hidden label that gives a net its name.
    fn name_net(&mut self, net: NetId, at: Point, kind: LabelKind) {
        let Some(name) = self.nets.get(net).cloned().flatten() else {
            return;
        };
        let mut text = Text::new(name, at);
        text.visible = false;
        self.touch(net, at, Item::NameLabel(self.sheet.labels.len()));
        self.sheet.labels.push(NetLabel::new(kind, text));
    }

    /// The name that a label shows and how far it counts, when that name means no other net where it counts.
    fn shown_name(&mut self, label: &Drawn<'_>, reference: bool) -> (String, LabelKind) {
        let full = self
            .nets
            .get(label.net)
            .cloned()
            .flatten()
            .unwrap_or_default();
        let port = self.scope.is_module() && self.definition.has_port(label.own_name);
        let kind = match (port, reference) {
            (true, _) => LabelKind::Hierarchical,
            (false, true) => LabelKind::Global,
            (false, false) => LabelKind::Local,
        };
        let short = overlined(label.own_name);
        let mut free = *self.names.entry(short.clone()).or_insert(label.net) == label.net;
        if kind == LabelKind::Global {
            // Of two nets with one short name in the design, the second shows its full name.
            let owner = self.shared.shown.entry(short.clone());
            free &= *owner.or_insert_with(|| full.clone()) == full;
        }
        match kind {
            _ if free => (short, kind),
            LabelKind::Hierarchical if reference => (full, LabelKind::Global),
            LabelKind::Hierarchical => (full, LabelKind::Local),
            _ => (full, kind),
        }
    }

    fn label(&mut self, label: &Drawn<'_>) {
        let reference = is_yes(label.node, "xref");
        let (shown, kind) = self.shown_name(label, reference);
        let at = point(label.node, "x", "y");
        let look = self.shared.look;
        let mut text = placed_text(label.node, look, at, Turn::of(label.node));
        text.visible = look.show(label.node);
        text.text = shown;
        let names = kind == LabelKind::Global
            && Some(&text.text) == self.nets.get(label.net).and_then(Option::as_ref);
        let drawn = if reference && kind != LabelKind::Local {
            flag(kind, text, Turn::of(label.node))
        } else {
            NetLabel::new(kind, beside_wire(text))
        };
        let index = self.sheet.labels.len();
        let item = if names {
            Item::NameLabel(index)
        } else {
            Item::Label(index)
        };
        self.touch(label.net, drawn.text.position, item);
        self.sheet.labels.push(drawn);
    }

    fn bus(&mut self, node: &'a Node) {
        let look = self.shared.look;
        for item in node.all("segment").flat_map(|segment| &segment.children) {
            match item.name.as_str() {
                "wire" => self.sheet.buses.push(Wire {
                    points: vec![point(item, "x1", "y1"), point(item, "x2", "y2")],
                    stroke: stroke(item),
                }),
                "label" => {
                    let turn = Turn::of(item);
                    let mut text = placed_text(item, look, point(item, "x", "y"), turn);
                    text.visible = look.show(item);
                    name(node).clone_into(&mut text.text);
                    if self.scope.is_module() {
                        // The members of a label would mean the nets outside.
                        self.sheet.texts.push(text);
                        continue;
                    }
                    let label = NetLabel::new(LabelKind::Local, beside_wire(text));
                    let net = self.no_net();
                    self.touch(
                        net,
                        label.text.position,
                        Item::Label(self.sheet.labels.len()),
                    );
                    self.sheet.labels.push(label);
                }
                _ => {}
            }
        }
    }

    /// Settles what touches what, and names what has no name yet.
    fn finish(mut self) -> Sheet {
        let pins = std::mem::take(&mut self.pins).into_values();
        let mut lone: Vec<_> = pins.filter(|p| p.net.is_none()).collect();
        lone.sort_unstable_by_key(|p| (p.symbol, p.pin));
        for pin in lone {
            let symbol = self.sheet.symbols.get(pin.symbol);
            if let Some(at) = symbol.and_then(|s| Some(s.pins.get(pin.pin)?.position)) {
                let net = self.no_net();
                self.touch(net, at, Item::Pin(pin.symbol, pin.pin));
            }
        }
        if self.wiring.settle() == Settled::Touching {
            self.shared.notes.add(
                Diagnostic::warning(
                    "eagle.sch.nets-touch",
                    "Different nets touch on a sheet and could not be told apart. They may show as one.",
                ),
                format!("{} {}", self.scope.path, self.index + 1).trim(),
            );
        }
        let mut ports = self.open_ports();
        for (net, at) in self.wiring.nameless() {
            self.name_net(net, at, LabelKind::Global);
            for port in ports.remove(&net).unwrap_or_default() {
                self.link_to_port(net, port, at);
            }
        }
        self.write_back();
        // Labels stand where the file has them, on their wires.
        self.sheet.label_offset_ratio = Some(0.0);
        self.sheet
    }

    /// The ports of the module that no visible label leads to, by the net that they are on.
    fn open_ports(&self) -> HashMap<NetId, Vec<String>> {
        let mut open: HashMap<NetId, Vec<String>> = HashMap::new();
        if !self.scope.is_module() {
            return open;
        }
        let labels = self.sheet.labels.iter();
        let led: HashSet<&str> = labels
            .filter(|l| l.kind == LabelKind::Hierarchical)
            .map(|l| l.text.text.as_str())
            .collect();
        for port in self.definition.node.list("ports").map(name) {
            let short = overlined(port);
            if let Some(&net) = self.names.get(&self.scope.net(port))
                && !led.contains(short.as_str())
            {
                open.entry(net).or_default().push(short);
            }
        }
        open
    }

    /// Adds a hidden label that leads to a port of the module, unless its name means another net here.
    fn link_to_port(&mut self, net: NetId, port: String, at: Point) {
        if *self.names.entry(port.clone()).or_insert(net) == net {
            let mut text = Text::new(port, at);
            text.visible = false;
            let label = NetLabel::new(LabelKind::Hierarchical, text);
            self.sheet.labels.push(label);
        }
    }

    /// Gives the items of the sheet the places that the wiring settled on.
    fn write_back(&mut self) {
        let sheet = &mut self.sheet;
        for (wire, settled) in sheet.wires.iter_mut().zip(&self.wiring.wires) {
            wire.points = settled.ends.to_vec();
        }
        for contact in &self.wiring.contacts {
            let place = match contact.item {
                Item::Pin(symbol, pin) | Item::HiddenPin(symbol, pin) => {
                    let symbol = sheet.symbols.get_mut(symbol);
                    symbol.and_then(|s| Some(&mut s.pins.get_mut(pin)?.position))
                }
                Item::Port(symbol, pin) => {
                    let symbol = sheet.sheet_symbols.get_mut(symbol);
                    symbol.and_then(|s| Some(&mut s.pins.get_mut(pin)?.text.position))
                }
                Item::Junction(i) => sheet.junctions.get_mut(i).map(|j| &mut j.position),
                Item::NameLabel(i) | Item::Label(i) => {
                    sheet.labels.get_mut(i).map(|l| &mut l.text.position)
                }
            };
            if let Some(place) = place {
                *place = contact.at;
            }
        }
    }
}

fn name_of_port(node: &Node) -> &str {
    node.attr("port").unwrap_or_default()
}

/// The name of a sheet of a module instance.
pub(super) fn page_name(instance: &str, page: usize) -> String {
    if page == 0 {
        instance.to_owned()
    } else {
        format!("{instance} ({})", page + 1)
    }
}

/// Places the text of a plain label for the model, where a label runs from its point and stands above the wire. The point
/// moves by the size of the text when it is aligned in another way.
fn beside_wire(mut text: Text) -> Text {
    let height = text.style.height as f64;
    let width = text.text.chars().count() as f64 * height * FLAG_LETTER;
    let down = match text.style.v_align {
        VAlign::Bottom => 0.0,
        VAlign::Middle => height / 2.0,
        VAlign::Top => height,
    };
    let (back, turn) = match text.style.h_align {
        HAlign::Left => (0.0, 0.0),
        HAlign::Center => (width / 2.0, 0.0),
        HAlign::Right => (0.0, 180.0),
    };
    let shift = Point::from_f64(-back, -down).rotated(Point::ZERO, text.rotation);
    text.position = text.position + shift;
    text.rotation = ecad_model::geometry::normalize_degrees(text.rotation + turn);
    text.style.h_align = HAlign::Left;
    text.style.v_align = VAlign::Bottom;
    text
}

/// A label with a cross-reference: a flag with its tip on the wire.
fn flag(kind: LabelKind, mut text: Text, turn: Turn) -> NetLabel {
    let height = text.style.height;
    let letters = text.text.chars().filter(|c| !"~{}".contains(*c)).count();
    let width = (letters as f64 * height as f64 * FLAG_LETTER) as Coord;
    let long = width + 2 * height;
    let at = text.position;
    text.rotation = turn.direction(0.0);
    let corner = |x: Coord, y: Coord| (at + Point::new(x, y)).rotated(at, text.rotation);
    let half = height * 3 / 4;
    let corners = [
        at,
        corner(half, half),
        corner(long, half),
        corner(long, -half),
        corner(half, -half),
    ];
    let outline = SchGraphic {
        shape: Shape::Polygon(Polygon::simple(Contour::from_points(&corners))),
        stroke: Stroke {
            width: FLAG_LINE,
            ..Stroke::default()
        },
        fill: Fill::None,
    };
    NetLabel {
        shape: LabelShape::Passive,
        graphics: vec![outline],
        length: Some(long),
        ..NetLabel::new(kind, text)
    }
}
