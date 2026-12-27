//! Where the tables of a binary board are.
//!
//! The file starts with a directory that has the number of records and the size of each table, but not its place. The
//! tables follow in a fixed order, so the place of one is the sum of the sizes before it. Three groups of tables are
//! written page by page and have their sizes in a list of pages instead.

use std::cell::Cell;
use std::ops::Range;

use ecad_model::{Coord, Point};

use crate::Error;

/// The bytes before the directory.
const HEAD: usize = 6;
/// The size of one entry of the directory.
const ENTRY: usize = 16;
/// The size of one entry of the lists of pages.
const PAGE: usize = 12;
/// The size of what comes before the first table: the end of the table that describes the view of the program.
const SETUP: usize = 12;
/// The last table that is counted in the directory alone, before those that are written in pages.
const LAST_FLAT: usize = 29;
/// The tables that are written in pages, in the order of their lists of pages.
const PAGED_LISTS: [usize; 8] = [65, 66, 45, 46, 47, 48, 41, 42];
/// The table with the lists of pages at its end.
const PAGE_LISTS: usize = 26;
/// The table with the layers, and the bytes before its first record.
const LAYERS: (usize, usize) = (69, 12);
/// The highest number of a table that is read.
const TABLES: usize = 70;

/// The first and the last version whose tables are in this order.
const VERSIONS: std::ops::RangeInclusive<u16> = 0x2017..=0x2027;
/// The versions that sample files were read of.
const TESTED: [u16; 5] = [0x2021, 0x2022, 0x2025, 0x2026, 0x2027];

/// The bytes of one record. A number past its end is 0, so that a record of an older version has no special case.
#[derive(Debug, Clone, Copy)]
pub(super) struct Row<'a>(&'a [u8]);

impl Row<'_> {
    fn bytes<const N: usize>(self, at: usize) -> [u8; N] {
        let end = at.saturating_add(N);
        let found = self.0.get(at..end).and_then(|b| b.try_into().ok());
        found.unwrap_or([0; N])
    }

    pub fn byte(self, at: usize) -> u8 {
        self.0.get(at).copied().unwrap_or(0)
    }

    pub fn half(self, at: usize) -> u16 {
        u16::from_le_bytes(self.bytes(at))
    }

    pub fn word(self, at: usize) -> u32 {
        u32::from_le_bytes(self.bytes(at))
    }

    pub fn int(self, at: usize) -> i32 {
        i32::from_le_bytes(self.bytes(at))
    }

    pub fn float(self, at: usize) -> f32 {
        f32::from_le_bytes(self.bytes(at))
    }

    /// A number that counts or points: `None` below zero.
    pub fn index(self, at: usize) -> Option<usize> {
        usize::try_from(self.int(at)).ok()
    }

    /// The text up to the first zero, in at most `size` bytes.
    pub fn text(self, at: usize, size: usize) -> String {
        let bytes = self.0.get(at..).unwrap_or_default();
        let bytes = bytes.get(..size).unwrap_or(bytes);
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        let bytes = bytes.get(..end).unwrap_or_default();
        crate::text::decode(bytes)
    }

    pub fn len(self) -> usize {
        self.0.len()
    }

    /// A length in nanometres.
    pub fn length(self, at: usize) -> Coord {
        nanometres(i64::from(self.int(at)))
    }

    /// A place in nanometres, as it is written.
    pub fn point(self, at: usize) -> Point {
        Point::new(self.length(at), self.length(at.saturating_add(4)))
    }

    /// An angle in degrees.
    pub fn angle(self, at: usize) -> f64 {
        degrees(self.int(at))
    }
}

/// The unit of the file is 2/3 nm.
fn nanometres(units: i64) -> Coord {
    let doubled = units.saturating_mul(2);
    (doubled + doubled.signum()) / 3
}

/// Angles count 1 800 000 to the degree.
pub(super) fn degrees(units: i32) -> f64 {
    f64::from(units) / 1_800_000.0
}

/// One table: where it starts and its records.
#[derive(Debug, Clone, Default)]
struct Table {
    start: usize,
    count: usize,
    stride: usize,
    /// How many records its owners can still ask for. Each record has one owner, so a file that asks for all of them
    /// again and again is damaged.
    left: Cell<usize>,
}

/// A binary board with the places of its tables.
#[derive(Debug)]
pub(super) struct Sections<'a> {
    bytes: &'a [u8],
    pub version: u16,
    tables: Vec<Table>,
    /// The number of the last copper layer.
    pub copper: i32,
    /// The origin of the user. Every place in the file is counted from another point.
    pub origin: Point,
}

/// One entry of the directory: the number of records and the bytes.
#[derive(Debug, Clone, Copy)]
struct Entry {
    count: usize,
    size: usize,
}

fn size(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// The version of a binary board.
pub(super) fn version(bytes: &[u8]) -> Option<u16> {
    let version = Row(bytes.strip_prefix(&[0x00, 0xFF])?).half(0);
    // Every version so far is a year with the digits of a decimal number.
    (version >> 8 == 0x20 && directory(bytes).is_some()).then_some(version)
}

/// The directory, when it is as long as that of a board.
fn directory(bytes: &[u8]) -> Option<Vec<Entry>> {
    let slots = size(Row(bytes).word(26));
    if !(TABLES..=256).contains(&slots) || bytes.len() < HEAD + slots * ENTRY {
        return None;
    }
    let entry = |slot: usize| {
        let row = Row(bytes.get(HEAD + slot * ENTRY..)?);
        Some(Entry {
            count: size(row.word(4)),
            size: size(row.word(8)),
        })
    };
    (0..slots).map(entry).collect()
}

/// The size of a record of a table that is written in pages.
fn paged_stride(table: usize, version: u16) -> usize {
    let first = version == 0x2017;
    let early = version <= 0x2019;
    match table {
        41 => 180 + 8 * usize::from(!first),
        42 => 80,
        45 => 116 + 8 * usize::from(!first),
        46 => 32 + 8 * usize::from(!early),
        47 => 24,
        48 if early => 48,
        48 if version <= 0x2022 => 856,
        48 => 864,
        66 if version > 0x2022 => 280,
        65 | 66 => 28,
        _ => 0,
    }
}

impl<'a> Sections<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self, Error> {
        let version = version(bytes).ok_or(Error::UnknownFormat)?;
        if !VERSIONS.contains(&version) {
            return Err(Error::UnsupportedVersion(format!("{version:04X}")));
        }
        let directory =
            directory(bytes).ok_or_else(|| Error::damaged("the directory of the tables"))?;
        let mut place = Placer {
            bytes,
            version,
            tables: vec![Table::default(); TABLES],
            next: HEAD + directory.len() * ENTRY,
            directory,
        };
        let setup = Row(bytes
            .get((place.next + place.entry(2).size).saturating_sub(SETUP)..)
            .unwrap_or_default());
        place.tables();
        let sections = Self {
            bytes,
            version,
            tables: place.tables,
            copper: setup.int(16),
            origin: setup.point(60),
        };
        // The layers come last. Their names are readable only when the sizes of all other tables were right.
        let first = sections.row(LAYERS.0, 1).text(0, 24);
        if sections.count(LAYERS.0) < 2 || first.is_empty() || first.contains(char::is_control) {
            return Err(Error::damaged("the table of the layers"));
        }
        Ok(sections)
    }

    /// Whether files of this version were read before.
    pub fn is_tested(&self) -> bool {
        TESTED.contains(&self.version)
    }

    /// The number of records of a table that are in the file.
    pub fn count(&self, table: usize) -> usize {
        self.tables.get(table).map_or(0, |t| t.count)
    }

    /// One record. It is empty when the table is shorter.
    pub fn row(&self, table: usize, index: usize) -> Row<'a> {
        let bytes = self.tables.get(table).and_then(|t| {
            let start = t.stride.checked_mul(index).filter(|_| index < t.count)?;
            self.bytes.get(t.start + start..t.start + start + t.stride)
        });
        Row(bytes.unwrap_or_default())
    }

    /// The places of the records that one owner has, as far as the table goes.
    pub fn run(&self, table: usize, first: Option<usize>, count: Option<usize>) -> Range<usize> {
        let (Some(first), Some(count), Some(table)) = (first, count, self.tables.get(table)) else {
            return 0..0;
        };
        let count = count
            .min(table.count.saturating_sub(first))
            .min(table.left.get());
        table.left.set(table.left.get() - count);
        first..first + count
    }

    /// The records of a table.
    pub fn rows(&self, table: usize) -> impl Iterator<Item = Row<'a>> {
        (0..self.count(table)).map(move |i| self.row(table, i))
    }

    /// The bytes of a table that has no records of one size.
    pub fn whole(&self, table: usize) -> Row<'a> {
        let bytes = self.tables.get(table).and_then(|t| {
            let size = t.stride.saturating_mul(t.count);
            self.bytes.get(t.start..t.start.saturating_add(size))
        });
        Row(bytes.unwrap_or_default())
    }

    /// The bytes from the word before a record of the table with the layers, which has the type of the layer.
    pub fn before(&self, table: usize, index: usize) -> Row<'a> {
        let start = self.tables.get(table).and_then(|t| {
            let start = t.start.checked_add(t.stride.checked_mul(index)?)?;
            start.checked_sub(4)
        });
        Row(start.and_then(|s| self.bytes.get(s..)).unwrap_or_default())
    }

    /// A place in the coordinates of the user.
    pub fn place(&self, row: Row<'_>, at: usize) -> Point {
        row.point(at) - self.origin
    }
}

/// Puts one table after the other.
struct Placer<'a> {
    bytes: &'a [u8],
    version: u16,
    directory: Vec<Entry>,
    tables: Vec<Table>,
    next: usize,
}

impl Placer<'_> {
    fn entry(&self, table: usize) -> Entry {
        let none = Entry { count: 0, size: 0 };
        self.directory.get(table).copied().unwrap_or(none)
    }

    /// Puts the next table and keeps as many of its records as are in the file.
    fn put(&mut self, table: usize, entry: Entry) {
        let stride = entry.size.checked_div(entry.count).unwrap_or(0);
        let left = self.bytes.len().saturating_sub(self.next);
        let fit = left.checked_div(stride).unwrap_or(0);
        if let Some(slot) = self.tables.get_mut(table) {
            *slot = Table {
                start: self.next,
                count: entry.count.min(fit),
                stride,
                left: Cell::new(entry.count.min(fit).saturating_mul(8)),
            };
        }
        self.next = self.next.saturating_add(entry.size);
    }

    fn put_flat(&mut self, tables: impl IntoIterator<Item = usize>) {
        for table in tables {
            self.put(table, self.entry(table));
        }
    }

    fn put_paged(&mut self, table: usize, counts: &[(usize, usize)]) {
        let count = counts.iter().find(|(t, _)| *t == table).map_or(0, |c| c.1);
        let size = count.saturating_mul(paged_stride(table, self.version));
        self.put(table, Entry { count, size });
    }

    fn tables(&mut self) {
        self.put_flat(2..=LAST_FLAT);
        let counts = self.page_counts();
        for table in [41, 42, 45, 46, 47, 48] {
            self.put_paged(table, &counts);
        }
        // Table 49 has one more word for each record of table 46 that is in use.
        let extra = self.in_use(46).saturating_mul(4);
        self.put(49, whole(self.entry(49).size));
        self.next = self.next.saturating_add(extra);
        self.put_flat([51, 50]);
        self.put_flat(52..=64);
        self.put_paged(65, &counts);
        self.put_paged(66, &counts);
        self.put_flat([67, 68]);
        self.next = self.next.saturating_add(LAYERS.1);
        self.put_flat([LAYERS.0]);
    }

    /// The number of records in the pages of each table that is written so.
    fn page_counts(&self) -> Vec<(usize, usize)> {
        let more = (self.directory.len() > 74).then_some(74);
        let lists = || PAGED_LISTS.into_iter().chain(more);
        let pages = lists().fold(0_usize, |sum, t| sum.saturating_add(self.entry(t).size));
        let end = self
            .tables
            .get(PAGE_LISTS)
            .map_or(0, |t| t.start.saturating_add(self.entry(PAGE_LISTS).size));
        let mut at = end.saturating_sub(pages.saturating_mul(PAGE));
        let mut counts = Vec::new();
        for table in lists() {
            let size = self.entry(table).size.saturating_mul(PAGE);
            let list = self.bytes.get(at..at.saturating_add(size));
            let count = list
                .unwrap_or_default()
                .as_chunks::<PAGE>()
                .0
                .iter()
                .fold(0_usize, |sum, page| {
                    sum.saturating_add(self::size(Row(page).word(8)))
                });
            counts.push((table, count));
            at = at.saturating_add(size);
        }
        counts
    }

    /// The records of a table that are not free: a free one links to the next free one.
    fn in_use(&self, table: usize) -> usize {
        let Some(table) = self.tables.get(table).filter(|t| t.stride > 0) else {
            return 0;
        };
        let bytes = self.bytes.get(table.start..).unwrap_or_default();
        let rows = bytes.chunks_exact(table.stride).take(table.count).map(Row);
        rows.filter(|r| r.word(0) < 0x8000_0000 && r.word(4) != 0)
            .count()
    }
}

/// A table without records of one size, as bytes.
fn whole(size: usize) -> Entry {
    Entry { count: size, size }
}
