//! Turns what a PADS file holds into the model.

mod frame;
mod nets;
mod symbol;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};

use ecad_model::geometry::{Coord, Point, Size, Text, mil, mm};
use ecad_model::schematic::{
    NetRules, PageFrame, Pin, SchImage, SchSymbol, Schematic, Sheet, UnitBody,
};
use ecad_model::{Design, Diagnostic, SourceFormat, SourceInfo};

use super::data::{self, Decal, Drawing, Part, PartKind, PartType, TextItem};
use crate::notes::Notes;
use frame::{Frame, Lettering};
use symbol::{Body, PinLook};

/// Most lines, corners, texts and pins of placed decals. A large design has some hundred thousand.
const MAX_DRAWN: usize = 4_000_000;
/// Distance between the pins of a symbol that has no decal, in mils.
const PIN_PITCH: f64 = 100.0;

/// The border and the title block are drawings of the sheet.
const OWN_FRAME: PageFrame = PageFrame {
    border: false,
    title_block: false,
    zones_x: 0,
    zones_y: 0,
    margin: 0,
    color: None,
    text_height: 0,
    text_font: None,
};

/// Whether a wire that ends at `end` reaches a pin.
pub(super) fn meets(pin: Point, end: Point) -> bool {
    nets::meets(pin, end)
}

/// The pins of a placed part with their numbers, in the order of its gate. `decals` has the one that it shows.
pub(super) fn pin_places(
    part: &Part,
    part_type: &PartType,
    decals: &[Decal],
) -> Vec<(Point, String)> {
    let placed = symbol::resolve(part, part_type);
    let decal = decals
        .iter()
        .find(|decal| Some(decal.name.as_str()) == placed.decal);
    let frame = Frame::new(part.at, part.rotation, part.mirror);
    let terminals = decal.map_or(&[][..], |decal| &decal.terminals);
    let places = terminals.iter().map(|terminal| frame.point(terminal.at));
    places
        .zip(placed.pins.iter().map(|pin| pin.number.clone()))
        .collect()
}

/// The decals and part types of a design by name. Those of the sheet itself come first, since each sheet has a copy.
struct Library<'a> {
    decals: HashMap<&'a str, &'a Decal>,
    part_types: HashMap<&'a str, &'a PartType>,
    /// How many items a decal draws, by its name.
    costs: RefCell<HashMap<String, usize>>,
    /// How many items may still be drawn.
    left: &'a Cell<usize>,
}

impl<'a> Library<'a> {
    fn empty(left: &'a Cell<usize>) -> Self {
        Self {
            decals: HashMap::new(),
            part_types: HashMap::new(),
            costs: RefCell::default(),
            left,
        }
    }

    fn new(own: &'a data::Sheet, all: &'a [data::Sheet], left: &'a Cell<usize>) -> Self {
        let mut library = Self::empty(left);
        for sheet in std::iter::once(own).chain(all) {
            library.add(&sheet.decals, &sheet.part_types);
        }
        library
    }

    fn add(&mut self, decals: &'a [Decal], part_types: &'a [PartType]) {
        for decal in decals {
            self.decals.entry(&decal.name).or_insert(decal);
        }
        for part_type in part_types {
            self.part_types.entry(&part_type.name).or_insert(part_type);
        }
    }

    fn decal(&self, name: &str) -> Option<&'a Decal> {
        self.decals.get(name).copied()
    }

    /// Whether a decal may be drawn once more. A small file can place a large decal very often.
    fn affords(&self, decal: &Decal, notes: &mut Notes) -> bool {
        let mut costs = self.costs.borrow_mut();
        let known = costs.get(&decal.name).copied();
        let cost = known.unwrap_or_else(|| {
            let corners = |decal: &Decal| -> usize {
                let pieces = decal.pieces.iter();
                pieces.map(|piece| piece.corners.len() + 1).sum()
            };
            let terminals = decal.terminals.iter();
            let pins = terminals.map(|t| 1 + self.decal(&t.pin_decal).map_or(0, corners));
            let cost = corners(decal) + decal.texts.len() + pins.sum::<usize>();
            costs.insert(decal.name.clone(), cost);
            cost
        });
        let left = self.left.get().checked_sub(cost);
        self.left.set(left.unwrap_or(0));
        if left.is_none() {
            notes.add(
                Diagnostic::warning(
                    "pads.sch.too-large",
                    "The file has more drawings than can be shown. Some symbols have only their pins.",
                ),
                &decal.name,
            );
        }
        left.is_some()
    }

    /// The decal of a placed gate. Other programs write only one decal of a part type that has several, so one that
    /// does not reach the wire ends gives way to a relative of it that does.
    fn placed_decal(
        &self,
        name: &str,
        pins: &[data::GatePin],
        ends: &PinEnds<'_>,
    ) -> Placement<'a> {
        let own = self.decal(name);
        if ends.places.is_empty() || own.is_some_and(|decal| ends.fit(decal, pins)) {
            return own.map_or(Placement::Missing, Placement::Own);
        }
        let stem = |name: &'a str| name.split('-').next().unwrap_or(name);
        let of_name = name.split('-').next().unwrap_or(name);
        let relatives = self
            .decals
            .iter()
            .filter(|(other, decal)| stem(other) == of_name && ends.fit(decal, pins));
        match (relatives.min_by_key(|(name, _)| **name), own) {
            (Some((_, relative)), _) => Placement::Relative(relative),
            (None, Some(own)) => Placement::Own(own),
            (None, None) => Placement::Missing,
        }
    }

    fn part_type(&self, name: &str) -> Option<&'a PartType> {
        self.part_types.get(name).copied()
    }
}

/// Which decal a placed gate has.
enum Placement<'a> {
    Own(&'a Decal),
    Relative(&'a Decal),
    Missing,
}

/// Where the wires of a sheet end at the pins of one part.
struct PinEnds<'a> {
    frame: Frame,
    places: &'a [(&'a str, Point)],
}

impl PinEnds<'_> {
    /// Whether every wire ends at the pin that it names.
    fn fit(&self, decal: &Decal, pins: &[data::GatePin]) -> bool {
        self.places.iter().all(|(number, end)| {
            let index = pins.iter().position(|pin| pin.number == *number);
            let terminal = index.and_then(|index| decal.terminals.get(index));
            terminal.is_some_and(|t| nets::meets(self.frame.point(t.at), *end))
        })
    }

    /// Pins without a drawing where the wires end, for a part whose decal is not known.
    fn pins(&self, known: &[data::GatePin]) -> Vec<Pin> {
        let mut pins: Vec<Pin> = Vec::new();
        for &(number, position) in self.places {
            if pins.iter().any(|pin| pin.number == number) {
                continue;
            }
            let gate_pin = known.iter().find(|pin| pin.number == number);
            pins.push(Pin {
                number: number.to_owned(),
                pad_numbers: symbol::pads(number),
                name: gate_pin
                    .map(|pin| symbol::overbars(&pin.name))
                    .unwrap_or_default(),
                electrical: symbol::electrical(gate_pin.map_or('U', |pin| pin.kind)),
                position,
                ..Pin::default()
            });
        }
        pins
    }
}

/// The wire ends of a sheet by the reference of the part, with the number of the pin.
fn wire_ends(sheet: &data::Sheet) -> HashMap<&str, Vec<(&str, Point)>> {
    let mut ends: HashMap<&str, Vec<(&str, Point)>> = HashMap::new();
    for wire in sheet.signals.iter().flat_map(|signal| &signal.wires) {
        let places = [
            (&wire.from, wire.corners.first()),
            (&wire.to, wire.corners.last()),
        ];
        for (name, corner) in places {
            if let (Some((part, pin)), Some(&corner)) = (name.rsplit_once('.'), corner) {
                ends.entry(part).or_default().push((pin, corner));
            }
        }
    }
    ends
}

/// A sheet while it is filled.
struct SheetMap<'a, 'n> {
    sheet: Sheet,
    letters: &'a Lettering,
    notes: &'n mut Notes,
    net_name_height: Coord,
    bus_width: Coord,
    dot_size: Coord,
    /// The program writes the places of labels in sheet directions, not in those of the symbol.
    labels_on_sheet: bool,
}

/// The design of a schematic.
pub(super) fn design(file_name: &str, mut source: data::Schematic, notes: &mut Notes) -> Design {
    let letters = Lettering {
        default_font: source.settings.default_font.take(),
    };
    let mut schematic = Schematic {
        net_rules: Some(NetRules::of(SourceFormat::Pads)),
        ..Schematic::default()
    };
    let paper = paper(&source.settings.paper);
    if paper.is_none() {
        notes.add(
            Diagnostic::info("pads.sch.paper", "The paper size is not known."),
            &source.settings.paper,
        );
    }
    let left = Cell::new(MAX_DRAWN);
    let mut hidden_pins = HiddenPins::default();
    for (index, sheet) in source.sheets.iter().enumerate() {
        let library = Library::new(sheet, &source.sheets, &left);
        let mut map = SheetMap {
            sheet: Sheet {
                name: sheet_name(sheet, index),
                file_name: file_name.to_owned(),
                paper,
                title_block: title_block(&source, index),
                frame: Some(OWN_FRAME),
                ..Sheet::default()
            },
            letters: &letters,
            notes: &mut *notes,
            net_name_height: source.settings.net_name_height,
            bus_width: source.settings.bus_width,
            dot_size: source.settings.dot_size,
            labels_on_sheet: source.generator.contains("PULSONIX"),
        };
        map.add_drawings(sheet);
        let pins = map.add_parts(sheet, &library, &mut hidden_pins);
        nets::add(&mut map, sheet, &library, &pins);
        map.add_images(&source.objects, index);
        if let Some(parent) = sheet.parent {
            let mut sheets = source.sheets.iter().enumerate();
            let above = sheets.find(|(_, sheet)| sheet.number == parent);
            let above = above.map_or_else(|| parent.to_string(), |(i, sheet)| sheet_name(sheet, i));
            map.notes.add(
                Diagnostic::info(
                    "pads.sch.hierarchy",
                    "Sheets below other sheets are shown beside them.",
                ),
                format!("{} below {above}", map.sheet.name),
            );
        }
        schematic.sheets.push(map.sheet);
    }
    if let Err(error) = schematic.try_build_instances() {
        let note = Diagnostic::error("pads.sch.instances", error.to_string());
        notes.add(note, "");
    }
    Design {
        source: SourceInfo {
            format: SourceFormat::Pads,
            file_name: file_name.to_owned(),
            version: Some(source.version).filter(|v| !v.is_empty()),
            generator: Some(source.generator).filter(|g| !g.is_empty()),
            ..SourceInfo::default()
        },
        schematic: Some(schematic),
        ..Design::default()
    }
}

fn sheet_name(sheet: &data::Sheet, index: usize) -> String {
    if sheet.name.is_empty() {
        format!("Sheet {}", index + 1)
    } else {
        sheet.name.clone()
    }
}

/// The size of a paper by its name, such as `B` or `A3`, always wider than high.
fn paper(name: &str) -> Option<Size> {
    let inches = |width, height| Size::new(mil(width * 1000.0), mil(height * 1000.0));
    let metric = |width, height| Size::new(mm(width), mm(height));
    Some(match name.trim() {
        "A" => inches(11.0, 8.5),
        "B" => inches(17.0, 11.0),
        "C" => inches(22.0, 17.0),
        "D" => inches(34.0, 22.0),
        "E" => inches(44.0, 34.0),
        "A4" => metric(297.0, 210.0),
        "A3" => metric(420.0, 297.0),
        "A2" => metric(594.0, 420.0),
        "A1" => metric(841.0, 594.0),
        "A0" => metric(1189.0, 841.0),
        _ => return None,
    })
}

/// The title fields with their values, and the common names for those that have one.
fn title_block(source: &data::Schematic, index: usize) -> BTreeMap<String, String> {
    let mut block = BTreeMap::new();
    for (name, value) in &source.fields {
        let common = match name.to_ascii_lowercase().as_str() {
            "title" => "title",
            "revision" | "rev" | "rev:" => "revision",
            "company name" | "company" => "company",
            "drawn date" | "date" => "date",
            "drawing number" => "document_number",
            "drawn by" => "drawn_by",
            _ => "",
        };
        for key in [name.as_str(), common] {
            if !key.is_empty() && !value.is_empty() {
                block.insert(key.to_owned(), value.clone());
            }
        }
    }
    let count = source.sheets.len();
    block.insert("sheet_number".to_owned(), (index + 1).to_string());
    block.insert("sheet_count".to_owned(), count.to_string());
    for (name, value) in [
        ("Sheet Number", (index + 1).to_string()),
        ("Number of Sheets", count.to_string()),
        ("Sheet Size", source.settings.paper.clone()),
        (
            "Sheet Name",
            source
                .sheets
                .get(index)
                .map(|s| sheet_name(s, index))
                .unwrap_or_default(),
        ),
        ("File Name", source.settings.job.clone()),
    ] {
        block.entry(name.to_owned()).or_insert(value);
    }
    block
}

/// Which parts already have their hidden pins: those of a part belong to all its gates.
#[derive(Default)]
struct HiddenPins {
    done: std::collections::HashSet<String>,
}

impl HiddenPins {
    /// The pins of a part that no sheet shows, with their nets.
    fn take(&mut self, part_type: &PartType, symbol: &SchSymbol) -> Vec<Pin> {
        if part_type.signal_pins.is_empty() || !self.done.insert(symbol.designator.clone()) {
            return Vec::new();
        }
        let pin = |(index, (number, net)): (usize, &(String, String))| Pin {
            number: number.clone(),
            hidden: true,
            hidden_net: Some(net.clone()),
            electrical: ecad_model::schematic::PinElectrical::PowerIn,
            // A few nanometres off the grid, so that a wire or a pin at the origin does not touch it.
            position: symbol.position + Point::new(1 + index as Coord, 1),
            ..Pin::default()
        };
        part_type.signal_pins.iter().enumerate().map(pin).collect()
    }
}

impl SheetMap<'_, '_> {
    /// Free texts and drawings, with the values of the title fields.
    fn add_drawings(&mut self, source: &data::Sheet) {
        for text in &source.texts {
            self.add_text(&Frame::moved(Point::ZERO), text);
        }
        for Drawing {
            at, pieces, texts, ..
        } in &source.drawings
        {
            let frame = Frame::moved(*at);
            let shapes = pieces.iter().flat_map(|piece| frame.graphics(piece));
            self.sheet.graphics.extend(shapes);
            for text in texts {
                self.add_text(&frame, text);
            }
        }
    }

    fn add_text(&mut self, frame: &Frame, item: &TextItem) {
        let shown = if item.field {
            let mut fields = self.sheet.title_block.iter();
            let field = fields.find(|(name, _)| name.eq_ignore_ascii_case(item.text.trim()));
            field.map(|(_, value)| value.as_str()).unwrap_or_default()
        } else {
            &item.text
        };
        if !shown.trim().is_empty() {
            let text = self.letters.text(frame, &item.place, shown);
            self.sheet.texts.push(text);
        }
    }

    /// The parts of a sheet. Gives the places of their pins, by names such as `U1-A.3`.
    fn add_parts(
        &mut self,
        source: &data::Sheet,
        library: &Library<'_>,
        hidden_pins: &mut HiddenPins,
    ) -> HashMap<String, Point> {
        let mut places = HashMap::new();
        let ends = wire_ends(source);
        for part in &source.parts {
            let ends = ends.get(part.reference.as_str());
            let ends = PinEnds {
                frame: Frame::new(part.at, part.rotation, part.mirror),
                places: ends.map_or(&[], Vec::as_slice),
            };
            let symbol = self.part(part, library, &ends, hidden_pins);
            for pin in symbol.pins.iter().filter(|pin| !pin.hidden) {
                places.insert(format!("{}.{}", part.reference, pin.number), pin.position);
            }
            self.sheet.symbols.push(symbol);
        }
        places
    }

    fn part(
        &mut self,
        part: &Part,
        library: &Library<'_>,
        ends: &PinEnds<'_>,
        hidden_pins: &mut HiddenPins,
    ) -> SchSymbol {
        let part_type = library.part_type(&part.type_name);
        let unknown = PartType::default();
        let placed = symbol::resolve(part, part_type.unwrap_or(&unknown));
        let mut symbol = symbol::symbol(part, part_type, &placed);
        let frame = ends.frame;
        // Without its part type, the drawing can still have the same name.
        let name = placed.decal.unwrap_or(&part.type_name);
        let placement = library.placed_decal(name, &placed.pins, ends);
        let decal = match placement {
            Placement::Own(decal) => Some(decal),
            Placement::Relative(decal) => {
                let note = Diagnostic::info(
                    "pads.sch.other-decal",
                    "The decal that a part names is not in the file or does not reach its wires. A similar one that does is shown.",
                );
                self.notes
                    .add(note, format!("{}: {name} {}", part.reference, decal.name));
                Some(decal)
            }
            Placement::Missing => {
                self.notes.add(missing_decal(), &part.reference);
                None
            }
        };
        if let Some(decal) = decal.filter(|decal| library.affords(decal, self.notes)) {
            let look = PinLook {
                number: &part.number_look,
                name: &part.name_look,
                hidden: part.hidden,
                numbers: &part.numbers,
                numbers_on_sheet: self.labels_on_sheet,
            };
            let body = symbol::body(decal, &placed.pins, &frame, &look, library, self.letters);
            fill(&mut symbol, body);
        } else {
            symbol.pins = ends.pins(&placed.pins);
        }
        let labels = if self.labels_on_sheet {
            Frame::moved(part.at)
        } else {
            frame
        };
        let fields = symbol::fields(part, &symbol, &labels, self.letters);
        symbol.fields.splice(0..0, fields);
        if let Some(part_type) = part_type {
            symbol.pins.extend(hidden_pins.take(part_type, &symbol));
        }
        symbol
    }

    fn add_images(&mut self, objects: &[data::EmbeddedObject], index: usize) {
        let here = objects
            .iter()
            .filter(|o| o.sheet == index && !o.mime.is_empty());
        let image = |object: &data::EmbeddedObject| SchImage {
            min: object.min,
            max: object.max,
            mime: object.mime.to_owned(),
            data: object.data.clone(),
            ..SchImage::default()
        };
        self.sheet.images.extend(here.map(image));
    }
}

fn missing_decal() -> Diagnostic {
    Diagnostic::warning(
        "pads.sch.missing-decal",
        "The drawing of a symbol is not in the file. Only its pins or its name are shown.",
    )
}

/// Puts a drawn decal into a symbol.
fn fill(symbol: &mut SchSymbol, body: Body) {
    symbol.graphics = body.graphics;
    symbol.pins = body.pins;
    let texts = body.texts.into_iter().filter(|t| !t.text.trim().is_empty());
    symbol.fields.extend(texts.map(symbol::plain_field));
}

/// The design of a library: a symbol for each part type, and for each decal that no part type uses.
pub(super) fn library(
    file_name: &str,
    version: String,
    decals: &[Decal],
    part_types: &[PartType],
    notes: &mut Notes,
) -> Design {
    let letters = Lettering { default_font: None };
    let left = Cell::new(MAX_DRAWN);
    let mut library = Library::empty(&left);
    library.add(decals, part_types);
    let mut symbols = Vec::new();
    for part_type in part_types {
        symbols.push(library_part(part_type, &library, &letters, notes));
    }
    let gates = part_types.iter().flat_map(|t| &t.gates);
    let variants = part_types.iter().flat_map(|t| &t.variants);
    let mut used: std::collections::HashSet<&str> = gates
        .flat_map(|gate| gate.decals.iter().map(String::as_str))
        .chain(variants.map(|v| v.decal.as_str()))
        .collect();
    let terminals = decals.iter().flat_map(|decal| &decal.terminals);
    used.extend(terminals.map(|terminal| terminal.pin_decal.as_str()));
    for decal in decals.iter().filter(|d| !used.contains(d.name.as_str())) {
        if !library.affords(decal, notes) {
            break;
        }
        let mut symbol = SchSymbol {
            lib_id: decal.name.clone(),
            unit: 1,
            unit_count: 1,
            ..SchSymbol::default()
        };
        fill(&mut symbol, unit_body(decal, &[], &library, &letters));
        symbols.push(symbol);
    }
    Design {
        source: SourceInfo {
            format: SourceFormat::Pads,
            file_name: file_name.to_owned(),
            version: Some(version).filter(|v| !v.is_empty()),
            generator: Some("PADS".to_owned()),
            ..SourceInfo::default()
        },
        symbols,
        ..Design::default()
    }
}

/// A decal at the origin with the pins of a gate.
fn unit_body(
    decal: &Decal,
    pins: &[data::GatePin],
    library: &Library<'_>,
    letters: &Lettering,
) -> Body {
    let look = PinLook {
        number: &decal.number_look,
        name: &decal.name_look,
        hidden: decal.hidden,
        numbers: &[],
        numbers_on_sheet: false,
    };
    symbol::body(
        decal,
        pins,
        &Frame::moved(Point::ZERO),
        &look,
        library,
        letters,
    )
}

/// A part type with all its gates.
fn library_part(
    part_type: &PartType,
    library: &Library<'_>,
    letters: &Lettering,
    notes: &mut Notes,
) -> SchSymbol {
    let part = Part {
        type_name: part_type.name.clone(),
        ..Part::default()
    };
    let placed = symbol::resolve(&part, part_type);
    let mut symbol = symbol::symbol(&part, Some(part_type), &placed);
    symbol.designator.clear();
    symbol.footprint = part_type.footprints.first().cloned();
    symbol.alternate_footprints = part_type.footprints.iter().skip(1).cloned().collect();
    symbol.power = matches!(part_type.kind, PartKind::Power | PartKind::Ground);
    let variants = part_type
        .variants
        .iter()
        .map(|v| (v.decal.as_str(), &[][..]));
    let gates = part_type.gates.iter().map(|g| {
        let decal = g.decals.first().map(String::as_str).unwrap_or_default();
        (decal, g.pins.as_slice())
    });
    // Each pin of a connector is a unit with the drawing for its type, as on a sheet.
    let pins = part_type.gates.iter().flat_map(|gate| gate.pins.chunks(1));
    let connector = pins.map(|pin| {
        let kind = pin.first().map(|pin| pin.kind);
        let mut own = part_type.variants.iter();
        let own = own.find(|v| Some(v.kind) == kind);
        let own = own.or(part_type.variants.first());
        (own.map_or("", |v| v.decal.as_str()), pin)
    });
    let has_pins = part_type.gates.iter().any(|gate| !gate.pins.is_empty());
    let units: Vec<(&str, &[data::GatePin])> = match part_type.kind {
        PartKind::Part => gates.collect(),
        PartKind::Connector if part_type.variants.is_empty() => gates.collect(),
        PartKind::Connector if has_pins => connector.collect(),
        PartKind::Connector | PartKind::Ground | PartKind::Power | PartKind::OffPage => {
            variants.collect()
        }
    };
    symbol.unit_count = u32::try_from(units.len().max(1)).unwrap_or(u32::MAX);
    for (index, (name, pins)) in units.into_iter().enumerate() {
        let decal = library.decal(name);
        if decal.is_none() {
            notes.add(
                Diagnostic::info(
                    "pads.lib.missing-decal",
                    "The decal of a part type is not in the file. Its pins are shown on a plain box.",
                ),
                format!("{} {name}", part_type.name).trim(),
            );
        }
        let body = match decal.filter(|decal| library.affords(decal, notes)) {
            Some(decal) => unit_body(decal, pins, library, letters),
            None => box_body(pins),
        };
        if index == 0 {
            fill(&mut symbol, body);
        } else {
            symbol.other_units.push(UnitBody {
                unit: u32::try_from(index + 1).unwrap_or(u32::MAX),
                graphics: body.graphics,
                pins: body.pins,
            });
        }
    }
    symbol
        .pins
        .extend(HiddenPins::default().take(part_type, &symbol));
    symbol
}

/// A box with the pins of a gate on both sides, for a part type without a decal.
fn box_body(pins: &[data::GatePin]) -> Body {
    let rows = pins.len().div_ceil(2).max(1);
    let pitch = mil(PIN_PITCH);
    let half = pitch.saturating_mul(3);
    let top = pitch.saturating_mul(rows as Coord) / 2;
    let corners = [
        (-half, -top),
        (half, -top),
        (half, top),
        (-half, top),
        (-half, -top),
    ];
    let corner = |(x, y)| data::Corner {
        at: Point::new(x, y),
        arc: None,
    };
    let outline = data::Piece {
        kind: data::PieceKind::Closed,
        width: mil(10.0),
        corners: corners.map(corner).to_vec(),
        ..data::Piece::default()
    };
    let pin = |(index, pin): (usize, &data::GatePin)| {
        let (left, row) = (index < rows, index % rows);
        let y = top - pitch / 2 - pitch.saturating_mul(row as Coord);
        let x = half + 2 * pitch;
        Pin {
            number: pin.number.clone(),
            pad_numbers: symbol::pads(&pin.number),
            name: symbol::overbars(&pin.name),
            position: Point::new(if left { -x } else { x }, y),
            direction: if left { 0.0 } else { 180.0 },
            length: 2 * pitch,
            electrical: symbol::electrical(pin.kind),
            show_name: true,
            show_number: true,
            name_offset: pitch / 4,
            name_size: pitch / 2,
            number_size: pitch / 2,
            ..Pin::default()
        }
    };
    Body {
        graphics: Frame::moved(Point::ZERO).graphics(&outline),
        pins: pins.iter().enumerate().map(pin).collect(),
        texts: Vec::<Text>::new(),
    }
}
