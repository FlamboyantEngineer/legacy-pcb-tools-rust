//! A page as a sheet of the model.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use ecad_model::Diagnostic;
use ecad_model::geometry::{Fill, Point, Shape, Size};
use ecad_model::schematic::{
    Field, FieldRole, Junction, LabelKind, NetLabel, PageFrame, PinElectrical, SchGraphic,
    SchSymbol, Sheet, Wire as SheetWire,
};

use super::border::{self, ZONE_TEXT};
use super::drawing::Spot;
use super::hierarchy::Scope;
use super::lettering::{self, with_bars};
use super::nets::{Reach, Spelling, hidden_label, members, with_range};
use super::page::{Page, Part, Placed, Wire};
use super::part::{self, Context, shown_texts};
use super::place::{self, Drawn, Paper, Placement};
use super::stream::find;
use super::symbols::Symbol;
use super::title::{date, title_fields};
use super::wires;
use crate::notes::Notes;

/// The property with the names of pins that are connected inside a part.
const JOINED_PINS: &str = "PACK_SHORT";

/// Where a page is in the design.
pub(super) struct Position<'a> {
    pub folder: &'a str,
    pub reach: &'a Reach,
    pub spelling: &'a Spelling,
    /// The uses of the parts of the page where the page is used first.
    pub scope: Option<&'a Scope>,
    /// Ports of this page that a bus above counts through in the other direction.
    pub turned_ports: Option<&'a BTreeSet<String>>,
    /// The number of the page and how many there are.
    pub number: (usize, usize),
}

/// Makes the sheet of a page, without the links of its blocks.
pub(super) fn sheet(
    context: Context<'_>,
    page: &Page,
    position: &Position<'_>,
    notes: &mut Notes,
) -> Sheet {
    let settings = &page.settings;
    let has_paper = settings.width > 0 && settings.height > 0;
    let mut maker = Maker {
        context,
        page,
        position,
        notes,
        sheet: Sheet {
            name: page.name.clone(),
            file_name: file_name(position.folder, &page.name),
            paper: has_paper.then_some(Size {
                width: settings.width,
                height: settings.height,
            }),
            ..Sheet::default()
        },
        lone_places: 0,
        wide_lines: wide_lines(page, position),
        labelled: HashSet::new(),
        unused: HashSet::new(),
    };
    maker.border();
    for item in &page.drawings {
        maker.drawing(item);
    }
    for item in &page.title_blocks {
        maker.title_block(item);
    }
    maker.wires();
    for part in &page.parts {
        maker.part(part);
    }
    for block in &page.blocks {
        maker.block(block);
    }
    for item in &page.supplies {
        maker.supply(item);
    }
    for item in &page.ports {
        maker.port(item, position.reach.port());
    }
    for item in &page.connectors {
        maker.port(item, position.reach.connector(&item.name));
    }
    maker.nets_without_label();
    maker.bus_lines();
    maker.turned_ports();
    maker.sheet
}

fn wide_lines(page: &Page, position: &Position<'_>) -> HashSet<String> {
    if !position.reach.is_root {
        return HashSet::new();
    }
    let joints = page.connectors.iter().chain(&page.ports);
    let lines = joints.flat_map(|j| members(&position.spelling.of(&j.name)));
    lines.map(|line| line.to_uppercase()).collect()
}

/// The name of a sheet: the folder of a page and the page.
pub(super) fn file_name(folder: &str, page: &str) -> String {
    format!("{folder}/{page}")
}

pub(super) struct Maker<'a, 'n> {
    pub context: Context<'a>,
    pub page: &'a Page,
    pub position: &'a Position<'a>,
    pub notes: &'n mut Notes,
    pub sheet: Sheet,
    /// How many places were taken for labels that nothing may touch.
    pub lone_places: i64,
    /// The lines of the buses that go to other topmost pages, in upper case. A label of such a line is as wide as the bus.
    wide_lines: HashSet<String>,
    /// The names of all labels in upper case.
    labelled: HashSet<String>,
    /// Places of pins that no net can join.
    unused: HashSet<Spot>,
}

/// A placed item with the drawing of its symbol.
struct Item {
    drawn: Drawn,
    /// Where its wire meets it.
    spot: Spot,
    texts: Vec<Field>,
    placement: Placement,
}

impl Maker<'_, '_> {
    pub fn point(&self, spot: Spot) -> Point {
        self.context.paper.point(spot)
    }

    pub fn label(&mut self, kind: LabelKind, name: &str, at: Spot) {
        self.label_at(kind, name, self.point(at), Vec::new());
    }

    /// Adds a label with a drawing of its own.
    pub fn label_at(&mut self, kind: LabelKind, name: &str, at: Point, graphics: Vec<SchGraphic>) {
        let name = self.position.spelling.of(name);
        let upper = name.to_uppercase();
        let kind = if kind == LabelKind::Local && self.wide_lines.contains(&upper) {
            LabelKind::Global
        } else {
            kind
        };
        self.labelled.insert(upper);
        self.sheet.labels.push(NetLabel {
            graphics,
            ..hidden_label(kind, name, at)
        });
    }

    fn lost_images(&mut self, count: usize) {
        for _ in 0..count {
            let text = "A picture has a kind that cannot be shown, such as a Windows metafile.";
            let note = Diagnostic::warning("orcad.sch.picture", text);
            self.notes.add(note, &self.page.name);
        }
    }

    fn add_drawn(&mut self, drawn: Drawn) {
        self.sheet.graphics.extend(drawn.graphics);
        self.sheet.texts.extend(drawn.texts);
        self.sheet.images.extend(drawn.images);
        self.lost_images(drawn.lost_images);
    }

    /// The border with its zones, which the page has settings for.
    fn border(&mut self) {
        let settings = &self.page.settings;
        let Some(paper) = self.sheet.paper else {
            return;
        };
        self.sheet.frame = Some(PageFrame {
            border: false,
            title_block: false,
            zones_x: u32::from(settings.columns),
            zones_y: u32::from(settings.rows),
            margin: settings.strip,
            color: None,
            text_height: ZONE_TEXT,
            text_font: None,
        });
        if settings.border {
            let strip = settings.strip.clamp(0, paper.width.min(paper.height) / 4);
            border::draw(
                &mut self.sheet,
                paper,
                strip,
                [settings.columns, settings.rows],
            );
        }
    }

    fn drawing(&mut self, item: &Placed) {
        let Some(symbol) = &item.drawing else {
            return;
        };
        let color = u32::from(item.color);
        let placement = Placement::at(Spot::default());
        let drawn = self.draw(&placement, symbol, color);
        self.add_drawn(drawn);
    }

    fn draw(&self, placement: &Placement, symbol: &Symbol, color: u32) -> Drawn {
        let color = if lettering::color(color).is_some() {
            color
        } else {
            symbol.color
        };
        let (library, paper) = (self.context.library, self.context.paper);
        place::draw(library, paper, placement, &symbol.primitives, color)
    }

    /// A supply, a port, a connector or a title block with the drawing of its symbol.
    fn item(&self, item: &Placed, values: part::Values<'_>) -> Item {
        let symbol = self.context.cache.symbols(&item.symbol).last();
        let corner = item.extent().low;
        let mut placement = Placement::at(corner);
        let mut drawn = Drawn::default();
        let mut spot = item.at;
        if let Some(symbol) = symbol {
            placement = Placement::of(corner, item.orientation, symbol.extent);
            drawn = self.draw(&placement, symbol, u32::from(item.color));
            for pin in &symbol.pins {
                let ends = [pin.outer, pin.inner].map(|s| placement.spot(s));
                spot = ends[0];
                if ends[0] != ends[1] {
                    drawn.graphics.push(SchGraphic {
                        shape: Shape::Line {
                            start: self.point(ends[0]),
                            end: self.point(ends[1]),
                        },
                        stroke: place::stroke(0, 3, u32::from(item.color)),
                        fill: Fill::None,
                    });
                }
            }
        }
        Item {
            drawn,
            spot,
            texts: shown_texts(self.context, corner, &item.shown, values),
            placement,
        }
    }

    fn supply(&mut self, source: &Placed) {
        let values = |name: &str| net_value(source, name);
        let item = self.item(source, &values);
        let kind = self.position.reach.supply(&source.name);
        self.label(kind, &source.name, item.spot);
        self.lost_images(item.drawn.lost_images);
        let position = self.point(item.placement.origin);
        let mut fields = item.texts;
        for field in &mut fields {
            if field.name.eq_ignore_ascii_case("Name") {
                field.role = FieldRole::Value;
            }
        }
        fields.extend(item.drawn.texts.into_iter().map(|text| Field {
            name: String::new(),
            text,
            role: FieldRole::Other,
            show_name: false,
        }));
        self.sheet.symbols.push(SchSymbol {
            value: source.name.clone(),
            lib_id: source.symbol.clone(),
            position,
            rotation: item.placement.rotation(),
            mirror_y: item.placement.is_mirrored,
            graphics: item.drawn.graphics,
            images: item.drawn.images,
            fields,
            power: true,
            unit: 1,
            exclude_from_bom: true,
            exclude_from_board: true,
            ..SchSymbol::default()
        });
    }

    /// A port or an off-page connector: a label with a drawing of its own.
    fn port(&mut self, source: &Placed, kind: LabelKind) {
        let values = |name: &str| net_value(source, name);
        let item = self.item(source, &values);
        let at = self.point(item.spot);
        self.label_at(kind, &source.name, at, item.drawn.graphics);
        let texts = item.drawn.texts.into_iter();
        let texts = texts.chain(item.texts.into_iter().map(|f| f.text));
        self.sheet.texts.extend(texts);
        self.sheet.images.extend(item.drawn.images);
        self.lost_images(item.drawn.lost_images);
    }

    fn title_block(&mut self, source: &Placed) {
        let (number, count) = self.position.number;
        let own = |name: &str| {
            let given = find(&source.properties, name).map(str::to_owned);
            given.filter(|v| !v.is_empty()).or_else(|| {
                let settings = &self.page.settings;
                match name.to_ascii_lowercase().as_str() {
                    "page number" => Some(number.to_string()),
                    "page count" => Some(count.to_string()),
                    "page size" => Some(self.page.size.clone()),
                    "page modify date" => Some(date(settings.modified)),
                    "page create date" => Some(date(settings.created)),
                    "page name" => Some(self.page.name.clone()),
                    "schematic name" => Some(self.position.folder.to_owned()),
                    _ => None,
                }
            })
        };
        let item = self.item(source, &own);
        let title = title_fields(&source.properties, &own);
        self.sheet.title_block.extend(title);
        self.add_drawn(item.drawn);
        let texts = item.texts.into_iter().map(|f| f.text);
        self.sheet.texts.extend(texts);
    }

    fn wires(&mut self) {
        for wire in &self.page.wires {
            let stroke = place::stroke(wire.line_style, wire.line_width, wire.color);
            let points = wire.ends.map(|s| self.point(s)).to_vec();
            let to = if wire.is_bus {
                &mut self.sheet.buses
            } else {
                &mut self.sheet.wires
            };
            to.push(SheetWire { points, stroke });
            for alias in &wire.aliases {
                self.alias(alias, wire.ends);
            }
        }
        for (color, ends) in &self.page.bus_entries {
            self.sheet.bus_entries.push(SheetWire {
                points: ends.map(|s| self.point(s)).to_vec(),
                stroke: place::stroke(0, 3, *color),
            });
        }
        for at in wires::junctions(self.page) {
            self.sheet.junctions.push(Junction {
                position: self.context.paper.point(at),
                diameter: 0,
                color: None,
            });
        }
    }

    /// A net name beside a wire. The label is on the wire and the text where the page has it.
    fn alias(&mut self, alias: &super::page::Alias, ends: [Spot; 2]) {
        self.label(LabelKind::Local, &alias.name, nearest(ends, alias.at));
        let corner = self.point(alias.at);
        let library = self.context.library;
        let mut text = lettering::alias(
            library,
            &alias.name,
            corner,
            alias.font,
            alias.quarter_turns,
        );
        text.style.color = lettering::color(alias.color);
        self.sheet.texts.push(text);
    }

    fn part(&mut self, source: &Part) {
        let mut part = source.clone();
        if let Some(use_of) = self.position.scope.and_then(|s| s.items.get(&part.id)) {
            if !use_of.reference.is_empty() {
                part.reference.clone_from(&use_of.reference);
            }
            if let Some(unit) = part::unit_of(self.context.cache, &part, &use_of.unit) {
                part.unit = unit;
            }
            for (name, value) in &use_of.properties {
                if name.eq_ignore_ascii_case("Value") {
                    part.value.clone_from(value);
                }
                part.properties.push((name.clone(), value.clone()));
            }
        }
        if self.context.cache.symbols(&part.symbol).is_empty() {
            let text = "The file does not have the symbol of a part. It is shown by its pins only.";
            let note = Diagnostic::warning("orcad.sch.symbol-missing", text);
            self.notes.add(note, &part.reference);
        }
        let body = part::placed(self.context, &part);
        self.lost_images(body.lost_images);
        let pins = body.symbol.pins.iter().zip(&body.slots);
        for (_, slot) in pins.filter(|(p, _)| p.electrical == PinElectrical::NoConnect) {
            let placed = part.pins.iter().filter(|p| p.slot == Some(*slot));
            self.unused.extend(placed.map(|p| p.at));
        }
        self.sheet.symbols.push(body.symbol);
        for pin in part.pins.iter().filter(|p| p.is_open) {
            if !wires::has_wire(self.page, 0, pin.at) {
                self.sheet
                    .no_connects
                    .push(self.context.paper.point(pin.at));
            }
        }
    }

    /// Gives every net of the page that no label names the name that netlists have for it, and joins the pins that are
    /// on a net without touching one of its wires.
    fn nets_without_label(&mut self) {
        let page = self.page;
        let mut names: BTreeMap<u32, Vec<String>> = BTreeMap::new();
        for (net, name) in page.nets.iter().filter(|(_, name)| !name.is_empty()) {
            names.entry(*net).or_default().push(name.clone());
        }
        let mut first_wires: BTreeMap<u32, &Wire> = BTreeMap::new();
        for wire in page.wires.iter().filter(|w| !w.is_bus) {
            let first = first_wires.entry(wire.net).or_insert(wire);
            if wire.id < first.id {
                *first = wire;
            }
        }
        for (net, wire) in &first_wires {
            let names = names.entry(*net).or_default();
            if names.is_empty() {
                names.push(format!("N{:05}", wire.id));
            }
            if !names.iter().any(|n| self.is_labelled(n)) {
                self.label(LabelKind::Local, &names[0], wire.ends[0]);
            } else if names.len() > 1 && names.iter().all(|n| self.is_supply(n)) {
                // The first of several supplies names their net, which a global label does here.
                self.label(LabelKind::Global, &names[0], wire.ends[0]);
            }
        }
        self.joined_pins(&names);
        for (net, pins) in pins_by_net(page) {
            let named = names.get(&net).and_then(|n| n.first()).cloned();
            let made = || pins.first.map(|(part, slot)| format!("N{part:05}{slot}"));
            let Some(name) = named.or_else(made) else {
                continue;
            };
            for at in pins.places {
                if !wires::has_wire(page, net, at) && !self.unused.contains(&at) {
                    self.label(LabelKind::Local, &name, at);
                }
            }
        }
    }

    /// Joins the pins that a part says are connected inside it, such as all supply pins of one name.
    fn joined_pins(&mut self, names: &BTreeMap<u32, Vec<String>>) {
        for part in &self.page.parts {
            let Some((symbol, _)) = part::symbol_of(self.context.cache, part) else {
                continue;
            };
            let own = find(&part.properties, JOINED_PINS);
            let Some(groups) = own.or_else(|| find(&symbol.properties, JOINED_PINS)) else {
                continue;
            };
            for group in pin_groups(groups) {
                let slots = symbol
                    .pins
                    .iter()
                    .filter(|p| group.contains(&p.name.as_str()));
                let slots: Vec<usize> = slots.map(|p| p.slot).collect();
                let pins = part.pins.iter();
                let pins = pins.filter(|p| p.slot.is_some_and(|s| slots.contains(&s)));
                let places: BTreeSet<Spot> = pins.map(|p| p.at).collect();
                let Some(name) = places.iter().find_map(|at| self.net_at(names, *at)) else {
                    continue;
                };
                for at in places {
                    if self.net_at(names, at).is_none() {
                        self.label(LabelKind::Local, &name, at);
                    }
                }
            }
        }
    }

    /// The name of the net at a place: that of its wire or of a label there.
    fn net_at(&self, names: &BTreeMap<u32, Vec<String>>, at: Spot) -> Option<String> {
        let mut wires = self.page.wires.iter().filter(|w| !w.is_bus);
        if let Some(wire) = wires.find(|w| wires::meets(w.ends, at)) {
            return names.get(&wire.net)?.first().cloned();
        }
        let point = self.point(at);
        let mut labels = self.sheet.labels.iter();
        let label = labels.find(|l| l.text.position == point)?;
        Some(label.text.text.clone())
    }

    fn is_supply(&self, name: &str) -> bool {
        let mut supplies = self.page.supplies.iter();
        supplies.any(|s| s.name.eq_ignore_ascii_case(name))
            && self.position.reach.supply(name) == LabelKind::Power
    }

    pub fn is_labelled(&self, name: &str) -> bool {
        self.labelled.contains(&with_range(name).to_uppercase())
    }
}

/// The names in a property such as `(VCC,VCC2)(GND,GND2)`, by their parentheses.
fn pin_groups(text: &str) -> Vec<Vec<&str>> {
    let groups = text.split(')').filter_map(|part| part.split_once('('));
    groups
        .map(|(_, names)| names.split(',').map(str::trim).collect())
        .collect()
}

/// The pins of a net that say so.
#[derive(Default)]
struct NetPins {
    places: BTreeSet<Spot>,
    /// The lowest number of a part with the slot of its pin, for the name of a net without wires.
    first: Option<(u32, usize)>,
}

fn pins_by_net(page: &Page) -> BTreeMap<u32, NetPins> {
    let parts = page.parts.iter().map(|p| (p.id, &p.pins));
    let blocks = page.blocks.iter().map(|b| (b.id, &b.pins));
    let mut nets: BTreeMap<u32, NetPins> = BTreeMap::new();
    for (id, pins) in parts.chain(blocks) {
        for pin in pins.iter().filter(|p| p.net != 0) {
            let net = nets.entry(pin.net).or_default();
            net.places.insert(pin.at);
            let own = (id, pin.slot.unwrap_or(0));
            net.first = Some(net.first.map_or(own, |first| first.min(own)));
        }
    }
    nets
}

/// The end of a wire that is nearer to a place. In between, another wire can cross that the label would join.
fn nearest([a, b]: [Spot; 2], to: Spot) -> Spot {
    if a.distance_squared(to) <= b.distance_squared(to) {
        a
    } else {
        b
    }
}

fn net_value(item: &Placed, name: &str) -> Option<String> {
    if name.eq_ignore_ascii_case("Name") {
        return Some(with_bars(&item.name));
    }
    find(&item.properties, name).map(str::to_owned)
}

/// How the page of these settings lies in its sheet.
pub(super) fn paper(page: &Page) -> Paper {
    Paper {
        height: page.settings.height,
    }
}
