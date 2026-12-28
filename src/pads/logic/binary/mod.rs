//! The binary schematic of PADS Logic, format version 13: tables for the design, then tables for each sheet.

mod objects;
mod pools;
mod sheet;
mod symbols;

use ecad_model::Diagnostic;
use ecad_model::geometry::Coord;

use std::cell::Cell;

use super::data::{Font, FontChoice, Label, LabelSpot, PinText, Schematic, Settings, Sheet, mils};
use crate::Error;
use crate::notes::Notes;
use pools::{Pool, Pools, Record, SHEET_INDEX};

/// The first bytes, then the version as a short number.
const MAGIC: [u8; 2] = [0x00, 0xFE];
/// Most records that others name by their number. A large design has some hundred thousand.
const MAX_ITEMS: usize = 8_000_000;
/// The version that this reader knows, and those that the format had.
const VERSION: u16 = 13;
const VERSIONS: std::ops::RangeInclusive<u16> = 1..=0x40;

/// Tables of the design.
mod pool {
    pub const STRINGS: usize = 1;
    pub const ATTRIBUTES: usize = 2;
    pub const SETTINGS: usize = 5;
    pub const GROUPS: usize = 6;
    pub const ATTRIBUTE_INDEX: usize = 7;
    pub const NETS: usize = 8;
    pub const FONTS: usize = 19;
}

const SHEET_LEN: usize = 48;
const GROUP_LEN: usize = 24;
const NET_LEN: usize = 88;
const FONT_LEN: usize = 36;

/// Starts a title field among the strings of the design.
const FIELD: &[u8] = b"Field\n";
/// Between the name and the value of a field or an attribute.
const VALUE: char = '\u{1}';

/// The version of a binary schematic, or `None` for another file.
pub(super) fn version(bytes: &[u8]) -> Option<u16> {
    let record = Record(bytes.get(..32)?);
    let version = record.u16(2);
    // Eight zeros and twelve more leave no doubt about a start of only two bytes.
    let zeros = |at: usize, len: usize| record.0.iter().skip(at).take(len).all(|b| *b == 0);
    let found =
        bytes.starts_with(&MAGIC) && VERSIONS.contains(&version) && zeros(8, 8) && zeros(20, 12);
    found.then_some(version)
}

/// Reads a schematic.
pub(super) fn read(bytes: &[u8], notes: &mut Notes) -> Result<Schematic, Error> {
    let version = version(bytes).ok_or(Error::UnknownFormat)?;
    if version != VERSION {
        let what = format!("PADS Logic binary schematic, version {version}");
        return Err(Error::UnsupportedVersion(what));
    }
    let left = Cell::new(MAX_ITEMS);
    let pools = Pools::read(bytes, &left)?;
    let design = Shared::new(&pools);
    let index = pools.design(SHEET_INDEX);
    let sheets = pools.sheets.iter().zip(index.records(SHEET_LEN));
    let sheets = sheets.map(|(tables, record)| sheet(tables, record, &design));
    let sheets = sheets.collect();
    if left.get() == 0 {
        let note = Diagnostic::warning(
            "pads.sch.too-large",
            "The file names the same items too often. The last ones are left out.",
        );
        notes.add(note, "");
    }
    Ok(Schematic {
        generator: "PADS Logic".to_owned(),
        version: version.to_string(),
        settings: settings(pools.design(pool::SETTINGS).whole(), &design),
        fields: title_fields(pools.design(pool::STRINGS)),
        sheets,
        objects: objects::read(pools.rest, notes),
    })
}

/// What all sheets use.
struct Shared<'a> {
    fonts: Vec<Font>,
    nets: Pool<'a>,
    strings: Pool<'a>,
    groups: Pool<'a>,
    attribute_index: Pool<'a>,
    attributes: Pool<'a>,
}

impl<'a> Shared<'a> {
    fn new(pools: &Pools<'a>) -> Self {
        let font = |record: Record<'_>| Font {
            family: record.text(4, 32),
            italic: record.u32(0) & 1 != 0,
            bold: record.u32(0) & 2 != 0,
        };
        Self {
            fonts: pools
                .design(pool::FONTS)
                .records(FONT_LEN)
                .map(font)
                .collect(),
            nets: pools.design(pool::NETS),
            strings: pools.design(pool::STRINGS),
            groups: pools.design(pool::GROUPS),
            attribute_index: pools.design(pool::ATTRIBUTE_INDEX),
            attributes: pools.design(pool::ATTRIBUTES),
        }
    }

    /// Size and font of the pin numbers or names; `fields` has the places of the height, the width and the font.
    fn pin_text(&self, record: Record<'_>, fields: [usize; 3]) -> PinText {
        let [height, width, font] = fields;
        PinText {
            height: record.length(height),
            width: record.short_length(width),
            font: self.font(record.i16(font)),
        }
    }

    /// A label whose place starts at `at`; `look` as in [`Shared::pin_text`].
    fn label(&self, record: Record<'_>, name: &str, at: usize, look: [usize; 3]) -> Label {
        let spot = LabelSpot {
            at: record.offset(at),
            upright: record.upright(at + 4),
            justification: record.u8(at + 6),
        };
        Label {
            place: spot.with_look(&self.pin_text(record, look)),
            name: name.to_owned(),
            hidden: false,
        }
    }

    /// The font by its number. The first is the default font of the design, and so is -1.
    fn font(&self, number: i16) -> FontChoice {
        match usize::try_from(number) {
            Err(_) | Ok(0) => FontChoice::Default,
            Ok(number) => self
                .fonts
                .get(number)
                .cloned()
                .map_or(FontChoice::Default, FontChoice::Named),
        }
    }

    fn net(&self, number: usize) -> Option<Record<'a>> {
        self.nets.get(number, NET_LEN)
    }

    fn net_name(&self, number: usize) -> String {
        self.net(number)
            .map(|net| net.text(24, 56))
            .unwrap_or_default()
    }

    /// The nets of a bus.
    fn members(&self, number: usize) -> Vec<String> {
        let Some(net) = self.net(number) else {
            return Vec::new();
        };
        let count = usize::from(net.u16(18));
        net.index(8)
            .map(|at| self.strings.strings(at, count))
            .unwrap_or_default()
    }

    /// The attributes of a component. Its designator and its part type stand among them without a value.
    fn attributes(&self, group: usize) -> Vec<Option<(String, String)>> {
        let Some(group) = self.groups.get(group, GROUP_LEN) else {
            return Vec::new();
        };
        let (first, count) = (group.u32(0) as usize, usize::from(group.u16(20)));
        let attribute = |offset: Record<'_>| {
            let text = self.attributes.string(offset.u32(0) as usize);
            let (name, value) = text.split_once(VALUE)?;
            Some((name.to_owned(), value.to_owned()))
        };
        let offsets = self.attribute_index.slice(first, count, 4);
        offsets.map(attribute).collect()
    }
}

/// The settings that the drawing needs, in one record.
fn settings(record: Record<'_>, design: &Shared<'_>) -> Settings {
    let length = |at| -> Coord { mils(f64::from(record.u16(at))) };
    let papers = ["A", "B", "C", "D", "E", "A4", "A3", "A2", "A1", "A0"];
    let paper = record.index(80).and_then(|index| papers.get(index));
    Settings {
        paper: paper.copied().unwrap_or_default().to_owned(),
        job: record.text(100, 64),
        bus_width: length(16),
        dot_size: length(56),
        net_name_height: length(72),
        default_font: design.fonts.first().cloned(),
    }
}

/// The title fields among the strings of the design.
fn title_fields(strings: Pool<'_>) -> Vec<(String, String)> {
    let bytes = strings.whole().0;
    let field = |slot: &[u8]| {
        let text = crate::text::decode(slot.strip_prefix(FIELD)?);
        let (name, value) = text.split_once(VALUE)?;
        Some((name.to_owned(), value.to_owned()))
    };
    bytes.split(|b| *b == 0).filter_map(field).collect()
}

fn sheet(tables: &pools::SheetPools<'_>, record: Record<'_>, design: &Shared<'_>) -> Sheet {
    let mut sheet = Sheet {
        number: i64::from(record.u16(8)),
        name: record.text(14, 34),
        ..Sheet::default()
    };
    let library = symbols::Library::read(tables, design);
    sheet::fill(&mut sheet, tables, design, &library);
    sheet.decals = library.used_decals();
    sheet.part_types = library.part_types;
    sheet
}
