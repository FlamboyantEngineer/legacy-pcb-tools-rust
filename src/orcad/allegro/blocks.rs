//! The binary database of an Allegro drawing: header, string table and blocks.
//!
//! Every block is a whole number of little-endian 32-bit words. Word 0 holds the kind in its low byte and three
//! bytes that depend on the kind. A block is kept as a slice of the file, and its fields are found by their word
//! number, which shifts with the version. `specs/ALLEGRO.md` has the layout of each kind.

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};

use crate::Error;

/// Release of the format, as the program numbers it: 172 is Allegro 17.2.
pub(super) type Release = u16;

/// Where the string table starts in every release.
const STRINGS_AT: usize = 0x1200;
/// The number of classes in the layer map.
const CLASSES: usize = 28;
/// The longest name that is kept, in bytes. A damaged file could repeat a long one without end.
const NAME_LIMIT: usize = 1024;
/// The flags of a copper layer without the lands that nothing connects to. The known files have both or none.
const CONNECTED_ONLY: u32 = 0x600;

/// The kinds of blocks that the reader looks at.
pub(super) mod kind {
    pub const ARC: u8 = 0x01;
    pub const FIELD: u8 = 0x03;
    pub const ASSIGNMENT: u8 = 0x04;
    pub const TRACK: u8 = 0x05;
    pub const PART: u8 = 0x06;
    pub const PART_USE: u8 = 0x07;
    pub const PIN_NUMBER: u8 = 0x08;
    pub const PIN: u8 = 0x0D;
    pub const RECT: u8 = 0x0E;
    pub const PIN_NAME: u8 = 0x11;
    pub const FIGURE: u8 = 0x14;
    pub const LINE: u8 = 0x15;
    pub const LINE_DIAGONAL: u8 = 0x16;
    pub const LINE_VERTICAL: u8 = 0x17;
    pub const NET: u8 = 0x1B;
    pub const PADSTACK: u8 = 0x1C;
    pub const RULES: u8 = 0x1D;
    pub const BLOB: u8 = 0x21;
    pub const FRAME: u8 = 0x24;
    pub const GROUP: u8 = 0x26;
    pub const REFERENCES: u8 = 0x27;
    pub const SHAPE: u8 = 0x28;
    pub const DRAWING_PIN: u8 = 0x29;
    pub const LAYERS: u8 = 0x2A;
    pub const FOOTPRINT: u8 = 0x2B;
    pub const TABLE: u8 = 0x2C;
    pub const FOOTPRINT_USE: u8 = 0x2D;
    pub const PADSTACK_USE: u8 = 0x2F;
    pub const TEXT: u8 = 0x30;
    pub const STRING: u8 = 0x31;
    pub const PAD: u8 = 0x32;
    pub const VIA: u8 = 0x33;
    pub const VOID: u8 = 0x34;
    pub const FILE_NAMES: u8 = 0x35;
    pub const DEFINITIONS: u8 = 0x36;
    pub const POINTERS: u8 = 0x37;
    pub const FILM_LAYERS: u8 = 0x39;
    pub const KEYS: u8 = 0x3C;
}

/// One block of the file.
#[derive(Debug, Clone, Copy)]
pub(super) struct Block<'a> {
    pub kind: u8,
    data: &'a [u8],
}

impl<'a> Block<'a> {
    /// A byte, counted from the start of the block. 0 past its end.
    pub fn byte(&self, at: usize) -> u8 {
        self.data.get(at).copied().unwrap_or(0)
    }

    /// Two bytes from `at` on.
    pub fn half(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.byte(at), self.byte(at + 1)])
    }

    /// Word `n`. 0 past the end of the block.
    pub fn word(&self, n: usize) -> u32 {
        word_at(self.data, n * 4).unwrap_or(0)
    }

    /// Word `n` as a signed number.
    pub fn int(&self, n: usize) -> i32 {
        self.word(n).cast_signed()
    }

    /// Words `n` and `n + 1` as a floating point number, high word first.
    pub fn float(&self, n: usize) -> f64 {
        f64::from_bits(u64::from(self.word(n)) << 32 | u64::from(self.word(n + 1)))
    }

    /// The text of up to `len` bytes from word `n` on, up to the first zero byte.
    pub fn text(&self, n: usize, len: usize) -> &'a [u8] {
        let start = (n * 4).min(self.data.len());
        let end = start.saturating_add(len).min(self.data.len());
        until_zero(self.data.get(start..end).unwrap_or_default())
    }

    /// Class and subclass, for the kinds that have them in bytes 2 and 3.
    pub fn layer(&self) -> LayerCode {
        LayerCode::new(self.byte(2), self.byte(3))
    }

    pub fn len_words(&self) -> usize {
        self.data.len() / 4
    }

    /// The key of the next block in the list.
    pub fn next(&self) -> u32 {
        self.word(match self.kind {
            kind::PIN_NUMBER | kind::PIN | kind::PIN_NAME => 3,
            kind::FOOTPRINT => 8,
            kind::FILE_NAMES => 1,
            _ => 2,
        })
    }

    /// The number that other blocks name this one by.
    pub fn key(&self) -> u32 {
        self.word(match self.kind {
            kind::BLOB => 2,
            kind::FILE_NAMES => 30,
            kind::LAYERS => self.len_words().saturating_sub(1),
            0x3B | kind::REFERENCES => return 0,
            _ => 1,
        })
    }
}

fn until_zero(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    bytes.get(..end).unwrap_or(bytes)
}

fn word_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

/// Class and subclass of an item: which layer it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct LayerCode {
    pub class: u8,
    pub subclass: u8,
}

impl LayerCode {
    pub const fn new(class: u8, subclass: u8) -> Self {
        Self { class, subclass }
    }
}

/// The lists of the header that hold the properties of the drawing, by their place in it.
#[derive(Debug, Clone, Copy)]
pub(super) enum List {
    Fields = 10,
    /// The same from release 18 on, which only leaves texts in the other list.
    MoreFields = 23,
}

/// The blocks of a drawing.
#[derive(Debug)]
pub(super) struct Database<'a> {
    pub release: Release,
    /// Nanometres per unit of the coordinates.
    pub scale: f64,
    /// 1 for a board, 2 for a package symbol.
    pub role: u32,
    /// Bytes at the end that could not be read as blocks.
    pub unread: usize,
    /// How many more blocks the chains may give. Damaged pointers could lead through the same ones again and again.
    steps: Cell<usize>,
    lists: Vec<u32>,
    layer_lists: Vec<u32>,
    strings: HashMap<u32, &'a [u8]>,
    blocks: Vec<Block<'a>>,
    by_key: HashMap<u32, usize>,
}

fn release_of(magic: u32) -> Option<Release> {
    Some(match magic >> 8 {
        0x1300 => 160,
        0x1302 => 161,
        0x1304 | 0x1305 => 162,
        0x130C => 164,
        0x1310 => 165,
        0x1315 => 166,
        0x1404..=0x1407 => 172,
        0x1409 | 0x140E => 174,
        0x1415 => 175,
        0x1500 => 180,
        0x1502 => 181,
        0x1601 => 190,
        _ => return None,
    })
}

/// Whether the bytes start as a drawing of any release since 16.0, or of an older one.
pub(crate) fn is_drawing(bytes: &[u8]) -> bool {
    let Some(magic) = word_at(bytes, 0) else {
        return false;
    };
    // The third word is what the drawing is for.
    let role = word_at(bytes, 8);
    release_of(magic).is_some()
        || is_older(magic)
        || ((0x13..=0x1F).contains(&(magic >> 16)) && role.is_some_and(|r| (1..=16).contains(&r)))
}

/// Before 16.0 the number is 0x12 at most, in the third byte or in the fourth.
fn is_older(magic: u32) -> bool {
    let [_, _, third, fourth] = magic.to_le_bytes();
    let old = 0x0F..=0x12;
    (fourth == 0 && old.contains(&third)) || (third == 0 && old.contains(&fourth))
}

impl<'a> Database<'a> {
    pub fn read(bytes: &'a [u8]) -> Result<Self, Error> {
        let magic = word_at(bytes, 0).ok_or(Error::UnknownFormat)?;
        let Some(release) = release_of(magic) else {
            if !is_drawing(bytes) {
                return Err(Error::UnknownFormat);
            }
            let program = until_zero(bytes.get(0xF8..0x134).unwrap_or_default());
            let program = String::from_utf8_lossy(program).trim().to_owned();
            return Err(Error::UnsupportedVersion(if is_older(magic) {
                format!("an Allegro drawing from before 16.0, file version {magic:#x}, {program}")
            } else {
                format!("Allegro file version {magic:#x}")
            }));
        };
        let short = || Error::damaged("the header of the Allegro drawing is too short");
        let at = |offset: usize| word_at(bytes, offset).ok_or_else(short);
        let modern = release >= 180;
        let (lists_at, list_count) = if modern { (0x60, 24) } else { (0x3C, 23) };
        // The head of each list follows its tail.
        let lists = (0..list_count).map(|i| at(lists_at + i * 8 + 4));
        let lists = lists.collect::<Result<Vec<_>, _>>()?;
        let units_at = match release {
            181.. => 0x1AC,
            180 => 0x18C,
            _ => 0x180,
        };
        let divisor_at = units_at + if modern { 224 } else { 236 };
        let map_at = divisor_at + 4 + if release >= 181 { 408 } else { 440 };
        let unit = match at(units_at)? & 0xFF {
            1 => 25_400.0,
            2 => 25_400_000.0,
            3 => 1_000_000.0,
            4 => 10_000_000.0,
            5 => 1_000.0,
            other => return Err(Error::damaged(format!("unknown unit of length {other}"))),
        };
        let divisor = at(divisor_at)?;
        if divisor == 0 {
            return Err(Error::damaged("the resolution of the drawing is 0"));
        }
        let layer_lists = (0..CLASSES).map(|i| at(map_at + i * 8 + 4));
        let layer_lists = layer_lists.collect::<Result<Vec<_>, _>>()?;
        let (string_count, references_end) = if modern {
            (at(0x34)?, at(0x28)?)
        } else {
            (at(units_at + 20)?, at(units_at + 12)?)
        };
        let mut file = Self {
            release,
            scale: unit / f64::from(divisor),
            role: at(8)?,
            unread: 0,
            steps: Cell::new(0),
            lists,
            layer_lists,
            strings: HashMap::new(),
            blocks: Vec::new(),
            by_key: HashMap::new(),
        };
        let start = file.read_strings(bytes, string_count)?;
        file.read_blocks(bytes, start, references_end as usize);
        file.steps.set(file.blocks.len() * 40 + 100_000);
        Ok(file)
    }

    /// Reads the string table and gives the place after it.
    fn read_strings(&mut self, bytes: &'a [u8], count: u32) -> Result<usize, Error> {
        let mut at = STRINGS_AT;
        for _ in 0..count {
            let broken = || Error::damaged("the string table of the Allegro drawing");
            let id = word_at(bytes, at).ok_or_else(broken)?;
            let rest = bytes.get(at + 4..).ok_or_else(broken)?;
            let len = rest.iter().position(|b| *b == 0).ok_or_else(broken)?;
            self.strings.insert(id, rest.get(..len).unwrap_or_default());
            at = (at + 4 + len + 1).next_multiple_of(4);
        }
        Ok(at)
    }

    fn read_blocks(&mut self, bytes: &'a [u8], mut at: usize, references_end: usize) {
        while let Some((rest, kind)) = bytes.get(at..).and_then(|r| Some((r, *r.first()?))) {
            if kind == 0 {
                // Zeros fill the file up after the last block.
                self.unread = if rest.iter().all(|b| *b == 0) {
                    0
                } else {
                    rest.len()
                };
                return;
            }
            let len = if kind == kind::REFERENCES {
                // This one has no length. The header says where it ends, counted from 1.
                match references_end.checked_sub(1) {
                    Some(end) if end > at => Some(end - at),
                    _ => Some(rest.len()),
                }
            } else {
                block_len(rest, self.release)
            };
            let Some(data) = len.and_then(|len| rest.get(..len)) else {
                self.unread = rest.len();
                return;
            };
            let block = Block { kind, data };
            self.by_key.insert(block.key(), self.blocks.len());
            self.blocks.push(block);
            at += data.len();
        }
    }

    pub fn get(&self, key: u32) -> Option<Block<'a>> {
        if key == 0 {
            return None;
        }
        self.by_key
            .get(&key)
            .and_then(|i| self.blocks.get(*i))
            .copied()
    }

    /// The block with this key when it is of this kind.
    pub fn get_kind(&self, key: u32, kind: u8) -> Option<Block<'a>> {
        self.get(key).filter(|b| b.kind == kind)
    }

    pub fn blocks(&self) -> impl Iterator<Item = Block<'a>> {
        self.blocks.iter().copied()
    }

    pub fn string(&self, id: u32) -> Option<String> {
        let text = self.strings.get(&id)?;
        Some(decode(text.get(..NAME_LIMIT).unwrap_or(text)))
    }

    /// The key of the first block of a list. 0 when there is none.
    pub fn list_head(&self, list: List) -> u32 {
        self.lists.get(list as usize).copied().unwrap_or(0)
    }

    /// The characters of a text block, which are in a block of their own.
    pub fn string_of(&self, text: &Block<'_>) -> Option<String> {
        let at = if self.release >= 172 {
            7 + self.wider()
        } else {
            3
        };
        let string = self.get_kind(text.word(at), kind::STRING)?;
        Some(decode(
            string.text(6 + self.wider(), usize::from(string.half(22))),
        ))
    }

    /// The blocks of a chain, from its first one until it leads back to its owner or ends.
    pub fn chain(&self, head: u32, owner: u32) -> impl Iterator<Item = Block<'a>> {
        let mut key = head;
        std::iter::from_fn(move || {
            if key == owner || !self.spend(1) {
                return None;
            }
            let block = self.get(key)?;
            key = block.next();
            Some(block)
        })
    }

    /// Takes work from what may be spent on this file. Without this limit a small damaged file could keep the reader
    /// busy for hours.
    pub fn spend(&self, steps: usize) -> bool {
        let left = self.steps.get().checked_sub(steps);
        self.steps.set(left.unwrap_or(0));
        left.is_some()
    }

    /// Whether the limit of [`Database::spend`] was reached.
    pub fn exhausted(&self) -> bool {
        self.steps.get() == 0
    }

    /// 1 from release 17.2 on, which has a word more in most blocks, and 0 before.
    pub fn wide(&self) -> usize {
        usize::from(self.release >= 172)
    }

    /// 1 from release 17.4 on, which has one more word in many blocks, and 0 before.
    pub fn wider(&self) -> usize {
        usize::from(self.release >= 174)
    }

    /// The names of the subclasses of a class, in the order of their numbers.
    pub fn subclasses(&self, class: u8) -> Vec<String> {
        let Some(block) = self.layer_list(class) else {
            return Vec::new();
        };
        let first = 1 + self.wider();
        let count = usize::from(block.half(2));
        let name = |i: usize| {
            if self.release < 165 {
                decode(block.text(first + i * 9, 32))
            } else {
                self.string(block.word(first + i * 3)).unwrap_or_default()
            }
        };
        (0..count).map(name).collect()
    }

    /// The numbers of the subclasses that show only the lands with a connection. Releases before 16.5 keep no flags
    /// next to the names.
    pub fn connected_only_layers(&self, class: u8) -> BTreeSet<usize> {
        let Some(block) = self.layer_list(class).filter(|_| self.release >= 165) else {
            return BTreeSet::new();
        };
        let flags = |i: usize| block.word(2 + self.wider() + i * 3);
        let layers = 0..usize::from(block.half(2));
        layers.filter(|i| flags(*i) & CONNECTED_ONLY != 0).collect()
    }

    fn layer_list(&self, class: u8) -> Option<Block<'a>> {
        let key = self.layer_lists.get(usize::from(class))?;
        self.get_kind(*key, kind::LAYERS)
    }
}

/// Text in the character set of Western Windows, unless it is UTF-8.
pub(super) fn decode(bytes: &[u8]) -> String {
    crate::text::decode(bytes)
}

/// The length of a block in bytes, or `None` for a kind that is not known or a block that does not fit.
#[expect(
    clippy::match_same_arms,
    reason = "one line per kind in the order of their numbers is easier to check"
)]
fn block_len(data: &[u8], release: Release) -> Option<usize> {
    let since = |r: Release| usize::from(release >= r);
    let (g, h) = (since(172), since(174));
    let word = |n: usize| word_at(data, n * 4).map(|w| w as usize);
    let half = |at: usize| {
        Some(usize::from(u16::from_le_bytes([
            *data.get(at)?,
            *data.get(at + 1)?,
        ])))
    };
    let words = match *data.first()? {
        0x01 => 20 + g,
        0x03 => {
            let head = 3 + g;
            let size = half(head * 4 + 2)?;
            let value = data.get((4 + 2 * g) * 4..)?;
            field_words(data.get(head * 4).copied()?, size, value)?.checked_add(4 + 2 * g)?
        }
        0x04 => 5 + h,
        0x05 => 15 + 2 * g,
        0x06 => 9 + g,
        0x07 => 10 + 2 * g,
        0x08 => 6 + 2 * g,
        0x09 => 11 + g + h,
        0x0A => 17 + g + h,
        0x0C => 14 + 2 * g + h,
        0x0D => 10 + g + h,
        0x0E => 15 + 2 * g,
        0x0F => 6 + g + h + if release >= 190 { 1 } else { 8 },
        0x10 => 8 + g + h,
        0x11 => 6 + h,
        0x12 => 6 + since(165) + h,
        0x14 => 8 + g,
        0x15..=0x17 => 10 + g,
        0x1A => 22,
        0x1B => 14 + g,
        0x1C => padstack_words(data, release)?,
        0x1D => {
            let per_layer = if release == 161 { 12 } else { 14 };
            6 + g + half(20)? * 64 + half(22)? * per_layer
        }
        0x1E => {
            let size = 4 + since(161);
            5 + since(161) + g + word(size)?.div_ceil(4)
        }
        0x1F => {
            let (each, more) = match release {
                175.. => (96, 2),
                172.. => (70, 2),
                162.. => (70, 1),
                _ => (60, 1),
            };
            7 + half(26)? * each + more
        }
        0x20 => 10 + 10 * h,
        0x21 => word(1)?.div_ceil(4),
        0x22 => 10 + g,
        0x23 => 17 + 4 * since(164) + h,
        0x24 => 13 + g,
        0x26 => 5 + g + h,
        0x28 => 17 + 2 * g,
        0x29 => 14,
        0x2A => 2 + h + half(2)? * if release < 165 { 9 } else { 3 },
        0x2B => 17 + since(164) + g,
        0x2C => 9 + 2 * g,
        0x2D => 16 + 2 * g,
        0x2E => 9 + g,
        0x2F => 8,
        0x30 => {
            if g == 1 {
                14 + h + since(181)
            } else {
                11
            }
        }
        0x31 => 6 + h + half(22)?.div_ceil(4),
        0x32 => 19 + 2 * g,
        0x33 => 18 + 2 * g,
        0x34 => 8 + g,
        0x35 => 31,
        0x36 => 7 + g + h + word(3 + g)?.checked_mul(definition_words(half(2)?, release)?)?,
        0x37 => (7 + h).checked_add(word(4)?)?,
        0x38 => 11 + h + if release >= 166 { 2 } else { 5 },
        0x39 => 15,
        0x3A => 4 + h,
        0x3B => 44 + g + word(1)?.div_ceil(4),
        0x3C => (3 + h).checked_add(word(2 + h)?)?,
        0x3E => 11,
        _ => return None,
    };
    // A length of 0 would never end.
    words.checked_mul(4).filter(|len| *len > 0)
}

/// The words of the value of a field.
fn field_words(kind: u8, size: usize, value: &[u8]) -> Option<usize> {
    let half = |at: usize| {
        Some(usize::from(u16::from_le_bytes([
            *value.get(at)?,
            *value.get(at + 1)?,
        ])))
    };
    Some(match kind {
        0x65 => 0,
        0x64 | 0x66 | 0x67 | 0x6A => 1,
        0x69 => 2,
        0x68 | 0x6B | 0x6D..=0x6F | 0x71 | 0x73 | 0x78 => size.div_ceil(4),
        0x6C => (word_at(value, 0)? as usize).checked_add(1)?,
        0x70 | 0x74 => 1 + (half(2)? + 4 * half(0)?).div_ceil(4),
        0xF6 => 20,
        _ if size == 4 || size == 8 => size / 4,
        _ => return None,
    })
}

/// The words of one entry of a table of definitions.
pub(super) fn definition_words(code: usize, release: Release) -> Option<usize> {
    let since = |r: Release| usize::from(release >= r);
    let g = since(172);
    Some(match code {
        0x02 => 22 + 3 * since(164) + 2 * g,
        0x03 => 8 + 8 * g + since(174),
        0x05 => 7 + since(175),
        0x06 => {
            if g == 1 {
                2
            } else {
                52
            }
        }
        0x08 => 8 + usize::from((174..190).contains(&release)) + 8 * g,
        0x0B => 254,
        0x0C => 58,
        0x0D => 50,
        0x0F => 5,
        0x10 => 27 + since(180),
        0x12 => 263,
        _ => return None,
    })
}

/// How a padstack is laid out in a release.
#[derive(Debug, Clone, Copy)]
pub(super) struct PadstackLayout {
    /// The word of its first aperture.
    pub first: usize,
    /// Words per aperture.
    pub each: usize,
    /// Apertures for the whole stack, before those of the copper layers.
    pub fixed: usize,
    /// Apertures per copper layer.
    pub per_layer: usize,
}

impl PadstackLayout {
    pub fn of(release: Release) -> Self {
        if release >= 172 {
            Self {
                first: 48 + 8 * usize::from(release >= 180),
                each: 9,
                fixed: 21,
                per_layer: 4,
            }
        } else {
            let more = usize::from(release >= 165);
            Self {
                first: 21 + more,
                each: 7,
                fixed: 10 + more,
                per_layer: 3,
            }
        }
    }
}

fn padstack_words(data: &[u8], release: Release) -> Option<usize> {
    let layout = PadstackLayout::of(release);
    let layers_at = if release >= 172 { 44 } else { 50 };
    let layers = usize::from(u16::from_le_bytes([
        *data.get(layers_at)?,
        *data.get(layers_at + 1)?,
    ]));
    let rest = usize::from(*data.get(2)?) * if release >= 172 { 10 } else { 8 };
    let apertures = layout.fixed + layers * layout.per_layer;
    // Before 17.2 the last aperture lacks its last word.
    let missing = usize::from(release < 172);
    Some(layout.first + apertures * layout.each - missing + rest)
}
