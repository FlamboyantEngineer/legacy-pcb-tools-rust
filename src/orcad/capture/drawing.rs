//! The drawn primitives of symbols and of free drawings on a page.

use super::stream::Reader;

/// Most primitives of one symbol, also inside its vectors.
const MAX_PRIMITIVES: usize = 100_000;

const RECTANGLE: u8 = 40;
const LINE: u8 = 41;
const ARC: u8 = 42;
const ELLIPSE: u8 = 43;
const POLYGON: u8 = 44;
const POLYLINE: u8 = 45;
const TEXT: u8 = 46;
const BITMAP: u8 = 47;
const VECTOR: u8 = 48;
const BEZIER: u8 = 87;
const OLE_OBJECT: u8 = 90;

/// Farthest coordinate that is kept, in units.
pub(super) const FARTHEST: i64 = 4_000_000;

/// A point in units of a hundredth of an inch, Y down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, PartialOrd, Ord)]
pub(super) struct Spot {
    pub x: i64,
    pub y: i64,
}

impl Spot {
    pub const fn new(x: i64, y: i64) -> Self {
        Self { x, y }
    }

    pub fn plus(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }

    /// Reads a point. Those of a damaged file stay near enough to be multiplied and drawn.
    pub fn read(r: &mut Reader<'_>) -> Option<Self> {
        let mut number = || Some(r.i32()?.clamp(-FARTHEST, FARTHEST));
        Some(Self::new(number()?, number()?))
    }

    /// The square of the distance to another point.
    pub fn distance_squared(self, other: Self) -> i64 {
        let (dx, dy) = (self.x - other.x, self.y - other.y);
        dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy))
    }
}

/// A box with its smaller corner first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Extent {
    pub low: Spot,
    pub high: Spot,
}

impl Extent {
    pub fn of(a: Spot, b: Spot) -> Self {
        Self {
            low: Spot::new(a.x.min(b.x), a.y.min(b.y)),
            high: Spot::new(a.x.max(b.x), a.y.max(b.y)),
        }
    }

    pub fn width(self) -> i64 {
        self.high.x - self.low.x
    }

    pub fn height(self) -> i64 {
        self.high.y - self.low.y
    }

    pub fn contains(self, spot: Spot) -> bool {
        (self.low.x..=self.high.x).contains(&spot.x) && (self.low.y..=self.high.y).contains(&spot.y)
    }
}

/// What a primitive draws.
#[derive(Debug, Clone)]
pub(super) enum Figure {
    Rectangle(Spot, Spot),
    Ellipse(Spot, Spot),
    Line(Spot, Spot),
    /// The two corners of the box of the whole ellipse, then the start and the end. It runs counter-clockwise as
    /// seen on the page.
    Arc([Spot; 4]),
    Polygon(Vec<Spot>),
    Polyline(Vec<Spot>),
    Bezier(Vec<Spot>),
    Text {
        corners: [Spot; 2],
        font: usize,
        text: String,
    },
    /// A picture in the box, with the bytes as stored.
    Picture {
        corners: [Spot; 2],
        data: Vec<u8>,
        ole: bool,
    },
}

/// The pattern of the inside of a closed figure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Inside {
    Solid,
    Empty,
    Hatched,
}

/// A figure and how it is drawn.
#[derive(Debug, Clone)]
pub(super) struct Primitive {
    pub figure: Figure,
    pub line_style: u32,
    pub line_width: u32,
    pub inside: Inside,
}

impl Primitive {
    fn plain(figure: Figure) -> Self {
        Self {
            figure,
            line_style: 5,
            line_width: 3,
            inside: Inside::Empty,
        }
    }

    fn moved(mut self, by: Spot) -> Self {
        let points: &mut [Spot] = match &mut self.figure {
            Figure::Rectangle(a, b) | Figure::Ellipse(a, b) | Figure::Line(a, b) => {
                *b = b.plus(by);
                std::slice::from_mut(a)
            }
            Figure::Arc(points) => points,
            Figure::Polygon(points) | Figure::Polyline(points) | Figure::Bezier(points) => points,
            Figure::Text { corners, .. } | Figure::Picture { corners, .. } => corners,
        };
        for point in points {
            *point = point.plus(by);
        }
        self
    }
}

/// Reads the primitives of a symbol. The parts of a vector come as single primitives at their place.
pub(super) fn primitives(r: &mut Reader<'_>) -> Option<Vec<Primitive>> {
    let count = r.count()?;
    let mut all = Vec::new();
    for index in 0..count {
        primitive(r, Spot::default(), 0, &mut all)?;
        if r.dialect.is_framed() && index + 1 < count && r.peek(8) == Some(&[0; 8]) {
            r.skip(8)?;
        }
    }
    Some(all)
}

fn primitive(r: &mut Reader<'_>, by: Spot, depth: usize, all: &mut Vec<Primitive>) -> Option<()> {
    if all.len() >= MAX_PRIMITIVES {
        return None;
    }
    let kind = r.u8()?;
    // Inside a vector the kind occupies two bytes, including for a nested vector.
    if depth > 0 && r.u8()? != 0 {
        return None;
    }
    if kind == VECTOR {
        return vector(r, by, depth + 1, all);
    }
    let figure = if r.dialect.is_framed() {
        if r.u8()? != kind {
            return None;
        }
        with_length(r, kind)?
    } else {
        fields(r, kind)?
    };
    all.push(figure.moved(by));
    Some(())
}

/// A group of primitives with an origin and a name.
fn vector(r: &mut Reader<'_>, by: Spot, depth: usize, all: &mut Vec<Primitive>) -> Option<()> {
    if depth > 16 {
        return None;
    }
    let frame = r.frame()?;
    if frame.kind != VECTOR {
        return None;
    }
    r.inside(&frame, |r, _| {
        let origin = Spot::new(r.i16()?, r.i16()?).plus(by);
        for _ in 0..r.count()? {
            primitive(r, origin, depth, all)?;
        }
        // Its name.
        r.text()?;
        Some(())
    })?;
    Some(())
}

/// A primitive of version 3: its length, four zeros and the fields. The length counts itself and the zeros in some
/// files and not in others, so the fields decide where it ends. A text has eight unknown bytes behind it.
fn with_length(r: &mut Reader<'_>, kind: u8) -> Option<Primitive> {
    let start = r.position();
    let len = r.u32()? as usize;
    if r.u32()? != 0 {
        return None;
    }
    let read = if kind == OLE_OBJECT {
        let corners = [Spot::read(r)?, Spot::read(r)?];
        r.skip(16)?;
        let data = r.bytes(len.checked_sub(r.position() - start)?)?;
        Primitive::plain(Figure::Picture {
            corners,
            data: data.to_vec(),
            ole: true,
        })
    } else {
        fields(r, kind)?
    };
    let used = r.position() - start;
    if kind == TEXT {
        let full = start.checked_add(len)?.checked_add(8)?;
        let end = full.min(r.position() + r.remaining());
        r.seek(end)?;
    } else if used != len && used != len.checked_add(8)? {
        return None;
    }
    r.skip_mark()?;
    Some(read)
}

fn fields(r: &mut Reader<'_>, kind: u8) -> Option<Primitive> {
    let mut read = Primitive::plain(Figure::Line(Spot::default(), Spot::default()));
    if matches!(kind, POLYGON | POLYLINE | BEZIER) {
        outline(r, &mut read)?;
        if kind == POLYGON {
            read.inside = inside(r)?;
        }
        let mut points = Vec::new();
        for _ in 0..r.count()? {
            let (y, x) = (r.i16()?, r.i16()?);
            points.push(Spot::new(x, y));
        }
        read.figure = match kind {
            POLYGON => Figure::Polygon(points),
            BEZIER => Figure::Bezier(points),
            _ => Figure::Polyline(points),
        };
        return Some(read);
    }
    let corners @ [a, b] = [Spot::read(r)?, Spot::read(r)?];
    read.figure = match kind {
        RECTANGLE => Figure::Rectangle(a, b),
        ELLIPSE => Figure::Ellipse(a, b),
        LINE => Figure::Line(a, b),
        ARC => Figure::Arc([a, b, Spot::read(r)?, Spot::read(r)?]),
        TEXT => {
            r.skip(8)?;
            let font = usize::from(r.u16()?);
            r.skip(2)?;
            let text = r.text()?;
            Figure::Text {
                corners,
                font,
                text,
            }
        }
        BITMAP => {
            r.skip(16)?;
            let len = r.u32()? as usize;
            let data = r.bytes(len)?.to_vec();
            Figure::Picture {
                corners,
                data,
                ole: false,
            }
        }
        _ => return None,
    };
    if matches!(kind, RECTANGLE | ELLIPSE | LINE | ARC) {
        outline(r, &mut read)?;
    }
    if matches!(kind, RECTANGLE | ELLIPSE) {
        read.inside = inside(r)?;
    }
    Some(read)
}

fn outline(r: &mut Reader<'_>, primitive: &mut Primitive) -> Option<()> {
    primitive.line_style = r.u32()?;
    primitive.line_width = r.u32()?;
    Some(())
}

/// The fill and the pattern of its hatching.
fn inside(r: &mut Reader<'_>) -> Option<Inside> {
    let fill = r.u32()?;
    r.skip(4)?;
    Some(match fill {
        0 => Inside::Solid,
        2 => Inside::Hatched,
        _ => Inside::Empty,
    })
}

#[cfg(test)]
mod tests {
    use super::super::stream::{Dialect, Strings};
    use super::*;

    #[test]
    fn nested_vectors_share_the_symbol_limit_and_add_their_origins() {
        // LG-CAPTURE-3.1, LG-CAPTURE-6.1
        let mut data = vec![VECTOR, VECTOR, 0, 0, 3, 0, 4, 0, 1, 0];
        data.extend([VECTOR, 0, VECTOR, 0, 0, 5, 0, 6, 0, 2, 0]);
        for _ in 0..2 {
            data.extend([LINE, 0]);
            data.extend([0; 24]);
        }
        data.extend([0; 6]); // Both vector names are empty.
        let strings = Strings::default();
        let mut reader = Reader::new(&data, &strings, Dialect::Old);
        let zero = Spot::default();
        let mut all = Vec::with_capacity(MAX_PRIMITIVES);
        all.resize(
            MAX_PRIMITIVES - 1,
            Primitive::plain(Figure::Line(zero, zero)),
        );
        assert!(primitive(&mut reader, zero, 0, &mut all).is_none());
        assert_eq!(all.len(), MAX_PRIMITIVES);
        let end = Spot::new(8, 10);
        assert!(
            matches!(all.last().map(|p| &p.figure), Some(Figure::Line(a, b)) if *a == end && *b == end)
        );
    }

    #[test]
    fn a_framed_picture_stays_within_its_record() {
        // LG-CAPTURE-1.3, LG-CAPTURE-6.1
        let picture = |length: u32| {
            let mut data = vec![1, 0, OLE_OBJECT, OLE_OBJECT];
            data.extend(length.to_le_bytes());
            data.extend([0; 36]);
            data.extend([7, 8, 9]);
            primitives(&mut Reader::new(
                &data,
                &Strings::default(),
                Dialect::Framed,
            ))
        };
        let read = picture(42).unwrap();
        assert!(
            matches!(&read[0].figure, Figure::Picture { data, .. } if data.as_slice() == [7, 8])
        );
        for length in [39, 44, u32::MAX] {
            assert!(picture(length).is_none());
        }
    }
}
