//! Symbols: their pins, their drawings and the texts beside them.

use std::collections::{BTreeMap, HashSet};

use ecad_model::Diagnostic;
use ecad_model::geometry::{Coord, Text, mm};
use ecad_model::schematic::{
    Field, FieldRole, Pin, PinDecoration, PinElectrical, SchGraphic, SchSymbol, UnitBody,
};

use super::drawing::{Display, Lettering, Look, Pen, placed_text};
use super::library::{Device, Library, Part, description, name, supplies};
use super::values::{Place, Turn, is_yes, overlined, point, untagged};
use crate::eagle::budget::Budget;
use crate::eagle::tree::Node;
use crate::notes::Notes;

/// Height of pin names and pad names, which is fixed.
const PIN_TEXT: f64 = 1.524;
/// Distance of a pin name from the inner end of its pin.
const NAME_OFFSET: f64 = 2.0;
/// The tenth of an inch that the lengths of pins are multiples of.
const PIN_STEP: Coord = 2_540_000;

/// One gate as drawn at its place.
#[derive(Debug, Default)]
struct Body {
    graphics: Vec<SchGraphic>,
    /// In the order of the pin elements.
    pins: Vec<Pin>,
    letterings: Vec<Lettering>,
}

impl Body {
    fn of(symbol: &Node, gate: &str, device: &Device<'_>, pen: Pen<'_>, notes: &mut Notes) -> Self {
        let drawn = pen.draw(&symbol.children, notes);
        let place = |node: &Node| pin(node, device.pads(gate, name(node)), device, pen.place);
        Self {
            graphics: drawn.graphics,
            pins: symbol.all("pin").map(place).collect(),
            letterings: drawn.letterings,
        }
    }
}

fn pin(node: &Node, pads: &[&str], device: &Device<'_>, place: Place) -> Pin {
    let own = Turn::of(node);
    let full_name = name(node);
    let visible = node.attr("visible").unwrap_or("both");
    let number = match pads {
        // A part without a package has no pads, and its pins only have names.
        [] if device.package().is_none() => full_name.to_owned(),
        [] => String::new(),
        [pad] => (*pad).to_owned(),
        [first, ..] => format!("{first}*{}", pads.len()),
    };
    Pin {
        number,
        pad_numbers: pads.iter().map(|&p| p.to_owned()).collect(),
        name: overlined(untagged(full_name)),
        position: place.point(point(node, "x", "y")),
        direction: place.turn.of_turned(own).direction(0.0),
        length: match node.attr("length") {
            Some("point") => 0,
            Some("short") => PIN_STEP,
            Some("middle") => 2 * PIN_STEP,
            _ => 3 * PIN_STEP,
        },
        electrical: electrical(node, device),
        decoration: match node.attr("function") {
            Some("dot") => PinDecoration::Inverted,
            Some("clk") => PinDecoration::Clock,
            Some("dotclk") => PinDecoration::InvertedClock,
            _ => PinDecoration::Line,
        },
        show_name: matches!(visible, "both" | "pin"),
        show_number: matches!(visible, "both" | "pad") && !pads.is_empty(),
        name_offset: mm(NAME_OFFSET),
        name_size: mm(PIN_TEXT),
        number_size: mm(PIN_TEXT),
        ..Pin::default()
    }
}

fn electrical(node: &Node, device: &Device<'_>) -> PinElectrical {
    match node.attr("direction") {
        Some("nc") => PinElectrical::NoConnect,
        Some("in") => PinElectrical::Input,
        Some("out") => PinElectrical::Output,
        Some("oc") => PinElectrical::OpenCollector,
        Some("pwr") => PinElectrical::PowerIn,
        Some("pas") => PinElectrical::Passive,
        Some("hiz") => PinElectrical::TriState,
        // The pin of a supply symbol draws nothing from the net and feeds nothing into it.
        Some("sup") if device.package().is_none() => PinElectrical::PowerIn,
        Some("sup") => PinElectrical::PowerOut,
        _ => PinElectrical::Bidirectional,
    }
}

/// What the texts of a sheet stand for besides the values of a part: its number, the name of the drawing and so on.
pub(super) trait Values {
    /// The value of a name in capitals. None when nothing gives it one.
    fn value(&self, name: &str) -> Option<String>;
}

/// The words of a text of a sheet or a symbol. None when it stands for a value that nobody gave, which EAGLE does not
/// draw.
pub(super) fn words(
    lettering: &Lettering,
    lookup: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    match lettering.placeholder() {
        None => Some(overlined(&lettering.words)),
        Some(name) => lookup(&name).map(|value| overlined(&value)),
    }
}

/// A gate of a part as it stands on a sheet.
#[derive(Debug, Clone, Copy)]
pub(super) struct Placed<'p, 'a> {
    pub part: &'p Part<'a>,
    pub designator: &'p str,
    /// Index of the gate in the device set.
    pub gate: usize,
    pub instance: &'p Node,
}

impl Placed<'_, '_> {
    /// The symbol. None when the library lacks it.
    pub fn draw(self, look: &Look, sheet: &dyn Values, notes: &mut Notes) -> Option<SchSymbol> {
        let part = self.part;
        let gate = part.device.gates().nth(self.gate)?;
        let symbol = (*part.symbols.get(self.gate)?)?;
        let place = Place::of(self.instance);
        let body = Body::of(symbol, name(gate), &part.device, Pen { look, place }, notes);
        let turn = place.turn;
        let packaged = part.device.package().is_some();
        let mut properties = part.attributes.clone();
        if let Some(text) = description(part.device.set) {
            properties.insert("description".to_owned(), text);
        }
        let mut placed = SchSymbol {
            designator: self.designator.to_owned(),
            value: part.value.clone(),
            lib_id: format!("{}:{}", part.library, part.full_name),
            footprint: part.device.package().map(str::to_owned),
            position: place.at,
            rotation: turn.degrees,
            mirror_y: turn.mirror,
            unit: self.gate as u32 + 1,
            unit_count: part.symbols.len() as u32,
            graphics: body.graphics,
            pins: body.pins,
            properties,
            exclude_from_bom: !packaged,
            exclude_from_board: !packaged,
            power: part.is_supply(),
            ..SchSymbol::default()
        };
        placed.fields = self.fields(name(gate), &body.letterings, look, sheet);
        add_hidden_fields(&mut placed);
        Some(placed)
    }

    /// The pins of a gate that is on no sheet, for the nets that they are on by themselves. `net` names the net of a pin
    /// element.
    pub fn hidden_pins(self, net: impl Fn(&Node) -> Option<String>) -> Vec<Pin> {
        let device = &self.part.device;
        let gate = device.gates().nth(self.gate).map(name).unwrap_or_default();
        let symbol = self.part.symbols.get(self.gate).copied().flatten();
        let at = point(self.instance, "x", "y");
        let hidden = |node: &Node| {
            let own = Pin {
                position: at,
                hidden: true,
                hidden_net: Some(net(node)?),
                ..pin(
                    node,
                    device.pads(gate, name(node)),
                    device,
                    Place::default(),
                )
            };
            Some(own)
        };
        let pins = symbol.into_iter().flat_map(|s| s.all("pin"));
        pins.filter_map(hidden).collect()
    }

    /// The texts of the symbol. A smashed instance has places of its own for its attributes and shows no others.
    fn fields(
        self,
        gate: &str,
        letterings: &[Lettering],
        look: &Look,
        sheet: &dyn Values,
    ) -> Vec<Field> {
        let lookup = |name: &str| self.value(gate, name).or_else(|| sheet.value(name));
        let own: BTreeMap<String, &Node> = self
            .instance
            .all("attribute")
            .map(|a| (name(a).to_uppercase(), a))
            .collect();
        let smashed = is_yes(self.instance, "smashed");
        let mut fields = Vec::new();
        let mut moved = HashSet::new();
        for lettering in letterings {
            let Some(name) = lettering.placeholder() else {
                fields.extend(words(lettering, lookup).map(|w| field("", lettering.with(w))));
                continue;
            };
            if own.contains_key(&name) {
                if moved.insert(name.clone()) {
                    fields.extend(own.get(&name).and_then(|a| shown(&name, a, look, lookup)));
                }
                continue;
            }
            if let Some(words) = words(lettering, lookup) {
                let mut text = lettering.with(words);
                text.visible &= !smashed;
                fields.push(field(&name, text));
            }
        }
        for (name, node) in own.iter().filter(|(name, _)| !moved.contains(*name)) {
            fields.extend(shown(name, node, look, lookup));
        }
        fields
    }

    fn value(self, gate: &str, name: &str) -> Option<String> {
        match name {
            // A gate with a name that EAGLE made up is not told apart on the sheet.
            "NAME" if self.part.symbols.len() > 1 && !gate.contains('$') => {
                Some(format!("{}{gate}", self.designator))
            }
            "NAME" | "PART" => Some(self.designator.to_owned()),
            "GATE" => Some(gate.to_owned()),
            "VALUE" => Some(self.part.value.clone()),
            _ => self.part.attributes.get(name).cloned(),
        }
    }
}

fn field(name: &str, text: Text) -> Field {
    Field {
        role: match name {
            "NAME" => FieldRole::Reference,
            "VALUE" => FieldRole::Value,
            _ => FieldRole::from_name(name),
        },
        name: name.to_owned(),
        text,
        show_name: false,
    }
}

/// An attribute with a place of its own beside the symbol, which counts from the sheet and not from the symbol.
fn shown(
    name: &str,
    node: &Node,
    look: &Look,
    lookup: impl Fn(&str) -> Option<String>,
) -> Option<Field> {
    let own = || node.attr("value").map(str::to_owned);
    let value = lookup(name).or_else(own)?;
    let mut text = placed_text(node, look, point(node, "x", "y"), Turn::of(node));
    let display = Display::of(node);
    text.visible = display != Display::Off && look.show(node);
    text.text = if display == Display::Name {
        name.to_owned()
    } else {
        overlined(&value)
    };
    Some(Field {
        show_name: display == Display::Both,
        ..field(name, text)
    })
}

/// A symbol keeps its designator and its value as fields even where its drawing shows neither.
fn add_hidden_fields(symbol: &mut SchSymbol) {
    let hidden = [
        ("NAME", FieldRole::Reference, symbol.designator.clone()),
        ("VALUE", FieldRole::Value, symbol.value.clone()),
    ];
    for (name, role, value) in hidden {
        if !symbol.fields.iter().any(|f| f.role == role) {
            let mut text = Text::new(value, symbol.position);
            text.visible = false;
            symbol.fields.push(field(name, text));
        }
    }
}

/// The symbols of a library: one for each device set, and one more for each other way that its packages connect the
/// pins. Packages with the same pads share a symbol.
pub(super) fn of_library(library: &Library<'_>, look: &Look, notes: &mut Notes) -> Vec<SchSymbol> {
    let budget = Budget::default();
    let mut symbols = Vec::new();
    for &set in &library.device_sets {
        let mut kinds: Vec<(Device<'_>, Vec<&str>)> = Vec::new();
        for node in set.list("devices") {
            let device = Device::of(set, node);
            let package = device.package();
            match kinds.iter_mut().find(|(d, _)| d.same_pads(&device)) {
                Some((_, others)) => others.extend(package),
                None => kinds.push((device, Vec::new())),
            }
        }
        let several = kinds.len() > 1;
        for (device, others) in kinds {
            let full_name = if several {
                device.full_name("")
            } else {
                name(set).replace(['*', '?'], "")
            };
            symbols.extend(
                library_symbol(library, &device, &full_name, look, &budget, notes).map(|symbol| {
                    SchSymbol {
                        alternate_footprints: others.iter().map(|&o| o.to_owned()).collect(),
                        ..symbol
                    }
                }),
            );
        }
    }
    let nothing = Node::default();
    let unused = Device::of(&nothing, &nothing);
    for (name, node) in library.lone_symbols() {
        let mut symbol = SchSymbol {
            unit_count: 1,
            power: supplies(node.all("pin")),
            ..of_gates(&unused, &[(1, "", node)], name, look, notes)
        };
        symbol
            .properties
            .extend(description(node).map(|d| ("description".to_owned(), d)));
        symbols.push(symbol);
    }
    if budget.is_spent() {
        let note = Diagnostic::warning(
            "eagle.lib.too-large",
            "The library makes too many symbols. Some are left out.",
        );
        notes.add(note, library.name);
    }
    symbols
}

/// The symbol of a device with all its gates. None when the library has none of their symbols, or the budget is
/// spent.
fn library_symbol(
    library: &Library<'_>,
    device: &Device<'_>,
    full_name: &str,
    look: &Look,
    budget: &Budget,
    notes: &mut Notes,
) -> Option<SchSymbol> {
    if !budget.take(device.gates().map(|g| 1 + library.size(g)).sum()) {
        return None;
    }
    let gates: Vec<(u32, &str, &Node)> = (1..)
        .zip(device.gates())
        .filter_map(|(unit, g)| Some((unit, name(g), library.symbol(g.attr("symbol")?)?)))
        .collect();
    if gates.is_empty() {
        return None;
    }
    let mut symbol = of_gates(device, &gates, full_name, look, notes);
    symbol.power = device.package().is_none()
        && supplies(gates.iter().flat_map(|(_, _, node)| node.all("pin")));
    symbol.unit_count = device.gates().count() as u32;
    symbol.footprint = device.package().map(str::to_owned);
    symbol.exclude_from_board = symbol.footprint.is_none();
    symbol.exclude_from_bom = symbol.footprint.is_none();
    symbol.properties = device
        .node
        .list("technologies")
        .next()
        .map(|t| device.attributes(name(t)))
        .unwrap_or_default();
    let text = description(device.set);
    symbol
        .properties
        .extend(text.map(|d| ("description".to_owned(), d)));
    Some(symbol)
}

/// The gates at the origin: the first as the symbol itself, the others beside it.
fn of_gates(
    device: &Device<'_>,
    gates: &[(u32, &str, &Node)],
    full_name: &str,
    look: &Look,
    notes: &mut Notes,
) -> SchSymbol {
    let prefix = device.set.attr("prefix").unwrap_or_default();
    let pen = Pen {
        look,
        place: Place::default(),
    };
    let mut symbol = SchSymbol {
        designator: prefix.to_owned(),
        value: full_name.to_owned(),
        lib_id: full_name.to_owned(),
        ..SchSymbol::default()
    };
    for (i, &(unit, gate, node)) in gates.iter().enumerate() {
        let body = Body::of(node, gate, device, pen, notes);
        if i > 0 {
            // The model has texts for the first unit only. The designator and the value are the same for all.
            let is_own = |l: &Lettering| {
                let name = l.placeholder();
                !matches!(name.as_deref(), Some("NAME" | "VALUE" | "PART" | "GATE"))
            };
            if body.letterings.iter().any(is_own) {
                let text = "Texts of gates after the first one are left out.";
                notes.add(Diagnostic::info("eagle.lib.gate-texts", text), full_name);
            }
            symbol.other_units.push(UnitBody {
                unit,
                graphics: body.graphics,
                pins: body.pins,
            });
            continue;
        }
        symbol.unit = unit;
        symbol.graphics = body.graphics;
        symbol.pins = body.pins;
        let lookup = |name: &str| match name {
            "NAME" | "PART" => Some(prefix.to_owned()),
            "VALUE" => Some(full_name.to_owned()),
            // Only a part on a sheet has a value for it.
            _ => None,
        };
        let fields = body.letterings.iter().filter_map(|l| {
            let words = words(l, lookup)?;
            Some(field(&l.placeholder().unwrap_or_default(), l.with(words)))
        });
        symbol.fields = fields.collect();
    }
    add_hidden_fields(&mut symbol);
    symbol
}
