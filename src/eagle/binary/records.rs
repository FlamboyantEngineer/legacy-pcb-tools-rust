//! The records of the stream and what is inside them.

/// The length of a record.
pub(super) const LEN: usize = 24;
/// How deep records can be inside each other. The deepest real one is a corner of a polygon in a package in a library
/// in a schematic.
const DEEPEST: usize = 12;
/// The first byte of a text that is too long for its field and is in the list of texts instead.
const LONG: u8 = 0x7F;

/// Where a device has the names of its technologies.
pub(super) const TECHNOLOGIES: usize = 6;

/// What a record is, by its first byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Drawing,
    Layer,
    Schematic,
    Library,
    DeviceSets,
    Symbols,
    Packages,
    Sheet,
    Board,
    Signal,
    Symbol,
    Package,
    Net,
    Segment,
    Polygon,
    Wire,
    Circle,
    Rectangle,
    Junction,
    Hole,
    Via,
    Pad,
    Smd,
    Pin,
    Gate,
    Element,
    ElementName,
    Instance,
    Text,
    Label,
    NameText,
    ValueText,
    Device,
    DeviceSet,
    Part,
    Bus,
    Connections,
    PinRef,
    ContactRef,
    PartText,
    GateText,
    PlacedAttribute,
    Attribute,
    Frame,
    XrefText,
}

const CODES: [(u8, Kind); 45] = [
    (0x10, Kind::Drawing),
    (0x13, Kind::Layer),
    (0x14, Kind::Schematic),
    (0x15, Kind::Library),
    (0x17, Kind::DeviceSets),
    (0x18, Kind::Symbols),
    (0x19, Kind::Packages),
    (0x1A, Kind::Sheet),
    (0x1B, Kind::Board),
    (0x1C, Kind::Signal),
    (0x1D, Kind::Symbol),
    (0x1E, Kind::Package),
    (0x1F, Kind::Net),
    (0x20, Kind::Segment),
    (0x21, Kind::Polygon),
    (0x22, Kind::Wire),
    (0x25, Kind::Circle),
    (0x26, Kind::Rectangle),
    (0x27, Kind::Junction),
    (0x28, Kind::Hole),
    (0x29, Kind::Via),
    (0x2A, Kind::Pad),
    (0x2B, Kind::Smd),
    (0x2C, Kind::Pin),
    (0x2D, Kind::Gate),
    (0x2E, Kind::Element),
    (0x2F, Kind::ElementName),
    (0x30, Kind::Instance),
    (0x31, Kind::Text),
    (0x33, Kind::Label),
    (0x34, Kind::NameText),
    (0x35, Kind::ValueText),
    (0x36, Kind::Device),
    (0x37, Kind::DeviceSet),
    (0x38, Kind::Part),
    (0x3A, Kind::Bus),
    (0x3C, Kind::Connections),
    (0x3D, Kind::PinRef),
    (0x3E, Kind::ContactRef),
    (0x3F, Kind::PartText),
    (0x40, Kind::GateText),
    (0x41, Kind::PlacedAttribute),
    (0x42, Kind::Attribute),
    (0x43, Kind::Frame),
    (0x44, Kind::XrefText),
];

/// Where a count of records is, and how many bytes it has.
type Count = (usize, usize);
/// Where a text is, and its longest length.
type Field = (usize, usize);

impl Kind {
    pub fn of(code: u8) -> Option<Self> {
        let found = CODES.iter().find(|(c, _)| *c == code)?;
        Some(found.1)
    }

    pub fn code(self) -> u8 {
        let found = CODES.iter().find(|(_, k)| *k == self);
        found.map_or(0, |(code, _)| *code)
    }

    /// The groups of records inside, in the order of the stream. A count is of all records in the group, with those that
    /// are deeper.
    fn groups(self, major: u8) -> &'static [Count] {
        match self {
            // Version 4 knows no attributes and leaves something else in the place of their count.
            Self::Schematic if major < 5 => &[(4, 4), (8, 4)],
            Self::Schematic => &[(12, 4), (4, 4), (8, 4)],
            Self::Library => &[(4, 4), (8, 4), (12, 4)],
            Self::DeviceSets | Self::Symbols | Self::Packages => &[(4, 4)],
            Self::Sheet => &[(2, 2), (12, 4), (16, 4), (20, 4)],
            Self::Board => &[(12, 4), (2, 2), (16, 4), (20, 4)],
            Self::DeviceSet => &[(4, 2), (2, 2)],
            Self::Signal
            | Self::Symbol
            | Self::Package
            | Self::Net
            | Self::Segment
            | Self::Polygon
            | Self::Element
            | Self::Instance
            | Self::Device
            | Self::Part
            | Self::Bus => &[(2, 2)],
            _ => &[],
        }
    }

    /// The texts. Of the long ones in a record the last comes first in the list of texts.
    fn texts(self, major: u8) -> &'static [Field] {
        match self {
            Self::Layer => &[(15, 9)],
            Self::Library
            | Self::DeviceSets
            | Self::Symbols
            | Self::Signal
            | Self::Symbol
            | Self::Net
            | Self::Gate => &[(16, 8)],
            Self::Packages => &[(16, 8), (10, 6)],
            Self::Package => &[(18, 6), (13, 5)],
            Self::Pad | Self::Smd if major < 4 => &[(16, 8)],
            Self::Schematic | Self::Pad | Self::Smd => &[(19, 5)],
            Self::Pin => &[(14, 10)],
            Self::ElementName => &[(10, 14), (2, 8)],
            Self::Text
            | Self::Label
            | Self::NameText
            | Self::ValueText
            | Self::PartText
            | Self::GateText
            | Self::PlacedAttribute
            | Self::XrefText => &[(18, 6)],
            Self::Device => &[(19, 5), (TECHNOLOGIES, 13)],
            Self::DeviceSet => &[(18, 6), (13, 5), (8, 5)],
            Self::Part => &[(16, 8), (11, 5)],
            Self::Bus => &[(4, 20)],
            Self::Attribute => &[(7, 17), (2, 5)],
            _ => &[],
        }
    }
}

/// A record with what is inside it.
#[derive(Debug, Clone)]
pub(super) struct Record<'a> {
    /// None for a record that is not known.
    pub kind: Option<Kind>,
    data: &'a [u8; LEN],
    /// The texts with their places.
    texts: Vec<(usize, String)>,
    groups: Vec<Vec<Self>>,
}

impl<'a> Record<'a> {
    /// A record alone, without its texts and what is inside.
    pub fn plain(data: &'a [u8; LEN]) -> Self {
        Self {
            kind: Kind::of(data[0]),
            data,
            texts: Vec::new(),
            groups: Vec::new(),
        }
    }

    fn bytes<const N: usize>(&self, at: usize) -> [u8; N] {
        let bytes = self.data.get(at..).and_then(<[u8]>::first_chunk);
        bytes.copied().unwrap_or([0; N])
    }

    pub fn byte(&self, at: usize) -> u8 {
        self.data.get(at).copied().unwrap_or_default()
    }

    pub fn u16_at(&self, at: usize) -> u16 {
        u16::from_le_bytes(self.bytes(at))
    }

    pub fn u32_at(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.bytes(at))
    }

    /// A coordinate, in tenths of a micrometre.
    pub fn i32_at(&self, at: usize) -> i64 {
        i32::from_le_bytes(self.bytes(at)).into()
    }

    /// A width or size that is stored as its half, in tenths of a micrometre.
    pub fn doubled(&self, at: usize) -> i64 {
        i64::from(self.u16_at(at)) * 2
    }

    /// The bytes from here to the end of the record.
    pub fn rest(&self, at: usize) -> &'a [u8] {
        self.data.get(at..).unwrap_or_default()
    }

    /// The text at a place.
    pub fn text(&self, at: usize) -> &str {
        let found = self.texts.iter().find(|(place, _)| *place == at);
        found.map_or("", |(_, text)| text)
    }

    /// The records in one of the groups.
    pub fn group(&self, index: usize) -> &[Self] {
        self.groups.get(index).map_or(&[], Vec::as_slice)
    }

    /// The records of one kind in all groups.
    pub fn all(&self, kind: Kind) -> impl Iterator<Item = &Self> {
        let inside = self.groups.iter().flatten();
        inside.filter(move |r| r.kind == Some(kind))
    }
}

/// Puts the records of the stream inside each other, by their counts, and gives them their texts.
pub(super) fn tree<'a>(
    records: &'a [[u8; LEN]],
    major: u8,
    texts: std::slice::Iter<'_, &[u8]>,
) -> Vec<Record<'a>> {
    let mut stream = Stream {
        records,
        major,
        texts,
    };
    stream.take(records.len(), 0)
}

struct Stream<'a, 't> {
    records: &'a [[u8; LEN]],
    major: u8,
    texts: std::slice::Iter<'t, &'t [u8]>,
}

impl<'a> Stream<'a, '_> {
    /// The next `count` records, with those that are deeper counted.
    fn take(&mut self, count: usize, depth: usize) -> Vec<Record<'a>> {
        let end = self.records.len().saturating_sub(count);
        let mut found = Vec::new();
        while self.records.len() > end
            && let Some((data, rest)) = self.records.split_first()
        {
            self.records = rest;
            let mut record = Record::plain(data);
            if let Some(kind) = record.kind {
                record.texts = self.read_texts(&record, kind);
                if depth < DEEPEST {
                    record.groups = self.read_groups(&record, kind, end, depth);
                }
            }
            found.push(record);
        }
        found
    }

    fn read_texts(&mut self, record: &Record<'_>, kind: Kind) -> Vec<(usize, String)> {
        let fields = kind.texts(self.major);
        let mut read = |&(at, longest): &Field| {
            let field = record.rest(at);
            let field = field.get(..longest).unwrap_or(field);
            let field = if field.first() == Some(&LONG) {
                self.texts.next().copied().unwrap_or_default()
            } else {
                until_zero(field)
            };
            let text = if (kind, at) == (Kind::Device, TECHNOLOGIES) {
                // The highest bit is a mark here, so it is kept as it is.
                field.iter().copied().map(char::from).collect()
            } else {
                crate::text::decode(field)
            };
            (at, text)
        };
        fields.iter().map(&mut read).collect()
    }

    fn read_groups(
        &mut self,
        record: &Record<'_>,
        kind: Kind,
        end: usize,
        depth: usize,
    ) -> Vec<Vec<Record<'a>>> {
        let groups = kind.groups(self.major);
        let mut read = |&(at, width): &Count| {
            let count = if width == 2 {
                u32::from(record.u16_at(at))
            } else {
                record.u32_at(at)
            };
            // Damaged counts reach no further than the record that this one is in.
            let left = self.records.len().saturating_sub(end);
            self.take(left.min(count as usize), depth + 1)
        };
        groups.iter().map(&mut read).collect()
    }
}

/// The text up to the first zero byte.
pub(super) fn until_zero(bytes: &[u8]) -> &[u8] {
    bytes.split(|b| *b == 0).next().unwrap_or_default()
}
