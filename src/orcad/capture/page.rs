//! The stream of one page: everything that is placed on it.

use super::drawing::{Extent, Spot};
use super::library::{PageSettings, page_settings};
use super::stream::{Frame, Properties, Reader};
use super::symbols::{self, Shown, Symbol};

const BLOCK: u8 = 12;
const PART: u8 = 13;
const BUS: u8 = 21;
const LIBRARY_PART: u8 = 24;

/// A wire or a bus: one straight line.
#[derive(Debug, Clone, Default)]
pub(super) struct Wire {
    pub id: u32,
    /// The net of the page that it is on.
    pub net: u32,
    pub color: u32,
    pub ends: [Spot; 2],
    pub is_bus: bool,
    pub aliases: Vec<Alias>,
    pub line_width: u32,
    pub line_style: u32,
}

/// The name of a net, written beside a wire.
#[derive(Debug, Clone, Default)]
pub(super) struct Alias {
    pub name: String,
    pub at: Spot,
    pub color: u32,
    pub quarter_turns: u32,
    pub font: usize,
}

/// A pin of a placed part or block.
#[derive(Debug, Clone, Default)]
pub(super) struct PlacedPin {
    /// Its slot in the symbol. `None` when the file counts from nothing.
    pub slot: Option<usize>,
    pub is_open: bool,
    pub at: Spot,
    /// The net of the page that it is on, 0 for none.
    pub net: u32,
}

/// A placed part.
#[derive(Debug, Clone, Default)]
pub(super) struct Part {
    pub id: u32,
    pub library: String,
    /// The name of its symbol in the cache.
    pub symbol: String,
    pub package: String,
    /// Which unit of the package it is, from 0.
    pub unit: usize,
    pub at: Spot,
    pub orientation: u8,
    pub color: u8,
    pub reference: String,
    pub value: String,
    pub properties: Properties,
    pub shown: Vec<Shown>,
    pub pins: Vec<PlacedPin>,
}

/// A hierarchical block: a box that stands for a folder of pages.
#[derive(Debug, Clone, Default)]
pub(super) struct Block {
    pub id: u32,
    pub name: String,
    pub reference: String,
    pub corner: Spot,
    pub orientation: u8,
    pub properties: Properties,
    pub shown: Vec<Shown>,
    /// The box and the names of its pins.
    pub symbol: Symbol,
    pub pins: Vec<PlacedPin>,
}

/// A placed supply, port, off-page connector, title block, mark or drawing.
#[derive(Debug, Clone, Default)]
pub(super) struct Placed {
    /// The net or the port.
    pub name: String,
    pub symbol: String,
    pub at: Spot,
    /// The corners as stored.
    pub corners: [Spot; 2],
    pub orientation: u8,
    pub color: u8,
    pub properties: Properties,
    pub shown: Vec<Shown>,
    /// What a free drawing draws, in page coordinates.
    pub drawing: Option<Symbol>,
}

impl Placed {
    pub fn extent(&self) -> Extent {
        Extent::of(self.corners[0], self.corners[1])
    }
}

/// A page as it is in the file.
#[derive(Debug, Default)]
pub(super) struct Page {
    pub name: String,
    pub size: String,
    pub settings: PageSettings,
    pub properties: Properties,
    pub title_blocks: Vec<Placed>,
    /// Names of the nets of the page, by their number. One net can have several.
    pub nets: Vec<(u32, String)>,
    /// Buses with the nets in them.
    pub bundles: Vec<(u32, Vec<u32>)>,
    pub wires: Vec<Wire>,
    pub parts: Vec<Part>,
    pub blocks: Vec<Block>,
    pub ports: Vec<Placed>,
    pub supplies: Vec<Placed>,
    pub connectors: Vec<Placed>,
    pub bus_entries: Vec<(u32, [Spot; 2])>,
    pub drawings: Vec<Placed>,
    /// Whether the stream was read to its end.
    pub is_whole: bool,
    /// Records that could not be read.
    pub skipped: usize,
}

/// Reads the stream of a page. What comes before a place that cannot be read is kept.
pub(super) fn read_page(r: &mut Reader<'_>) -> Option<Page> {
    let mut page = Page::default();
    let frame = r.frame()?;
    let read = r.inside(&frame, |r, frame| {
        page.properties.clone_from(&frame.properties);
        page.name = r.text()?;
        page.size = r.text()?;
        page.settings = page_settings(r)?;
        page.is_whole = lists(r, &mut page).is_some();
        Some(())
    })?;
    read.read()?;
    page.skipped = r.skipped;
    Some(page)
}

fn lists(r: &mut Reader<'_>, page: &mut Page) -> Option<()> {
    page.title_blocks = placed_list(r, 12)?;
    for _ in 0..r.count()? {
        net_record(r)?;
    }
    for _ in 0..r.count()? {
        let id = net_record(r)?;
        let members = (0..r.count()?).map(|_| r.u32());
        page.bundles.push((id, members.collect::<Option<_>>()?));
    }
    for _ in 0..r.count()? {
        let name = r.text()?;
        page.nets.push((r.u32()?, name));
    }
    page.wires = r.records(wire)?;
    for _ in 0..r.count()? {
        r.record(|r, frame| {
            match frame.kind {
                PART => page.parts.push(part(r, frame)?),
                BLOCK => page.blocks.push(block(r, frame)?),
                _ => return None,
            }
            Some(())
        })?;
    }
    page.ports = placed_list(r, 9)?;
    page.supplies = placed_with_tail(r)?;
    page.connectors = placed_with_tail(r)?;
    check_marks(r)?;
    page.bus_entries = r.records(|r, _| {
        let color = r.u32()?;
        let ends = [Spot::read(r)?, Spot::read(r)?];
        r.skip(8)?;
        Some((color, ends))
    })?;
    page.drawings = placed_list(r, 0)?;
    Some(())
}

/// The number and the name of a net; the name is always empty in older files. Gives the number.
fn net_record(r: &mut Reader<'_>) -> Option<u32> {
    if !r.dialect.is_framed() {
        let id = r.u32()?;
        r.text()?;
        return Some(id);
    }
    r.skip(9)?;
    let id = r.u32()?;
    r.text()?;
    // Colour, style and width of its lines, after an unknown number.
    r.skip(4 * 4)?;
    Some(id)
}

/// Placed items. Older files have `tail` unknown bytes after each; newer ones count these as part of the record.
fn placed_list(r: &mut Reader<'_>, tail: usize) -> Option<Vec<Placed>> {
    r.records(|r, frame| {
        let item = placed(r, frame)?;
        if !r.dialect.is_framed() {
            r.skip(tail)?;
        }
        Some(item)
    })
}

/// Supplies and off-page connectors, which have five bytes behind the record in all versions.
fn placed_with_tail(r: &mut Reader<'_>) -> Option<Vec<Placed>> {
    let mut all = Vec::new();
    for _ in 0..r.count()? {
        all.extend(r.record(placed)?.read());
        r.skip(5)?;
    }
    Some(all)
}

/// Marks of the design rule check with their three texts, which are not kept.
fn check_marks(r: &mut Reader<'_>) -> Option<()> {
    r.records(|r, frame| {
        placed(r, frame)?;
        if !r.dialect.is_framed() {
            for _ in 0..3 {
                r.text()?;
            }
        }
        Some(())
    })?;
    Some(())
}

fn placed(r: &mut Reader<'_>, frame: &Frame) -> Option<Placed> {
    let name = r.string()?;
    r.string()?;
    r.skip_old_filler()?;
    let symbol = r.text()?;
    r.u32()?;
    let (y, x) = (r.i16()?, r.i16()?);
    let (high_y, high_x) = (r.i16()?, r.i16()?);
    let (low_x, low_y) = (r.i16()?, r.i16()?);
    let color = r.u8()?;
    let orientation = r.u8()?;
    r.skip(2)?;
    let shown = symbols::shown_list(r)?;
    let drawing = if r.u8()? == 2 {
        r.record(|r, frame| symbols::drawing(r, frame, false))?
            .read()
    } else {
        None
    };
    let mut at = Spot::new(x, y);
    let first = Spot::new(low_x, low_y);
    let mut second = Spot::new(high_x, high_y);
    if at == Spot::default() {
        // An item that was never moved has its place in the first corner and its size in the second.
        at = first;
        second = first.plus(second);
    }
    Some(Placed {
        name,
        symbol,
        at,
        corners: [first, second],
        orientation,
        color,
        properties: frame.properties.clone(),
        shown,
        drawing,
    })
}

fn wire(r: &mut Reader<'_>, frame: &Frame) -> Option<Wire> {
    let mut wire = Wire {
        id: r.u32()?,
        net: r.u32()?,
        color: r.u32()?,
        ends: [Spot::read(r)?, Spot::read(r)?],
        is_bus: frame.kind == BUS,
        line_width: 3,
        line_style: 5,
        ..Wire::default()
    };
    r.skip(1)?;
    wire.aliases = r.records(|r, _| {
        let at = Spot::read(r)?;
        let color = r.u32()?;
        let quarter_turns = r.u32()? & 3;
        let font = r.u32()? as usize;
        Some(Alias {
            name: r.text()?,
            at,
            color,
            quarter_turns,
            font,
        })
    })?;
    symbols::shown_list(r)?;
    if r.dialect.is_framed() {
        wire.line_width = r.u32()?;
        wire.line_style = r.u32()?;
    }
    Some(wire)
}

fn placed_pin(r: &mut Reader<'_>) -> Option<PlacedPin> {
    let index = r.i16()?;
    let at = Spot::new(r.i16()?, r.i16()?);
    r.u32()?;
    let net = r.u32()?;
    symbols::shown_list(r)?;
    Some(PlacedPin {
        slot: (index.unsigned_abs() as usize).checked_sub(1),
        is_open: index < 0,
        at,
        net,
    })
}

fn part(r: &mut Reader<'_>, frame: &Frame) -> Option<Part> {
    r.string()?;
    let library = r.string()?;
    r.skip_old_filler()?;
    let symbol = r.text()?;
    let id = r.u32()?;
    // A box around the part and its texts.
    r.skip(8)?;
    let at = Spot::new(r.i16()?, r.i16()?);
    let color = r.u8()?;
    let orientation = r.u8()?;
    r.skip(2)?;
    let shown = symbols::shown_list(r)?;
    r.skip(1)?;
    let reference = r.text()?;
    let value = r.string()?;
    r.skip(if r.dialect.is_framed() { 10 } else { 6 })?;
    let pins = r.records(|r, _| placed_pin(r))?;
    let package = r.text()?;
    Some(Part {
        id,
        library,
        symbol,
        package,
        unit: usize::from(r.u16()?),
        at,
        orientation,
        color,
        reference,
        value,
        properties: frame.properties.clone(),
        shown,
        pins,
    })
}

fn block(r: &mut Reader<'_>, frame: &Frame) -> Option<Block> {
    let name = r.string()?;
    r.string()?;
    r.skip_old_filler()?;
    r.text()?;
    let id = r.u32()?;
    r.skip(8)?;
    let corner = Spot::new(r.i16()?, r.i16()?);
    r.skip(1)?;
    let orientation = r.u8()?;
    r.skip(2)?;
    let shown = symbols::shown_list(r)?;
    if r.u8()? != LIBRARY_PART {
        return None;
    }
    let symbol = r.record(symbols::symbol)?.read()?;
    let mut properties = frame.properties.clone();
    let reference;
    if r.dialect.is_framed() {
        // The record has three parts, and the last but one begins with the reference.
        let mut stops = frame.stops.clone();
        stops.sort_unstable();
        let last_but_one = stops.len().checked_sub(2).and_then(|i| stops.get(i));
        if let Some(stop) = last_but_one.filter(|stop| **stop >= r.position()) {
            r.seek(*stop)?;
        }
        reference = r.text()?;
        r.skip(14)?;
    } else {
        reference = r.text()?;
        let value = r.string()?;
        r.string()?;
        let implementation = r.string()?;
        r.string()?;
        properties.push(("Value".to_owned(), value));
        properties.push(("Implementation".to_owned(), implementation));
    }
    Some(Block {
        id,
        name,
        reference,
        corner,
        orientation,
        properties,
        shown,
        symbol,
        pins: r.records(|r, _| placed_pin(r))?,
    })
}

#[cfg(test)]
mod tests {
    use super::super::drawing::Spot;
    use super::super::stream::{Dialect, Reader, Strings};
    use super::{Page, read_page};

    /// A record without properties, with the two lengths that these kinds have in newer files.
    fn record(dialect: Dialect, kind: u8, body: &[u8]) -> Vec<u8> {
        let mut inner = vec![kind, 0, 0];
        if dialect.is_framed() {
            inner.extend([0xFF, 0xE4, 0x5C, 0x39, 0, 0, 0, 0]);
        }
        inner.extend(body);
        for _ in 0..if dialect.is_framed() { 2 } else { 0 } {
            let len = u32::try_from(inner.len()).unwrap();
            let mut outer = vec![kind];
            outer.extend(len.to_le_bytes());
            outer.extend([0; 4]);
            outer.extend(inner);
            inner = outer;
        }
        inner
    }

    fn text(content: &str) -> Vec<u8> {
        let len = u16::try_from(content.len()).unwrap();
        [len.to_le_bytes().as_slice(), content.as_bytes(), &[0]].concat()
    }

    fn numbers(all: &[u32]) -> Vec<u8> {
        all.iter().flat_map(|n| n.to_le_bytes()).collect()
    }

    /// A page with the net `CLK` on one wire that has its name beside it.
    fn page(dialect: Dialect) -> Page {
        let name = record(
            dialect,
            49,
            &[numbers(&[20, 10, 48, 0, 0]), text("CLK")].concat(),
        );
        let mut wire = numbers(&[7, 3, 48, 10, 10, 50, 10]);
        wire.push(0);
        wire.extend([1, 0]);
        wire.extend(name);
        wire.extend([0, 0]);
        if dialect.is_framed() {
            wire.extend(numbers(&[2, 1]));
        }
        let mut body = [text("PAGE1"), text("A"), vec![0; 156]].concat();
        // No title blocks, no net records and no groups, then one named net and one wire.
        body.extend([0, 0, 0, 0, 0, 0, 1, 0]);
        body.extend(text("CLK"));
        body.extend(numbers(&[3]));
        body.extend([1, 0]);
        body.extend(record(dialect, 20, &wire));
        body.extend([0; 7 * 2]);
        let data = record(dialect, 10, &body);
        let strings = Strings::default();
        read_page(&mut Reader::new(&data, &strings, dialect)).unwrap()
    }

    #[test]
    fn older_and_newer_pages_read_the_same() {
        // LG-CAPTURE-1.5
        for dialect in [Dialect::Old, Dialect::Framed] {
            let page = page(dialect);
            assert!(page.is_whole, "{dialect:?}");
            assert_eq!(page.name, "PAGE1");
            assert_eq!(page.nets, [(3, "CLK".to_owned())]);
            let [wire] = page.wires.as_slice() else {
                panic!("{dialect:?} has {} wires", page.wires.len());
            };
            assert_eq!(wire.ends, [Spot::new(10, 10), Spot::new(50, 10)]);
            assert_eq!((wire.net, wire.is_bus), (3, false));
            assert_eq!(wire.aliases[0].name, "CLK");
            assert_eq!(wire.aliases[0].at, Spot::new(20, 10));
        }
    }
}
