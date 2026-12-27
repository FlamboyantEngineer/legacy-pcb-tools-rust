//! Pictures and other documents that a schematic embeds.

use ecad_model::Diagnostic;
use ecad_model::geometry::Point;

use super::super::data::EmbeddedObject;
use super::pools::Record;
use crate::compound::{Compound, is_compound};
use crate::notes::Notes;

/// The text that follows each object.
const CLASS: &[u8] = b"{F4997D70-AF8A-11D0-A373-000000000000}";
/// The first bytes of the compound file of an object.
const COMPOUND: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
/// Most bytes between the end of an object and the compound file of the next.
const MAX_WRAPPER: usize = 256;
/// The header of a bitmap file, and that of the device-independent bitmap behind it.
const BITMAP_HEADER: usize = 14;
const BITMAP_INFO: usize = 40;

/// Reads the objects behind the tables. One without a picture that can be shown is noted.
pub(super) fn read(mut rest: &[u8], notes: &mut Notes) -> Vec<EmbeddedObject> {
    let count = Record(rest).u32(0) as usize;
    rest = rest.get(4..).unwrap_or_default();
    let mut objects = Vec::new();
    while objects.len() < count {
        let Some((object, after)) = next(rest) else {
            let note = Diagnostic::warning(
                "pads.sch.object",
                "An embedded object is damaged. It is left out.",
            );
            notes.add(note, "");
            break;
        };
        rest = after;
        if object.mime.is_empty() {
            let note = Diagnostic::info(
                "pads.sch.object-kind",
                "An embedded object is no simple picture. It is left out.",
            );
            notes.add(note, format!("sheet {}", object.sheet.saturating_add(1)));
        }
        objects.push(object);
    }
    objects
}

/// An object: a compound file behind its length, the class, a size, the place on the sheet and the sheet.
fn next(rest: &[u8]) -> Option<(EmbeddedObject, &[u8])> {
    let head = rest.get(..MAX_WRAPPER.min(rest.len()))?;
    let start = head.windows(COMPOUND.len()).position(|w| w == COMPOUND)?;
    let len = Record(rest.get(start.checked_sub(4)?..)?).u32(0) as usize;
    let (file, after) = rest.get(start..)?.split_at_checked(len)?;
    let tail = after.strip_prefix(CLASS)?;
    let record = Record(tail.get(..40)?);
    let place = |at: usize| {
        // The same numbers as on the sheet, but four bytes long.
        let length = |at| super::mils(f64::from(record.i32(at)) * 2.0 + 32000.0);
        Point::new(length(at), length(at + 4))
    };
    let (a, b) = (place(16), place(24));
    let (mime, data) = picture(file).unwrap_or_default();
    let object = EmbeddedObject {
        sheet: record.u32(32) as usize,
        min: Point::new(a.x.min(b.x), a.y.min(b.y)),
        max: Point::new(a.x.max(b.x), a.y.max(b.y)),
        mime,
        data,
    };
    Some((object, tail.get(40..)?))
}

/// The picture in the streams of an object.
fn picture(file: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    if !is_compound(file) {
        return None;
    }
    let file = Compound::open(file)?;
    let paths: Vec<String> = file.streams().map(str::to_owned).collect();
    let mut streams = paths.iter().filter_map(|path| file.stream(path));
    streams.find_map(|stream| image(&stream))
}

/// The image in a stream: at its start, or behind the length that a native object has.
fn image(stream: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    [0, 4].into_iter().find_map(|start| {
        let data = stream.get(start..)?;
        let mime = match data {
            [0x89, b'P', b'N', b'G', ..] => "image/png",
            [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
            [b'G', b'I', b'F', b'8', ..] => "image/gif",
            _ if is_bitmap(data) => {
                // Other bytes of the program can follow the picture.
                let len = Record(data).u32(2) as usize;
                return Some(("image/bmp", data.get(..len).unwrap_or(data).to_vec()));
            }
            _ => return bare_bitmap(data).map(|file| ("image/bmp", file)),
        };
        Some((mime, data.to_vec()))
    })
}

fn is_bitmap(data: &[u8]) -> bool {
    let header = Record(data);
    data.starts_with(b"BM")
        && data.len() > BITMAP_HEADER + BITMAP_INFO
        && header.u32(BITMAP_HEADER) as usize >= BITMAP_INFO
        && (header.u32(10) as usize) < data.len()
}

/// A bitmap without the header of a bitmap file, which is put before it.
fn bare_bitmap(data: &[u8]) -> Option<Vec<u8>> {
    let info = Record(data);
    let (planes, bits) = (info.u16(12), info.u16(14));
    let is_info = data.len() > BITMAP_INFO && info.u32(0) as usize == BITMAP_INFO && planes == 1;
    if !is_info || !matches!(bits, 1 | 4 | 8 | 16 | 24 | 32) {
        return None;
    }
    let colors = match (info.u32(32), bits) {
        (0, 1 | 4 | 8) => 1 << bits,
        (count, _) => count as usize,
    };
    // Three masks follow in the format with bit fields.
    let masks = if info.u32(16) == 3 { 12 } else { 0 };
    let pixels = colors
        .checked_mul(4)?
        .checked_add(BITMAP_HEADER + BITMAP_INFO + masks)?;
    let len = data.len().checked_add(BITMAP_HEADER)?;
    if pixels >= len {
        return None;
    }
    let mut file = b"BM".to_vec();
    file.extend(u32::try_from(len).ok()?.to_le_bytes());
    file.extend([0; 4]);
    file.extend(u32::try_from(pixels).ok()?.to_le_bytes());
    file.extend(data);
    Some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_found_in_streams() {
        // LG-PSCH-2.5
        let mut native = 8_u32.to_le_bytes().to_vec();
        native.extend(b"\x89PNG\r\n\x1a\n");
        assert_eq!(
            image(&native),
            Some(("image/png", b"\x89PNG\r\n\x1a\n".to_vec()))
        );
        assert_eq!(image(b"a metafile or a text"), None);
        // One pixel with 24 bits, without the header of a file.
        let mut bare = vec![0; 44];
        for (at, value) in [(0, 40), (4, 1), (8, 1), (12, 1), (14, 24)] {
            bare[at] = value;
        }
        let (mime, file) = image(&bare).expect("a bitmap");
        assert_eq!((mime, file.len()), ("image/bmp", 58));
        assert_eq!(file[..14], [66, 77, 58, 0, 0, 0, 0, 0, 0, 0, 54, 0, 0, 0]);
        assert_eq!(image(&file), Some(("image/bmp", file.clone())));
    }
}
