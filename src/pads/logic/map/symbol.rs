//! Parts and their gates as symbols.

use std::borrow::Cow;

use ecad_model::geometry::{Coord, HAlign, Point, Text, normalize_degrees};
use ecad_model::schematic::{Field, FieldRole, Pin, PinElectrical, SchGraphic, SchSymbol};

use super::super::data::{
    Decal, Gate, GatePin, Label, LabelSpot, Part, PartKind, PartType, Piece, PieceKind, PinText,
    Terminal, hidden, mils,
};
use super::Library;
use super::frame::{Frame, Lettering, middle};

/// What a label says for the designator and for the name of the part type.
const REFERENCE: &str = "REF-DES";
const PART_TYPE: &str = "PART-TYPE";

/// A symbol as drawn, before it has a designator.
#[derive(Default)]
pub(super) struct Body {
    pub graphics: Vec<SchGraphic>,
    pub pins: Vec<Pin>,
    /// Texts of the decal, and pin numbers and names that do not stand where the model puts them.
    pub texts: Vec<Text>,
}

/// How the pins of a symbol are labelled.
pub(super) struct PinLook<'a> {
    pub number: &'a PinText,
    pub name: &'a PinText,
    pub hidden: u32,
    /// Number places of the placed part, by the index of the pin.
    pub numbers: &'a [(usize, LabelSpot)],
    /// Whether these places are in sheet directions instead of those of the symbol.
    pub numbers_on_sheet: bool,
}

/// Draws a decal with the pins of a gate.
pub(super) fn body(
    decal: &Decal,
    pins: &[GatePin],
    frame: &Frame,
    look: &PinLook<'_>,
    library: &Library<'_>,
    letters: &Lettering,
) -> Body {
    let mut body = Body {
        graphics: decal
            .pieces
            .iter()
            .flat_map(|p| frame.graphics(p))
            .collect(),
        ..Body::default()
    };
    let texts = decal.texts.iter();
    body.texts
        .extend(texts.map(|t| letters.text(frame, &t.place, &t.text)));
    for (index, terminal) in decal.terminals.iter().enumerate() {
        let unnamed = GatePin {
            number: (index + 1).to_string(),
            kind: 'U',
            ..GatePin::default()
        };
        let pin = pins.get(index).unwrap_or(&unnamed);
        let drawing = PinDrawing {
            terminal,
            index,
            frame: frame.then(&terminal_frame(terminal)),
            look,
            letters,
        };
        drawing.add(pin, library, &mut body);
    }
    body
}

fn terminal_frame(terminal: &Terminal) -> Frame {
    let rotation = if terminal.turned { 90.0 } else { 0.0 };
    Frame::new(terminal.at, rotation, terminal.mirror)
}

struct PinDrawing<'a> {
    terminal: &'a Terminal,
    index: usize,
    frame: Frame,
    look: &'a PinLook<'a>,
    letters: &'a Lettering,
}

impl PinDrawing<'_> {
    /// Adds the pin, the rest of its drawing and those of its labels that the model cannot place.
    fn add(&self, pin: &GatePin, library: &Library<'_>, body: &mut Body) {
        let lead = if let Some(decal) = library.decal(&self.terminal.pin_decal) {
            let mut rest = decal.pieces.clone();
            let lead = take_lead(&mut rest);
            let drawn = rest.iter().flat_map(|p| self.frame.graphics(p));
            body.graphics.extend(drawn);
            lead
        } else {
            standard_lead(&self.terminal.pin_decal)
        };
        let along = if lead == Point::ZERO {
            Point::new(1, 0)
        } else {
            lead
        };
        let look = self.look;
        let mut placed = Pin {
            number: pin.number.clone(),
            pad_numbers: pads(&pin.number),
            name: overbars(&pin.name),
            description: String::new(),
            position: self.frame.origin(),
            direction: self.frame.angle(along),
            length: lead.distance(Point::ZERO).round() as Coord,
            electrical: electrical(pin.kind),
            name_size: self.text_height(look.name),
            number_size: self.text_height(look.number),
            ..Pin::default()
        };
        self.place_name(&mut placed, body);
        self.place_number(&mut placed, body);
        body.pins.push(placed);
    }

    fn text_height(&self, look: &PinText) -> Coord {
        let place = LabelSpot::default().with_look(look);
        self.letters.text(&self.frame, &place, "").style.height
    }

    /// The name is drawn by the model when it stands behind the pin, in line with it.
    fn place_name(&self, pin: &mut Pin, body: &mut Body) {
        if self.look.hidden & hidden::PIN_NAMES != 0 || pin.name.is_empty() {
            return;
        }
        let place = self.terminal.name.with_look(self.look.name);
        let text = self.letters.text(&self.frame, &place, &pin.name);
        let (along, _) = across(pin, text.position);
        let (_, off_axis) = across(pin, middle(&text));
        let forward = !(90.5..=270.5).contains(&pin.direction);
        let toward_body = match text.style.h_align {
            HAlign::Left => forward,
            HAlign::Right => !forward,
            HAlign::Center => false,
        };
        let offset = along.saturating_sub(pin.length);
        let in_line = off_axis.saturating_abs() <= text.style.height / 2;
        if runs_along(pin, &text) && toward_body && in_line && offset > 0 {
            pin.name_offset = offset;
            pin.show_name = true;
        } else {
            body.texts.push(text);
        }
    }

    /// The number is drawn by the model when it stands above the pin.
    fn place_number(&self, pin: &mut Pin, body: &mut Body) {
        if self.look.hidden & hidden::PIN_NUMBERS != 0 || pin.number.is_empty() {
            return;
        }
        let own = self.look.numbers.iter().find(|(i, _)| *i == self.index);
        let spot = own.map_or(self.terminal.number, |(_, spot)| *spot);
        let place = spot.with_look(self.look.number);
        let on_sheet = Frame::moved(self.frame.origin());
        let frame = if own.is_some() && self.look.numbers_on_sheet {
            &on_sheet
        } else {
            &self.frame
        };
        let text = self.letters.text(frame, &place, &pin.number);
        let (along, above) = across(pin, middle(&text));
        let height = text.style.height;
        let is_above = above > 0 && above <= height.saturating_mul(3) / 2;
        if runs_along(pin, &text) && is_above && (0..=pin.length).contains(&along) {
            pin.show_number = true;
        } else {
            body.texts.push(text);
        }
    }
}

/// A pin name with its bar in the notation of the model: `\RD` is `~{RD}` and `R/\W\` is `R/~{W}`. A backslash starts
/// the bar and the next one ends it.
pub(super) fn overbars(name: &str) -> String {
    if !name.contains('\\') || name.contains(['{', '}']) {
        return name.to_owned();
    }
    let part = |(index, part): (usize, &str)| match (index % 2, part) {
        (0, _) | (_, "") => part.to_owned(),
        _ => format!("~{{{part}}}"),
    };
    name.split('\\').enumerate().map(part).collect()
}

/// Whether a text runs in the direction in which the model writes along a pin.
fn runs_along(pin: &Pin, text: &Text) -> bool {
    (pin.direction % 180.0 - text.rotation).abs() < 0.1
}

/// How far a point is along a pin from its outer end, and how far above it: up from a level pin and left of a
/// standing one.
fn across(pin: &Pin, p: Point) -> (Coord, Coord) {
    let local = (p - pin.position).rotated(Point::ZERO, -pin.direction);
    let turned = pin.direction >= 180.0;
    (local.x, if turned { -local.y } else { local.y })
}

/// The pads of a pin whose number is a list such as `1,2,3`.
pub(super) fn pads(number: &str) -> Vec<String> {
    if number.contains(',') {
        let pads = number.split(',').filter(|pad| !pad.is_empty());
        pads.map(str::to_owned).collect()
    } else {
        Vec::new()
    }
}

/// The lead of the pin decals that the program brings along. A library uses them and does not hold them.
fn standard_lead(name: &str) -> Point {
    let (x, y) = match name {
        "PIN" | "PINB" | "PCLK" | "PCLKB" | "PINIEB" | "PINORB" => (200.0, 0.0),
        "PINSHORT" => (100.0, 0.0),
        "PINVRTS" => (0.0, -100.0),
        _ => (0.0, 0.0),
    };
    Point::new(mils(x), mils(y))
}

/// Takes the straight line that starts at the connection point out of the pieces of a pin decal.
fn take_lead(pieces: &mut Vec<Piece>) -> Point {
    for index in 0..pieces.len() {
        let Some(piece) = pieces.get_mut(index) else {
            break;
        };
        if piece.kind != PieceKind::Open || piece.corners.iter().any(|c| c.arc.is_some()) {
            continue;
        }
        if piece.corners.last().is_some_and(|c| c.at == Point::ZERO) {
            piece.corners.reverse();
        }
        let [start, next, ..] = piece.corners.as_slice() else {
            continue;
        };
        let lead = next.at;
        let straight = (lead.x == 0) != (lead.y == 0);
        if start.at != Point::ZERO || !straight {
            continue;
        }
        if piece.corners.len() > 2 {
            piece.corners.remove(0);
        } else {
            pieces.remove(index);
        }
        return lead;
    }
    Point::ZERO
}

/// The type of a pin by its letter. A terminator is passive, and an undefined pin has no type.
pub(super) fn electrical(kind: char) -> PinElectrical {
    match kind.to_ascii_uppercase() {
        'S' => PinElectrical::Output,
        'B' => PinElectrical::Bidirectional,
        'C' => PinElectrical::OpenCollector,
        'O' => PinElectrical::OpenEmitter,
        'T' => PinElectrical::TriState,
        'L' => PinElectrical::Input,
        'Z' => PinElectrical::Passive,
        'P' | 'G' => PinElectrical::PowerIn,
        _ => PinElectrical::Unspecified,
    }
}

/// A designator and the gate or pin behind its last `-` or `.`.
fn split_suffix(reference: &str) -> (&str, &str) {
    match reference.rfind(['-', '.']) {
        Some(at) if at > 0 => {
            let (base, suffix) = reference.split_at(at);
            (base, suffix.get(1..).unwrap_or_default())
        }
        _ => (reference, ""),
    }
}

/// The index of a gate by its letters: A is 0, Z is 25, AA is 26.
fn gate_index(letters: &str) -> Option<usize> {
    let mut index = 0_usize;
    for c in letters.chars() {
        let digit = c
            .is_ascii_uppercase()
            .then(|| usize::from(c as u8 - b'A'))?;
        index = index.checked_mul(26)?.checked_add(digit + 1)?;
    }
    index.checked_sub(1)
}

/// What is known about one placed part.
pub(super) struct Placed<'a> {
    /// The designator without gate or pin.
    pub designator: &'a str,
    /// From 0.
    pub unit: usize,
    pub units: usize,
    pub decal: Option<&'a str>,
    pub pins: Cow<'a, [GatePin]>,
}

/// Finds the gate or the connector pin that a part shows.
pub(super) fn resolve<'a>(part: &'a Part, part_type: &'a PartType) -> Placed<'a> {
    let (base, suffix) = split_suffix(&part.reference);
    let alternate = |gate: &'a Gate| {
        let decals = &gate.decals;
        decals
            .get(part.alternate)
            .or(decals.first())
            .map(String::as_str)
    };
    let pins = part_type.gates.first().map_or(&[][..], |g| &g.pins);
    let unit = pins.iter().position(|pin| pin.number == suffix);
    if part_type.kind == PartKind::Connector && !part_type.variants.is_empty() {
        let variants = &part_type.variants;
        let variant = variants.get(part.alternate).or(variants.first());
        let known = unit.and_then(|unit| pins.get(unit));
        return Placed {
            designator: if suffix.is_empty() {
                &part.reference
            } else {
                base
            },
            unit: unit.unwrap_or(0),
            units: pins.len(),
            decal: variant.map(|v| v.decal.as_str()),
            pins: Cow::Owned(vec![GatePin {
                number: suffix.to_owned(),
                kind: variant.map_or('U', |v| v.kind),
                name: known.map(|pin| pin.name.clone()).unwrap_or_default(),
                swap: 0,
            }]),
        };
    }
    let gates = &part_type.gates;
    let is_connector = matches!(part_type.family.as_str(), "CN" | "CON") && gates.len() == 1;
    if let (true, Some(unit)) = (is_connector, unit) {
        // An old connector: one pin of the gate for each symbol.
        return Placed {
            designator: base,
            unit,
            units: pins.len(),
            decal: gates.first().and_then(alternate),
            pins: Cow::Borrowed(pins.get(unit..=unit).unwrap_or_default()),
        };
    }
    let unit = gate_index(suffix).filter(|&i| i < gates.len());
    let (designator, unit) = match unit {
        Some(unit) if gates.len() > 1 => (base, unit),
        _ => (part.reference.as_str(), 0),
    };
    let gate = gates.get(unit);
    Placed {
        designator,
        unit,
        units: gates.len().max(1),
        decal: gate.and_then(alternate),
        pins: Cow::Borrowed(gate.map_or(&[], |g| &g.pins)),
    }
}

/// The value of an attribute, whatever the case of its name.
pub(super) fn attribute<'a>(list: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let found = list.iter().find(|(key, _)| key.eq_ignore_ascii_case(name));
    found.map(|(_, value)| value.as_str())
}

/// The symbol of a part without its body.
pub(super) fn symbol(part: &Part, part_type: Option<&PartType>, placed: &Placed<'_>) -> SchSymbol {
    let own = &part.attributes;
    let library = part_type.map_or(&[][..], |t| &t.attributes);
    let find = |name| attribute(own, name).or_else(|| attribute(library, name));
    let filled = |name| find(name).filter(|value| !value.trim().is_empty());
    let mut symbol = SchSymbol {
        designator: placed.designator.to_owned(),
        value: filled("Value").unwrap_or(&part.type_name).to_owned(),
        lib_id: part.type_name.clone(),
        footprint: filled("PCB DECAL").map(str::to_owned),
        position: part.at,
        rotation: normalize_degrees(part.rotation),
        mirror_x: part.mirror & 2 != 0,
        mirror_y: part.mirror & 1 != 0,
        unit: u32::try_from(placed.unit).unwrap_or(0).saturating_add(1),
        unit_count: u32::try_from(placed.units).unwrap_or(u32::MAX),
        ..SchSymbol::default()
    };
    for (name, value) in library.iter().chain(own) {
        symbol.properties.insert(name.clone(), value.clone());
    }
    for name in ["description", "datasheet"] {
        if let Some(value) = filled(name) {
            symbol.properties.insert(name.to_owned(), value.to_owned());
        }
    }
    if let Some(part_type) = part_type {
        let family = part_type.family.clone();
        symbol.properties.insert("Logic family".to_owned(), family);
        if let Some(swaps) = swap_groups(&placed.pins) {
            symbol
                .properties
                .insert("Pin swap groups".to_owned(), swaps);
        }
        let swap = part_type.gates.get(placed.unit).map_or(0, |gate| gate.swap);
        if swap != 0 {
            symbol
                .properties
                .insert("Gate swap group".to_owned(), swap.to_string());
        }
    }
    symbol
}

/// The pins that can change places, such as `1: 2 3; 2: 5 6`.
fn swap_groups(pins: &[GatePin]) -> Option<String> {
    let mut groups = std::collections::BTreeMap::<i64, Vec<&str>>::new();
    for pin in pins.iter().filter(|pin| pin.swap != 0) {
        groups.entry(pin.swap).or_default().push(&pin.number);
    }
    let group = |(id, pins): (i64, Vec<&str>)| format!("{id}: {}", pins.join(" "));
    let text: Vec<String> = groups.into_iter().map(group).collect();
    (!text.is_empty()).then(|| text.join("; "))
}

/// The fields of a part at the places of its labels.
pub(super) fn fields(
    part: &Part,
    symbol: &SchSymbol,
    frame: &Frame,
    letters: &Lettering,
) -> Vec<Field> {
    let has_value = attribute(&part.attributes, "Value").is_some();
    let field = |label: &Label| {
        let (role, value, bit) = match label.name.as_str() {
            REFERENCE => (FieldRole::Reference, &part.reference, hidden::REFERENCE),
            PART_TYPE => {
                let role = if has_value {
                    FieldRole::Other
                } else {
                    FieldRole::Value
                };
                (role, &part.type_name, hidden::PART_TYPE)
            }
            // A place that is not used.
            "*" | "" => return None,
            name => (FieldRole::from_name(name), symbol.properties.get(name)?, 0),
        };
        let mut text = letters.text(frame, &label.place, value);
        text.visible = !label.hidden && part.hidden & bit == 0;
        Some(Field {
            name: label.name.clone(),
            text,
            role,
            show_name: false,
        })
    };
    part.labels.iter().filter_map(field).collect()
}

/// A text of the symbol that is no field: it has no name.
pub(super) fn plain_field(text: Text) -> Field {
    Field {
        name: String::new(),
        text,
        role: FieldRole::Other,
        show_name: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backslash_starts_and_ends_a_bar() {
        // LG-PSCH-3.6
        assert_eq!(overbars("\\RESET"), "~{RESET}");
        assert_eq!(overbars("(\\SS\\/PCINT0)PB0"), "(~{SS}/PCINT0)PB0");
        assert_eq!(overbars("A{0}\\"), "A{0}\\");
        assert_eq!(overbars("D7"), "D7");
    }

    #[test]
    fn designators_lose_their_gate() {
        // LG-PSCH-3.1
        assert_eq!(split_suffix("U1-A"), ("U1", "A"));
        assert_eq!(split_suffix("J1-12"), ("J1", "12"));
        assert_eq!(split_suffix("U1.B"), ("U1", "B"));
        assert_eq!(split_suffix("R7"), ("R7", ""));
        let index = |letters| gate_index(letters);
        assert_eq!(
            [index("A"), index("Z"), index("AA"), index("AB")].map(Option::unwrap),
            [0, 25, 26, 27]
        );
        assert_eq!([index(""), index("1"), index("b")], [None; 3]);
    }
}
