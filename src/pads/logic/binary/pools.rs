//! The container of the binary file: tables of records of one length, and heaps of strings.

use std::cell::Cell;

use ecad_model::geometry::{Coord, Point};

use super::super::data::mils;
use crate::{Error, text};

/// Bytes before the list of tables.
const HEADER_LEN: usize = 32;
/// Tables of the whole design, and tables of one sheet.
const DESIGN_POOLS: usize = 20;
const SHEET_POOLS: usize = 24;
/// Bytes that describe one table.
const DESCRIPTOR_LEN: usize = 28;
/// The word between the list and the tables of the design.
const MARK: u32 = 0x24;
/// The first three words of a sheet.
const SHEET_MARK: [u32; 3] = [20, 5, 20];
const SHEET_HEADER_LEN: usize = 20;
/// How many records one of a chain counts for. The same goes for this many bytes of a string.
const LINK: usize = 32;
/// The largest number of sheets. The program itself stops at 1024.
const MAX_SHEETS: usize = 4096;
/// A coordinate on a sheet is a signed number of 2 mils from here.
const ORIGIN: f64 = 32000.0;

/// Some bytes with fields at fixed places. A field outside them is 0.
#[derive(Debug, Clone, Copy)]
pub(super) struct Record<'a>(pub &'a [u8]);

impl Record<'_> {
    fn array<const N: usize>(&self, at: usize) -> [u8; N] {
        let bytes = at.checked_add(N).and_then(|end| self.0.get(at..end));
        bytes
            .and_then(|bytes| bytes.try_into().ok())
            .unwrap_or([0; N])
    }

    pub fn u8(&self, at: usize) -> u8 {
        self.array::<1>(at)[0]
    }

    pub fn u16(&self, at: usize) -> u16 {
        u16::from_le_bytes(self.array(at))
    }

    pub fn i16(&self, at: usize) -> i16 {
        i16::from_le_bytes(self.array(at))
    }

    pub fn u32(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.array(at))
    }

    pub fn i32(&self, at: usize) -> i32 {
        i32::from_le_bytes(self.array(at))
    }

    /// An index into another table. `None` for the marks that are negative numbers.
    pub fn index(&self, at: usize) -> Option<usize> {
        usize::try_from(self.i32(at)).ok()
    }

    /// A short index into another table.
    pub fn short_index(&self, at: usize) -> Option<usize> {
        usize::try_from(self.i16(at)).ok()
    }

    /// A string that ends at its first zero, in a field of `len` bytes.
    pub fn text(&self, at: usize, len: usize) -> String {
        let field = self.0.get(at..).unwrap_or_default();
        string(field.get(..len).unwrap_or(field))
    }

    /// A pair of signed numbers of 2 mils each.
    pub fn offset(&self, at: usize) -> Point {
        let length = |at| mils(f64::from(self.i16(at)) * 2.0);
        Point::new(length(at), length(at + 2))
    }

    /// A place on the sheet.
    pub fn place(&self, at: usize) -> Point {
        let length = |at| mils(f64::from(self.i16(at)) * 2.0 + ORIGIN);
        Point::new(length(at), length(at + 2))
    }

    pub fn length(&self, at: usize) -> Coord {
        mils(f64::from(self.u16(at)))
    }

    pub fn short_length(&self, at: usize) -> Coord {
        mils(f64::from(self.u8(at)))
    }

    /// An angle, which is stored in tenths of a degree.
    pub fn angle(&self, at: usize) -> f64 {
        f64::from(self.u16(at)) / 10.0
    }

    /// Whether a text with the angle at this place runs upwards.
    pub fn upright(&self, at: usize) -> bool {
        self.u16(at) % 1800 == 900
    }
}

/// The text up to the first zero.
fn string(bytes: &[u8]) -> String {
    let text = bytes.split(|b| *b == 0).next().unwrap_or_default();
    text::decode(text)
}

/// The bytes of one table.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Pool<'a> {
    bytes: &'a [u8],
    /// How many records and strings may still be taken by their number. A damaged file can name one range again and
    /// again.
    left: Option<&'a Cell<usize>>,
}

impl<'a> Pool<'a> {
    fn new(bytes: &'a [u8], left: &'a Cell<usize>) -> Self {
        Self {
            bytes,
            left: Some(left),
        }
    }

    /// As many of `count` items as may still be taken.
    fn allowed(&self, count: usize) -> usize {
        let Some(left) = self.left else {
            return count;
        };
        let count = count.min(left.get());
        left.set(left.get() - count);
        count
    }

    /// The table as one record.
    pub fn whole(&self) -> Record<'a> {
        Record(self.bytes)
    }

    pub fn records(&self, len: usize) -> impl Iterator<Item = Record<'a>> + use<'a> {
        self.bytes.chunks_exact(len.max(1)).map(Record)
    }

    pub fn count(&self, len: usize) -> usize {
        self.bytes.len() / len.max(1)
    }

    pub fn get(&self, index: usize, len: usize) -> Option<Record<'a>> {
        let start = index.checked_mul(len)?;
        self.bytes.get(start..start.checked_add(len)?).map(Record)
    }

    /// A record that another one names as the next of a chain, unless too many were taken.
    pub fn linked(&self, index: usize, len: usize) -> Option<Record<'a>> {
        let record = self.get(index, len)?;
        (self.allowed(LINK) == LINK).then_some(record)
    }

    /// `count` records from `first`, as many of them as there are.
    pub fn slice(
        &self,
        first: usize,
        count: usize,
        len: usize,
    ) -> impl Iterator<Item = Record<'a>> + use<'a> {
        let start = first.saturating_mul(len).min(self.bytes.len());
        let from_start = self.bytes.get(start..).unwrap_or_default();
        let count = self.allowed(count.min(from_start.len() / len.max(1)));
        from_start.chunks_exact(len.max(1)).map(Record).take(count)
    }

    /// The string at a place of a heap. A long one counts as several records.
    pub fn string(&self, at: usize) -> String {
        let text = self.bytes.get(at..).unwrap_or_default();
        let text = text.split(|b| *b == 0).next().unwrap_or_default();
        let cost = text.len() / LINK;
        if self.allowed(cost) < cost {
            return String::new();
        }
        text::decode(text)
    }

    /// `count` strings that follow each other from a place of a heap.
    pub fn strings(&self, at: usize, count: usize) -> Vec<String> {
        let heap = self.bytes.get(at..).unwrap_or_default();
        let ended = heap.split_inclusive(|b| *b == 0);
        ended
            .take(self.allowed(count.min(heap.len())))
            .map(string)
            .collect()
    }
}

/// All tables of a file.
pub(super) struct Pools<'a> {
    design: Vec<Pool<'a>>,
    pub sheets: Vec<SheetPools<'a>>,
    /// What follows the tables: the embedded objects.
    pub rest: &'a [u8],
}

impl<'a> Pools<'a> {
    pub fn design(&self, id: usize) -> Pool<'a> {
        self.design.get(id).copied().unwrap_or_default()
    }

    pub fn read(bytes: &'a [u8], left: &'a Cell<usize>) -> Result<Self, Error> {
        let mut cursor = Cursor {
            rest: bytes.get(HEADER_LEN..).unwrap_or_default(),
        };
        // In both lists a table is told by its number of bytes, at another place in each.
        let list = cursor.take(DESIGN_POOLS * DESCRIPTOR_LEN, "the list of tables")?;
        let sizes = Pool::new(list, left)
            .records(DESCRIPTOR_LEN)
            .map(|d| d.u32(12));
        let sheets = Pool::new(list, left).get(SHEET_INDEX, DESCRIPTOR_LEN);
        let sheets = sheets.map_or(0, |d| d.u32(8) as usize).min(MAX_SHEETS);
        if Record(cursor.take(4, "the tables of the design")?).u32(0) != MARK {
            return Err(Error::damaged("the tables of the design"));
        }
        let mut design = vec![Pool::default()];
        for size in sizes.skip(1) {
            let bytes = cursor.take(size as usize, "the tables of the design")?;
            design.push(Pool::new(bytes, left));
        }
        let sheets = (0..sheets).map(|_| SheetPools::read(&mut cursor, left));
        let sheets = sheets.collect::<Result<_, _>>()?;
        Ok(Self {
            design,
            sheets,
            rest: cursor.rest,
        })
    }
}

/// The table of the design with the names of the sheets.
pub(super) const SHEET_INDEX: usize = 3;

/// The tables of one sheet.
pub(super) struct SheetPools<'a>(Vec<Pool<'a>>);

impl<'a> SheetPools<'a> {
    /// A table by its number, from 0.
    pub fn pool(&self, id: usize) -> Pool<'a> {
        self.0.get(id).copied().unwrap_or_default()
    }

    fn read(cursor: &mut Cursor<'a>, left: &'a Cell<usize>) -> Result<Self, Error> {
        const WHAT: &str = "the tables of a sheet";
        let header = Record(cursor.take(SHEET_HEADER_LEN, WHAT)?);
        if [0, 4, 8].map(|at| header.u32(at)) != SHEET_MARK {
            return Err(Error::damaged(WHAT));
        }
        let list = cursor.take(SHEET_POOLS * DESCRIPTOR_LEN, WHAT)?;
        let sizes = Pool::new(list, left)
            .records(DESCRIPTOR_LEN)
            .map(|d| d.u32(16));
        // The last one has no bytes in the file.
        let sizes = sizes.take(SHEET_POOLS - 1);
        let pools = sizes.map(|size| Ok(Pool::new(cursor.take(size as usize, WHAT)?, left)));
        Ok(Self(pools.collect::<Result<_, _>>()?))
    }
}

/// Takes bytes from the front.
struct Cursor<'a> {
    rest: &'a [u8],
}

impl<'a> Cursor<'a> {
    fn take(&mut self, len: usize, what: &str) -> Result<&'a [u8], Error> {
        let (taken, rest) = self
            .rest
            .split_at_checked(len)
            .ok_or_else(|| Error::damaged(what))?;
        self.rest = rest;
        Ok(taken)
    }
}
