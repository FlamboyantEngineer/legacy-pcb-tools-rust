//! Reads the values and the framed records that every stream of a Capture file is made of.
//!
//! Files of version 3 and later put lengths in front of each record, so that one that cannot be read is skipped.
//! Older files have no lengths: a record that cannot be read there ends its stream.

use std::cell::Cell;

use crate::text;

/// Follows the prefixes of every record of version 3 and later.
const PREAMBLE: [u8; 4] = [0xFF, 0xE4, 0x5C, 0x39];
/// Deepest nesting of records. Real files stay below ten.
const MAX_DEPTH: usize = 40;
/// Most properties of one record in an older file, where nothing else shows that the place is wrong.
const MAX_OLD_PROPERTIES: i16 = 1000;
/// The string index of an older file that means no text.
const NO_STRING: u32 = 0xFFFF;

/// Most bytes of text that all records of a file copy from the string table. Real files stay below a tenth of it.
const MAX_COPIED: usize = 1 << 28;

/// Names and values of a record, in the order of the file.
pub(super) type Properties = Vec<(String, String)>;

/// What came before the body of a record.
#[derive(Debug, Default)]
pub(super) struct Frame {
    pub kind: u8,
    pub properties: Properties,
    /// Where the record and its parts end, the outermost first. Empty in older files.
    pub stops: Vec<usize>,
}

/// The string table of a file.
#[derive(Debug, Default)]
pub(super) struct Strings {
    list: Vec<String>,
    /// How many bytes of text the records can still copy. A small damaged file could name a long text very often.
    room: Cell<usize>,
}

impl Strings {
    pub fn new(list: Vec<String>) -> Self {
        Self {
            list,
            room: Cell::new(MAX_COPIED),
        }
    }

    fn get(&self, index: u32) -> String {
        let string = self.list.get(index as usize);
        let string = string.filter(|s| s.len() <= self.room.get());
        let string = string.cloned().unwrap_or_default();
        self.room.set(self.room.get() - string.len());
        string
    }
}

/// A record of which the length is known.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Item<T> {
    Read(T),
    /// Its content could not be read, and the reader is behind it.
    Skipped,
}

impl<T> Item<T> {
    pub fn read(self) -> Option<T> {
        match self {
            Self::Read(item) => Some(item),
            Self::Skipped => None,
        }
    }
}

/// The value of the last property of this name in any case.
pub(super) fn find<'a>(properties: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let mut last_first = properties.iter().rev();
    let (_, value) = last_first.find(|(key, _)| key.eq_ignore_ascii_case(name))?;
    Some(value)
}

/// How the records of a file are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Dialect {
    /// Version 1: no lengths, and shown properties without a display mode.
    First,
    /// Version 2: no lengths.
    Old,
    /// Version 3 and later.
    Framed,
}

impl Dialect {
    /// The dialect of a file version.
    pub fn of(major: u16) -> Self {
        match major {
            0 | 1 => Self::First,
            2 => Self::Old,
            _ => Self::Framed,
        }
    }

    /// Whether records have lengths in front.
    pub fn is_framed(self) -> bool {
        self == Self::Framed
    }
}

/// Reads one stream from its start to its end.
pub(super) struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    /// Nothing is read from here on: the end of the innermost record.
    limit: usize,
    strings: &'a Strings,
    pub dialect: Dialect,
    depth: usize,
    /// Records that were skipped because their body could not be read.
    pub skipped: usize,
}

/// How many lengths a record of version 3 has in front, by its type.
fn prefixes_of(kind: u8) -> Option<usize> {
    Some(match kind {
        9 | 66..=69 | 82 | 91 => 1,
        10 | 16 | 17 | 20 | 21 | 26 | 27 | 29 | 32 | 37..=39 | 48 | 49 | 55..=62 | 88 | 89 => 2,
        2 | 6 | 12 | 23 | 31 | 65 | 77 => 3,
        13 | 33..=35 | 64 | 75 | 76 => 4,
        24 => 5,
        _ => return None,
    })
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8], strings: &'a Strings, dialect: Dialect) -> Self {
        Self {
            data,
            at: 0,
            limit: data.len(),
            strings,
            dialect,
            depth: 0,
            skipped: 0,
        }
    }

    pub fn position(&self) -> usize {
        self.at
    }

    pub fn remaining(&self) -> usize {
        self.limit.saturating_sub(self.at)
    }

    /// The next bytes without moving on.
    pub fn peek(&self, len: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(len).filter(|e| *e <= self.limit)?;
        self.data.get(self.at..end)
    }

    pub fn bytes(&mut self, len: usize) -> Option<&'a [u8]> {
        let bytes = self.peek(len)?;
        self.at += len;
        Some(bytes)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.bytes(N)?.try_into().ok()
    }

    pub fn skip(&mut self, len: usize) -> Option<()> {
        self.bytes(len).map(|_| ())
    }

    /// Moves to a place in the stream that is inside the record.
    pub fn seek(&mut self, to: usize) -> Option<()> {
        (to <= self.limit).then(|| self.at = to)
    }

    pub fn u8(&mut self) -> Option<u8> {
        self.array().map(u8::from_le_bytes)
    }

    pub fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_le_bytes)
    }

    pub fn i16(&mut self) -> Option<i64> {
        self.array().map(|b| i64::from(i16::from_le_bytes(b)))
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    pub fn i32(&mut self) -> Option<i64> {
        self.array().map(|b| i64::from(i32::from_le_bytes(b)))
    }

    /// A length, that many bytes of text and a zero that the length does not count.
    pub fn text(&mut self) -> Option<String> {
        let len = self.u16()?;
        let bytes = self.bytes(usize::from(len))?;
        (self.u8()? == 0).then(|| text::decode(bytes))
    }

    /// How many items follow. More than the bytes that are left cannot be right.
    pub fn count(&mut self) -> Option<usize> {
        let count = usize::from(self.u16()?);
        (count <= self.remaining()).then_some(count)
    }

    /// The number of a text in the string table of the file.
    fn string_index(&mut self) -> Option<u32> {
        if self.dialect.is_framed() {
            self.u32()
        } else {
            self.u16().map(u32::from)
        }
    }

    /// A text of the string table, empty when there is none of that number.
    pub fn string(&mut self) -> Option<String> {
        let index = self.string_index()?;
        Some(self.lookup(index))
    }

    fn lookup(&self, index: u32) -> String {
        if !self.dialect.is_framed() && index == NO_STRING {
            return String::new();
        }
        self.strings.get(index)
    }

    /// Skips the filler that older files have after the string numbers of a placed item.
    pub fn skip_old_filler(&mut self) -> Option<()> {
        if self.dialect.is_framed() {
            Some(())
        } else {
            self.skip(4)
        }
    }

    /// Skips a mark with a block behind it that sometimes stands between two items.
    pub fn skip_mark(&mut self) -> Option<()> {
        if self.peek(4) == Some(&PREAMBLE) {
            self.skip(4)?;
            let len = self.u32()?;
            self.skip(len as usize)?;
        }
        Some(())
    }

    /// Reads what is in front of a record of the usual depth.
    pub fn frame(&mut self) -> Option<Frame> {
        let kind = *self.peek(1)?.first()?;
        let prefixes = if self.dialect.is_framed() {
            prefixes_of(kind)?
        } else {
            0
        };
        self.frame_of(prefixes)
    }

    /// Reads what is in front of a record with `prefixes` lengths. Older files have none, whatever the number.
    pub fn frame_of(&mut self, prefixes: usize) -> Option<Frame> {
        let framed = self.dialect.is_framed();
        let kind = *self.peek(1)?.first()?;
        let mut stops = Vec::new();
        for _ in 0..if framed { prefixes } else { 0 } {
            if self.u8()? != kind {
                return None;
            }
            let len = self.u32()?;
            if self.u32()? != 0 {
                return None;
            }
            stops.push(self.at.checked_add(len as usize)?);
        }
        if self.u8()? != kind {
            return None;
        }
        let count = i16::from_le_bytes(self.array()?);
        if !framed && count > MAX_OLD_PROPERTIES {
            return None;
        }
        let mut properties = Vec::new();
        for _ in 0..count.max(0) {
            let name = self.string()?;
            let value = self.string()?;
            if !name.is_empty() {
                properties.push((name, value));
            }
        }
        if framed {
            if self.array()? != PREAMBLE {
                return None;
            }
            let len = self.u32()?;
            self.skip(len as usize)?;
        }
        let inside = |stop: &usize| (self.at..=self.limit).contains(stop);
        stops.iter().all(inside).then_some(Frame {
            kind,
            properties,
            stops,
        })
    }

    /// Reads one record with `body`. A body that cannot be read is skipped where the file says how long it is.
    /// Otherwise the place in the stream is lost, which gives `None`.
    pub fn record<T>(
        &mut self,
        body: impl FnOnce(&mut Self, &Frame) -> Option<T>,
    ) -> Option<Item<T>> {
        let frame = self.frame()?;
        self.inside(&frame, body)
    }

    /// Like [`Self::record`], for a record whose frame was read.
    pub fn inside<T>(
        &mut self,
        frame: &Frame,
        body: impl FnOnce(&mut Self, &Frame) -> Option<T>,
    ) -> Option<Item<T>> {
        if self.depth >= MAX_DEPTH {
            return None;
        }
        let Some(&end) = frame.stops.first() else {
            self.depth += 1;
            let read = body(self, frame);
            self.depth -= 1;
            return read.map(Item::Read);
        };
        let outer = std::mem::replace(&mut self.limit, end);
        self.depth += 1;
        let read = body(self, frame);
        self.depth -= 1;
        self.limit = outer;
        self.at = end;
        self.skipped += usize::from(read.is_none());
        Some(read.map_or(Item::Skipped, Item::Read))
    }

    /// A count and that many records. Those that were skipped are left out.
    pub fn records<T>(
        &mut self,
        mut body: impl FnMut(&mut Self, &Frame) -> Option<T>,
    ) -> Option<Vec<T>> {
        let count = self.count()?;
        let mut all = Vec::new();
        for _ in 0..count {
            all.extend(self.record(&mut body)?.read());
        }
        Some(all)
    }
}

#[cfg(test)]
mod tests {
    use super::{Dialect, Item, Reader, Strings, find};

    /// A record of version 3 with `prefixes` lengths, one property and a body.
    fn framed(kind: u8, prefixes: usize, body: &[u8]) -> Vec<u8> {
        let mut inner = vec![kind, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0xFF, 0xE4, 0x5C, 0x39];
        inner.extend([0, 0, 0, 0]);
        inner.extend(body);
        for _ in 0..prefixes {
            let mut outer = vec![kind];
            outer.extend((inner.len() as u32).to_le_bytes());
            outer.extend([0; 4]);
            outer.extend(&inner);
            inner = outer;
        }
        inner
    }

    #[test]
    fn a_framed_record_has_properties_and_an_end() {
        // LG-CAPTURE-1.3
        let strings = Strings::new(vec!["Name".to_owned(), "R1".to_owned()]);
        let mut data = framed(39, 2, &[7, 8, 9]);
        data.push(42);
        let mut reader = Reader::new(&data, &strings, Dialect::Framed);
        let read = reader.record(|r, frame| {
            assert_eq!(frame.kind, 39);
            assert_eq!(find(&frame.properties, "NAME"), Some("R1"));
            r.u8()
        });
        assert_eq!(read, Some(Item::Read(7)));
        // What the body leaves is skipped.
        assert_eq!(reader.u8(), Some(42));
    }

    #[test]
    fn a_body_that_is_too_short_is_skipped_only_with_lengths() {
        // LG-CAPTURE-1.4
        let mut data = framed(39, 2, &[7]);
        data.push(42);
        let strings = Strings::default();
        let mut reader = Reader::new(&data, &strings, Dialect::Framed);
        assert_eq!(reader.record(|r, _| r.u32()), Some(Item::Skipped));
        assert_eq!((reader.skipped, reader.u8()), (1, Some(42)));
        let old = [39, 0xFF, 0xFF, 7];
        let mut reader = Reader::new(&old, &strings, Dialect::Old);
        assert_eq!(reader.record(|r, _| r.u32()), None);
    }

    #[test]
    fn an_old_record_has_short_numbers() {
        // LG-CAPTURE-1.3
        let strings = Strings::new(vec!["Name".to_owned(), "R1".to_owned()]);
        let data = [39, 1, 0, 0, 0, 1, 0, 5];
        let mut reader = Reader::new(&data, &strings, Dialect::Old);
        let read = reader.record(|r, frame| Some((frame.properties.clone(), r.u8()?)));
        let named = vec![("Name".to_owned(), "R1".to_owned())];
        assert_eq!(read, Some(Item::Read((named, 5))));
    }
}
