//! Hierarchical blocks, and the buses that go into them.
//!
//! The program joins the first line of a bus with the first line of the port that it meets. The model joins the lowest
//! with the lowest, so a bus that counts up at a port that counts down is joined line by line here.

use std::collections::BTreeSet;

use ecad_model::geometry::{Point, Size, Stroke, Text};
use ecad_model::schematic::{LabelKind, LabelShape, NetLabel, SheetSymbol};

use super::drawing::{Extent, Spot};
use super::lettering::{self, Purpose};
use super::nets::{Spelling, counts_down, hidden_label, members, members_in_order};
use super::page::{Block, Page, PlacedPin};
use super::part::shown_texts;
use super::place::Placement;
use super::sheet::Maker;
use super::stream::find;
use super::symbols::SymbolPin;
use super::wires;

/// Most labels of one page that stand alone. As a distance in nanometres it is less than a step of the grid.
const MAX_LONE_PLACES: i64 = 20_000;

/// How the box of a block lies on the page.
fn placement(block: &Block) -> Placement {
    Placement::of(block.corner, block.orientation, block.symbol.extent)
}

/// The pins of a block with the places where wires meet them.
fn pins(block: &Block) -> Vec<(&SymbolPin, Spot)> {
    let placement = placement(block);
    let pins = block.symbol.pins.iter().enumerate().map(|(index, pin)| {
        let is_same = |p: &&PlacedPin| p.slot == Some(pin.slot);
        let placed = block.pins.iter().find(is_same);
        let placed = placed.or_else(|| block.pins.get(index).filter(|p| p.slot.is_none()));
        let at = placed.map_or_else(|| placement.spot(pin.outer), |p| p.at);
        (pin, at)
    });
    pins.collect()
}

/// The bus that meets a port and counts in the other direction.
fn turned_bus(page: &Page, spelling: &Spelling, port: &str, at: Spot) -> Option<String> {
    let is_down = counts_down(port)?;
    let mut buses = page.wires.iter().filter(|w| w.is_bus);
    let net = buses.find(|w| wires::meets(w.ends, at))?.net;
    let names = page.nets.iter().filter(|(id, _)| *id == net);
    let mut names = names.map(|(_, name)| spelling.of(name));
    names.find(|name| counts_down(name).is_some_and(|d| d != is_down))
}

/// The ports of a block that meet a bus which counts in the other direction.
pub(super) fn turned_ports(page: &Page, spelling: &Spelling, block: &Block) -> BTreeSet<String> {
    let ports = pins(block).into_iter().filter_map(|(pin, at)| {
        let name = spelling.of(&pin.name);
        turned_bus(page, spelling, &name, at).map(|_| name)
    });
    ports.collect()
}

impl Maker<'_, '_> {
    /// Draws a block as a sheet symbol, without the file that it stands for.
    pub fn block(&mut self, block: &Block) {
        let extent = block.symbol.extent;
        let placement = placement(block);
        let corners = [extent.low, extent.high].map(|s| placement.spot(s));
        let turned = Extent::of(corners[0], corners[1]);
        let [low, high] = [turned.low, turned.high].map(|s| self.point(s));
        let values = |name: &str| {
            let is = |other: &str| name.eq_ignore_ascii_case(other);
            if is("Reference") || is("Part Reference") {
                return Some(block.reference.clone());
            }
            if is("Value") && !block.name.is_empty() {
                return Some(block.name.clone());
            }
            let own = find(&block.properties, name);
            let own = own.or_else(|| find(&block.symbol.properties, name));
            own.map(str::to_owned)
        };
        let shown = shown_texts(self.context, block.corner, &block.shown, &values);
        let mut texts = shown.into_iter().map(|f| f.text);
        let hidden = |content: &str| {
            let mut text = Text::new(content, low);
            text.visible = false;
            text
        };
        let name = [&block.name, &block.reference];
        let name = name.into_iter().find(|n| !n.is_empty());
        let name = name.cloned().unwrap_or_default();
        let name_text = texts.next().unwrap_or_else(|| hidden(&name));
        let file_text = texts.next().unwrap_or_else(|| hidden(""));
        self.sheet.texts.extend(texts);
        let pins = self.block_pins(block, turned);
        self.sheet.sheet_symbols.push(SheetSymbol {
            position: low,
            size: Size {
                width: high.x - low.x,
                height: low.y - high.y,
            },
            name,
            uid: Some(block.id.to_string()),
            pins,
            stroke: Stroke {
                color: lettering::color(block.symbol.color),
                ..Stroke::default()
            },
            name_text: Some(name_text),
            file_text: Some(file_text),
            ..SheetSymbol::default()
        });
    }

    fn block_pins(&mut self, block: &Block, turned: Extent) -> Vec<NetLabel> {
        let height = lettering::pin_text_height(self.context.library, Purpose::PinName);
        let spelling = self.position.spelling;
        let mut labels = Vec::new();
        for (pin, at) in pins(block) {
            let name = spelling.of(&pin.name);
            let mut position = self.point(at);
            if let Some(bus) = turned_bus(self.page, spelling, &name, at) {
                // Beside the bus, so that the model does not join the two by itself.
                position = self.lone_place(position);
                let lines = members_in_order(&bus);
                for (line, port) in lines.into_iter().zip(members_in_order(&name)) {
                    let place = self.lone_place(position);
                    self.label_at(LabelKind::Local, &line, place, Vec::new());
                    labels.push(hidden_label(LabelKind::SheetPin, port, place));
                }
            }
            let mut label = hidden_label(LabelKind::SheetPin, name, position);
            label.text.visible = true;
            label.text.style.height = height;
            label.text.rotation = inwards(turned, at);
            label.shape = shape(pin.electrical);
            labels.push(label);
        }
        labels
    }

    /// A place near another that no pin or wire has, so that only its name joins a label there.
    fn lone_place(&mut self, near: Point) -> Point {
        if self.lone_places < MAX_LONE_PLACES {
            self.lone_places += 1;
        }
        let far = self.lone_places;
        Point::new(near.x.saturating_add(far), near.y.saturating_add(far))
    }

    /// Names the lines of the buses on a page with blocks. The netlist prefers these names to those of the pages behind
    /// the blocks.
    pub fn bus_lines(&mut self) {
        if self.page.blocks.is_empty() {
            return;
        }
        for bus in self.page.wires.iter().filter(|w| w.is_bus) {
            for alias in &bus.aliases {
                let name = self.position.spelling.of(&alias.name);
                for line in members(&name) {
                    if !self.is_labelled(&line) && self.lone_places < MAX_LONE_PLACES {
                        let place = self.lone_place(self.point(bus.ends[0]));
                        self.label_at(LabelKind::Local, &line, place, Vec::new());
                    }
                }
            }
        }
    }

    /// Gives each line of a port a label of its own when the bus above is joined line by line.
    pub fn turned_ports(&mut self) {
        for port in self.position.turned_ports.into_iter().flatten() {
            for line in members(port) {
                let place = self.lone_place(self.point(Spot::default()));
                self.label_at(LabelKind::Hierarchical, &line, place, Vec::new());
            }
        }
    }
}

/// The direction in degrees from a pin at the edge of a block into the block.
fn inwards(block: Extent, at: Spot) -> f64 {
    let sides = [
        (at.x - block.low.x, 0.0),
        (block.high.x - at.x, 180.0),
        (at.y - block.low.y, 270.0),
        (block.high.y - at.y, 90.0),
    ];
    let nearest = sides.into_iter().min_by_key(|(distance, _)| *distance);
    nearest.map_or(0.0, |(_, direction)| direction)
}

fn shape(electrical: u32) -> LabelShape {
    match electrical {
        0 => LabelShape::Input,
        1 => LabelShape::Bidirectional,
        2 | 3 | 6 => LabelShape::Output,
        5 => LabelShape::TriState,
        _ => LabelShape::Passive,
    }
}
