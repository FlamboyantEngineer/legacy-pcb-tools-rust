//! The streams that say how folders, pages and placed items make a design: the order of the pages, and the tree of
//! occurrences with a designator for each use of a part.

use std::collections::HashMap;

use super::stream::{Frame, Properties, Reader};

const OCCURRENCE: u8 = 0x42;
const NET: u8 = 0x43;
const PIN: u8 = 0x44;
const BUS_PIN: u8 = 0x45;
/// Deepest tree of blocks.
const MAX_DEPTH: usize = 64;

/// One use of a part or block.
#[derive(Debug, Default)]
pub(super) struct Occurrence {
    /// The folder behind a block, empty for a part.
    pub folder: String,
    pub reference: String,
    pub unit: String,
    pub properties: Properties,
    pub inner: Scope,
}

/// The uses of parts and blocks at one place of the hierarchy, by the number of the placed item.
#[derive(Debug, Default)]
pub(super) struct Scope {
    pub items: HashMap<u32, Occurrence>,
}

/// Reads the `Hierarchy` stream. `None` when there is no such tree or it cannot be read to its end.
pub(super) fn read_occurrences(r: &mut Reader<'_>) -> Option<Scope> {
    if r.dialect.is_framed() {
        let kind = r.u8()?;
        r.skip(4)?;
        if kind != OCCURRENCE || r.u32()? != 0 {
            return None;
        }
    }
    r.text()?;
    r.skip(if r.dialect.is_framed() { 7 } else { 5 })?;
    for _ in 0..r.count()? {
        r.frame_of(1)?;
        r.skip(4)?;
        r.text()?;
    }
    scope(r, 0)
}

fn scope(r: &mut Reader<'_>, depth: usize) -> Option<Scope> {
    if depth > MAX_DEPTH {
        return None;
    }
    for _ in 0..r.count()? {
        // The name of a net at this place, which follows from the pages.
        r.frame_of(1)?;
        r.skip(4)?;
        r.text()?;
    }
    for _ in 0..r.count()? {
        r.frame_of(1)?;
        r.skip(8)?;
    }
    if r.dialect.is_framed() {
        for _ in 0..r.u32()? {
            r.frame_of(1)?;
            r.skip(8)?;
        }
        r.skip_mark()?;
    }
    let mut found = Scope::default();
    for _ in 0..r.count()? {
        let frame = r.frame_of(1)?;
        let (target, item) = occurrence(r, frame, depth)?;
        found.items.insert(target, item);
    }
    Some(found)
}

fn occurrence(r: &mut Reader<'_>, frame: Frame, depth: usize) -> Option<(u32, Occurrence)> {
    r.skip(4)?;
    let target = r.u32()?;
    if r.dialect.is_framed() {
        if r.u8()? != OCCURRENCE {
            return None;
        }
        r.skip(8)?;
    }
    let folder = r.text()?;
    let reference = r.text()?;
    let unit = r.string()?;
    for _ in 0..r.count()? {
        r.frame_of(1)?;
        r.skip(4)?;
        if has_name(r) {
            r.text()?;
        } else {
            r.skip(2)?;
        }
    }
    let item = Occurrence {
        folder,
        reference,
        unit,
        properties: frame.properties,
        inner: scope(r, depth + 1)?,
    };
    Some((target, item))
}

/// Whether a pin says a name here in place of its number, as the pins of a signal group do. Nothing in the file tells
/// the two apart but what follows.
fn has_name(r: &Reader<'_>) -> bool {
    // A record of a newer file begins with its length and a zero, one of an older file with its number of properties.
    let zeros = if r.dialect.is_framed() { 5..9 } else { 1..3 };
    let starts_record = |at: usize| {
        let bytes = r.peek(at + zeros.end).and_then(|b| b.get(at..));
        bytes.is_some_and(|b| {
            let is_kind = matches!(b.first(), Some(&(NET | PIN | BUS_PIN)));
            is_kind
                && b.get(zeros.clone())
                    .is_some_and(|z| z.iter().all(|b| *b == 0))
        })
    };
    if starts_record(2) || starts_record(4) {
        return false;
    }
    let Some(&[low, high]) = r.peek(2) else {
        return false;
    };
    let len = usize::from(u16::from_le_bytes([low, high]));
    let text = r.peek(len + 3).and_then(|b| b.get(2..));
    let Some((zero, name)) = text.and_then(<[u8]>::split_last) else {
        return false;
    };
    len > 0 && *zero == 0 && name.iter().all(|b| *b >= 0x20 && *b != 0x7F)
}

/// Reads the `Views Directory` stream: the folders in the order that the program lists them.
pub(super) fn read_folders(r: &mut Reader<'_>) -> Option<Vec<String>> {
    r.skip(4)?;
    let mut names = Vec::new();
    for _ in 0..r.count()? {
        names.push(r.text()?);
        r.skip(22)?;
    }
    Some(names)
}

/// Reads the `Schematic` stream of a folder: the names of its pages, first to last.
pub(super) fn read_page_order(r: &mut Reader<'_>) -> Option<Vec<String>> {
    r.frame_of(1)?;
    r.text()?;
    r.skip(4)?;
    let names = (0..r.count()?).map(|_| r.text());
    let mut names = names.collect::<Option<Vec<_>>>()?;
    names.reverse();
    Some(names)
}
