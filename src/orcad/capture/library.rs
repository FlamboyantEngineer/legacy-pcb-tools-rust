//! The `Library` stream: the version, the fonts and the string table of the whole file, and the page settings.

use super::stream::{Dialect, Reader, Strings};

/// Size of the first text, which has the kind of the file.
const INTRODUCTION: usize = 32;
/// Shortest entry of the string table: a length and a zero.
const SHORTEST_STRING: usize = 3;

/// A font of the file.
#[derive(Debug, Clone, Default)]
pub(super) struct Font {
    /// As Windows counts it: negative for the size of the letters, positive for the height of a line.
    pub height: i64,
    pub bold: bool,
    pub italic: bool,
    pub face: String,
    /// Direction of the text in tenths of a degree.
    pub turn: i64,
}

/// The size and the border of a page.
#[derive(Debug, Clone, Default)]
pub(super) struct PageSettings {
    pub created: u32,
    pub modified: u32,
    /// Nanometres.
    pub width: i64,
    /// Nanometres.
    pub height: i64,
    pub columns: u16,
    pub rows: u16,
    /// Width of the zone strip, nanometres.
    pub strip: i64,
    pub border: bool,
}

/// What the `Library` stream says.
#[derive(Debug, Default)]
pub(super) struct Library {
    pub version: (u16, u16),
    pub fonts: Vec<Font>,
    template_fonts: Vec<u16>,
    pub strings: Strings,
    /// Name of the folder with the topmost pages. Empty in a symbol library.
    pub root: String,
}

/// The names that a `Library` stream starts with.
pub(super) fn is_library(data: &[u8]) -> bool {
    data.starts_with(b"OrCAD Windows ")
}

impl Library {
    pub fn read(data: &[u8]) -> Option<Self> {
        let strings = Strings::default();
        let mut r = Reader::new(data, &strings, Dialect::Framed);
        r.skip(INTRODUCTION)?;
        let version = (r.u16()?, r.u16()?);
        r.dialect = Dialect::of(version.0);
        // When it was made and changed.
        r.skip(4 + 4 + 4)?;
        let fonts = (1..r.u16()?).map(|_| font(&mut r)).collect::<Option<_>>()?;
        let count = match r.dialect {
            Dialect::First => 17,
            Dialect::Old | Dialect::Framed => r.u16()?,
        };
        let template_fonts = (0..count).map(|_| r.u16()).collect::<Option<_>>()?;
        r.skip(8)?;
        for _ in 0..8 {
            r.text()?;
        }
        page_settings(&mut r)?;
        let count = if r.dialect.is_framed() {
            r.u32()? as usize
        } else {
            usize::from(r.u16()?)
        };
        if count > r.remaining() / SHORTEST_STRING {
            return None;
        }
        let strings = (0..count).map(|_| r.text()).collect::<Option<Vec<_>>>()?;
        let is_design = data.starts_with(b"OrCAD Windows Design");
        Some(Self {
            version,
            fonts,
            template_fonts,
            strings: Strings::new(strings),
            root: is_design
                .then(|| root_name(&mut r))
                .flatten()
                .unwrap_or_default(),
        })
    }

    pub fn dialect(&self) -> Dialect {
        Dialect::of(self.version.0)
    }

    /// The font of this number, counted from 1. The number 0 stands for the default font.
    pub fn font(&self, number: usize) -> Option<&Font> {
        let first = || self.template(0);
        match number.checked_sub(1) {
            Some(index) => self.fonts.get(index),
            None => first().or_else(|| self.fonts.first()),
        }
    }

    /// The font that the design template has for this purpose.
    pub fn template(&self, purpose: usize) -> Option<&Font> {
        let number = usize::from(*self.template_fonts.get(purpose)?);
        self.fonts.get(number.checked_sub(1)?)
    }
}

/// The name of the topmost folder, which follows the alias names of parts.
fn root_name(r: &mut Reader<'_>) -> Option<String> {
    for _ in 0..r.count()? {
        r.text()?;
        r.text()?;
    }
    r.skip(8)?;
    r.text()
}

fn font(r: &mut Reader<'_>) -> Option<Font> {
    let height = r.i32()?;
    r.skip(4)?;
    let turn = r.i32()?;
    r.skip(4)?;
    let weight = r.i32()?;
    let italic = r.u8()? != 0;
    r.skip(7)?;
    let face = r.bytes(32)?;
    let face = face.split(|b| *b == 0).next().unwrap_or_default();
    Some(Font {
        height,
        bold: weight >= 600,
        italic,
        face: crate::text::decode(face),
        turn,
    })
}

/// The settings of a page, 156 bytes in all versions.
pub(super) fn page_settings(r: &mut Reader<'_>) -> Option<PageSettings> {
    let created = r.u32()?;
    let modified = r.u32()?;
    r.skip(16)?;
    let width = r.u32()?;
    let height = r.u32()?;
    r.skip(4 + 2)?;
    let columns = r.u16()?;
    let rows = r.u16()?;
    r.skip(2)?;
    let strip = r.u32()?;
    r.skip(4 + 48 + 6 * 4)?;
    let metric = r.u32()? != 0;
    let displayed = r.u32()? != 0;
    let printed = r.u32()? != 0;
    r.skip(5 * 4)?;
    // Thousandths of a millimetre, or of an inch.
    let unit = if metric { 1_000 } else { 25_400 };
    Some(PageSettings {
        created,
        modified,
        width: i64::from(width) * unit,
        height: i64::from(height) * unit,
        columns,
        rows,
        strip: i64::from(strip) * unit,
        border: displayed || printed,
    })
}
