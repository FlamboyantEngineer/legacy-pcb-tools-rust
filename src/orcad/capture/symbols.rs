//! Symbols, their pins and packages, from the cache of a design and from the streams of a library.

use std::collections::HashMap;

use super::drawing::{self, Extent, Primitive, Spot};
use super::place::Budget;
use super::stream::{Frame, Properties, Reader};

const PART_CELL: u8 = 6;
const LIBRARY_PART: u8 = 24;
const PACKAGE: u8 = 31;
const DEVICE: u8 = 32;
/// Widest box of a symbol that is taken for one.
const MAX_BOX: i64 = 4000;

/// A property as it is shown beside an item.
#[derive(Debug, Clone, Default)]
pub(super) struct Shown {
    pub name: String,
    /// From the origin of the item, not turned with it.
    pub at: Spot,
    pub quarter_turns: u16,
    pub font: usize,
    pub color: u8,
    pub mode: Mode,
}

/// What of a property is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Mode {
    #[default]
    Hidden,
    Value,
    NameAndValue,
    Name,
}

/// A pin of a symbol.
#[derive(Debug, Clone, Default)]
pub(super) struct SymbolPin {
    pub name: String,
    /// Its place in the list of pins, which the numbers of a package use too.
    pub slot: usize,
    /// The end at the body.
    pub inner: Spot,
    /// The end that wires meet.
    pub outer: Spot,
    pub shape: u16,
    pub electrical: u32,
    pub shown: Vec<Shown>,
}

/// A symbol as drawn in a library.
#[derive(Debug, Clone, Default)]
pub(super) struct Symbol {
    pub kind: u8,
    pub name: String,
    pub properties: Properties,
    pub color: u32,
    pub primitives: Vec<Primitive>,
    pub extent: Extent,
    pub pins: Vec<SymbolPin>,
    pub shown: Vec<Shown>,
    pub show_names: bool,
    pub turn_names: bool,
    pub show_numbers: bool,
    /// The letters of its designators.
    pub prefix: String,
}

/// A physical part: pin numbers for each of its units.
#[derive(Debug, Clone, Default)]
pub(super) struct Package {
    pub name: String,
    /// The library that it was taken from, where a design says it.
    pub library: String,
    pub prefix: String,
    pub footprint: String,
    pub properties: Properties,
    pub devices: Vec<Device>,
    /// The cells behind the devices, where a library says them.
    pub cells: Vec<Cell>,
}

/// One unit of a package.
#[derive(Debug, Clone, Default)]
pub(super) struct Device {
    pub unit: String,
    /// The name of the cell that it is.
    pub cell: String,
    /// Pin numbers by the slot of the pin.
    pub numbers: Vec<Option<String>>,
}

/// A cell of a library: the names of its views.
#[derive(Debug, Clone, Default)]
pub(super) struct Cell {
    pub name: String,
    pub views: Vec<String>,
    pub properties: Properties,
}

/// All symbols and packages of a file. A name can have several revisions.
#[derive(Debug, Default)]
pub(super) struct Cache {
    symbols: HashMap<String, Vec<Symbol>>,
    packages: HashMap<String, Vec<Package>>,
    /// What is left for copies of the symbols on the pages.
    pub budget: Budget,
}

impl Cache {
    pub fn add_symbol(&mut self, symbol: Symbol) {
        if !symbol.name.is_empty() {
            self.symbols
                .entry(symbol.name.clone())
                .or_default()
                .push(symbol);
        }
    }

    pub fn add_package(&mut self, package: Package) {
        if !package.name.is_empty() {
            self.packages
                .entry(package.name.clone())
                .or_default()
                .push(package);
        }
    }

    pub fn symbols(&self, name: &str) -> &[Symbol] {
        self.symbols.get(name).map_or(&[], Vec::as_slice)
    }

    pub fn packages(&self, name: &str) -> &[Package] {
        self.packages.get(name).map_or(&[], Vec::as_slice)
    }
}

/// Reads the list of properties that an item shows.
pub(super) fn shown_list(r: &mut Reader<'_>) -> Option<Vec<Shown>> {
    r.records(|r, _| shown(r))
}

/// Reads the body of one shown property.
pub(super) fn shown(r: &mut Reader<'_>) -> Option<Shown> {
    let name = r.string()?;
    let at = Spot::new(r.i16()?, r.i16()?);
    let font = r.u16()?;
    let (color, mode) = if r.dialect == super::stream::Dialect::First {
        r.skip(1)?;
        (r.u8()?, Mode::Value)
    } else {
        let color = r.u8()?;
        let mode = match r.u16()? >> 8 {
            1 | 4 => Mode::Value,
            2 => Mode::NameAndValue,
            3 => Mode::Name,
            _ => Mode::Hidden,
        };
        if r.u8()? != 0 {
            return None;
        }
        (color, mode)
    };
    Some(Shown {
        name,
        at,
        quarter_turns: font >> 14,
        font: usize::from(font & 0x3FFF),
        color,
        mode,
    })
}

/// A box of four short numbers.
fn extent(r: &mut Reader<'_>) -> Option<Extent> {
    let a = Spot::new(r.i16()?, r.i16()?);
    Some(Extent::of(a, Spot::new(r.i16()?, r.i16()?)))
}

/// Reads the drawing of a symbol: its names, its primitives and its box.
pub(super) fn drawing(r: &mut Reader<'_>, frame: &Frame, with_pins: bool) -> Option<Symbol> {
    let name = r.text()?;
    r.text()?;
    let color = r.u32()?;
    let mut symbol = Symbol {
        kind: frame.kind,
        name,
        properties: frame.properties.clone(),
        color,
        primitives: drawing::primitives(r)?,
        show_names: true,
        show_numbers: true,
        ..Symbol::default()
    };
    if r.dialect.is_framed() {
        // The box is the last thing before the next part of the record.
        let next = frame.stops.iter().filter(|s| **s > r.position()).min();
        if let Some(from) = next.and_then(|stop| stop.checked_sub(8))
            && from >= r.position()
        {
            r.seek(from)?;
            symbol.extent = extent(r)?;
            if symbol.extent.width() > MAX_BOX || symbol.extent.height() > MAX_BOX {
                symbol.extent = Extent::default();
            }
        }
    } else if with_pins || r.dialect != super::stream::Dialect::First {
        symbol.extent = extent(r)?;
    }
    Some(symbol)
}

/// Reads a symbol with its pins.
pub(super) fn symbol(r: &mut Reader<'_>, frame: &Frame) -> Option<Symbol> {
    let mut symbol = drawing(r, frame, true)?;
    for slot in 0..r.count()? {
        if r.peek(1)? == [0] {
            r.skip(1)?;
            continue;
        }
        let pin = r.record(|r, frame| pin(r, frame, slot))?.read();
        symbol.pins.extend(pin);
    }
    symbol.shown = shown_list(r)?;
    if frame.kind == LIBRARY_PART {
        // Some modern files have no such tail.
        let start = r.position();
        if let Some(tail) = frame.stops.get(1).filter(|stop| **stop >= start) {
            r.seek(*tail)?;
        }
        if part_tail(r, &mut symbol).is_none() {
            if !r.dialect.is_framed() {
                return None;
            }
            r.seek(start)?;
        }
    }
    Some(symbol)
}

/// What follows the pins of a part: its model, the letters of its designators, its value and what of its pins shows.
fn part_tail(r: &mut Reader<'_>, symbol: &mut Symbol) -> Option<()> {
    for name in ["Implementation Path", "Implementation"] {
        let value = r.text()?;
        if !value.is_empty() {
            symbol.properties.push((name.to_owned(), value));
        }
    }
    symbol.prefix = r.text()?;
    r.text()?;
    let flags = r.u16()?;
    symbol.show_names = flags & 1 != 0;
    symbol.turn_names = flags & 2 != 0;
    symbol.show_numbers = flags & 4 == 0;
    Some(())
}

fn pin(r: &mut Reader<'_>, frame: &Frame, slot: usize) -> Option<SymbolPin> {
    let mut pin = SymbolPin {
        slot,
        name: r.text()?,
        inner: Spot::read(r)?,
        outer: Spot::read(r)?,
        shape: r.u16()?,
        ..SymbolPin::default()
    };
    r.skip(2)?;
    pin.electrical = r.u32()?;
    let echo = r.peek(1).and_then(|b| b.first());
    if !r.dialect.is_framed() || (echo == Some(&frame.kind) && r.remaining() >= 6) {
        r.skip(4)?;
        pin.shown = shown_list(r)?;
    }
    Some(pin)
}

fn package(r: &mut Reader<'_>, frame: &Frame) -> Option<Package> {
    let name = r.text()?;
    r.text()?;
    let prefix = r.text()?;
    r.text()?;
    let footprint = r.text()?;
    let devices = r.records(|r, frame| {
        if frame.kind != DEVICE {
            return None;
        }
        let unit = r.text()?;
        let cell = r.text()?;
        let mut numbers = Vec::new();
        for _ in 0..r.count()? {
            let has_number = r.peek(2)? != [0xFF, 0xFF];
            numbers.push(if has_number {
                Some(pin_number(r)?)
            } else {
                None
            });
            if !has_number {
                r.skip(2)?;
            }
        }
        Some(Device {
            unit,
            cell,
            numbers,
        })
    })?;
    Some(Package {
        name,
        library: String::new(),
        prefix,
        footprint,
        properties: frame.properties.clone(),
        devices,
        cells: Vec::new(),
    })
}

fn pin_number(r: &mut Reader<'_>) -> Option<String> {
    let number = r.text()?;
    // Says whether the pin is ignored in checks and in a swap group.
    r.skip(1)?;
    Some(number)
}

fn cell(r: &mut Reader<'_>, frame: &Frame) -> Option<Cell> {
    let name = r.text()?;
    r.text()?;
    let views = (0..r.count()?).map(|_| r.text());
    Some(Cell {
        name,
        views: views.collect::<Option<_>>()?,
        properties: frame.properties.clone(),
    })
}

/// Reads the `Cache` stream: four lists of symbols, parts, cells and packages. Gives whether it was read to its end.
pub(super) fn read_cache(r: &mut Reader<'_>, cache: &mut Cache) -> bool {
    let mut read = || {
        if r.u16()? != 0 {
            return None;
        }
        for _ in 0..4 {
            for _ in 0..r.count()? {
                r.text()?;
                for _ in 0..r.count()? {
                    cached(r, cache)?;
                }
            }
        }
        Some(())
    };
    read().is_some()
}

fn cached(r: &mut Reader<'_>, cache: &mut Cache) -> Option<()> {
    let library = r.text()?;
    // When it was made and changed, its type again and a zero.
    r.skip(4 + 4 + 2)?;
    match *r.peek(1)?.first()? {
        PART_CELL => {
            r.record(cell)?;
        }
        PACKAGE => {
            if let Some(mut package) = r.record(package)?.read() {
                package.library = library;
                cache.add_package(package);
            }
        }
        _ => {
            if let Some(symbol) = r.record(symbol)?.read() {
                cache.add_symbol(symbol);
            }
        }
    }
    Some(())
}

/// Reads a stream of the `Symbols` folder of a library: one symbol.
pub(super) fn read_symbol(r: &mut Reader<'_>) -> Option<Symbol> {
    r.record(symbol)?.read()
}

/// Reads a stream of the `Packages` folder: cells, each with its symbols, and one package. The symbols go to the
/// cache; the package is returned and also added there.
pub(super) fn read_package(r: &mut Reader<'_>, cache: &mut Cache) -> Option<Package> {
    let mut cells = Vec::new();
    let mut prefix = String::new();
    for _ in 0..r.count()? {
        let mut cell = r.record(cell)?.read().unwrap_or_default();
        cell.views.clear();
        for _ in 0..r.count()? {
            let Some(mut symbol) = r.record(symbol)?.read() else {
                continue;
            };
            for (name, value) in &cell.properties {
                if super::stream::find(&symbol.properties, name).is_none() {
                    symbol.properties.push((name.clone(), value.clone()));
                }
            }
            if prefix.is_empty() {
                prefix.clone_from(&symbol.prefix);
            }
            cell.views.push(symbol.name.clone());
            cache.add_symbol(symbol);
        }
        cells.push(cell);
    }
    let mut package = r.record(package)?.read()?;
    if package.prefix.is_empty() {
        package.prefix = prefix;
    }
    package.cells = cells;
    cache.add_package(package.clone());
    Some(package)
}

/// Whether the stream of a package has lengths in front of its records. Modern files can hold older ones.
pub(super) fn has_lengths(data: &[u8]) -> bool {
    data.get(7..11) == Some(&[0; 4])
}
