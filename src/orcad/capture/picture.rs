//! Pictures on pages and in symbols: bitmaps, and the files that other programs put into a page.

use crate::compound::Compound;

/// Length of the header that a bitmap file has in front of the bitmap itself.
const FILE_HEADER: u32 = 14;
/// What stands between a preview and the picture itself, in digits its length and the bytes.
const PICTURE_MARK: &[u8] = b"~~CI_IMAGE~~";
/// Where the length of the compound file stands in an embedded object, just before the file.
const OBJECT_LENGTH: usize = 22;

/// A picture as a type and the bytes of a file of that type. `None` for a kind that viewers do not show.
pub(super) fn image(data: &[u8], is_object: bool) -> Option<(&'static str, Vec<u8>)> {
    if !is_object {
        return known(data).or_else(|| bitmap(data));
    }
    let marked = data
        .windows(PICTURE_MARK.len())
        .position(|w| w == PICTURE_MARK);
    if let Some(picture) = marked.and_then(|at| data.get(at + PICTURE_MARK.len()..)) {
        return any_known(picture);
    }
    let file = data.get(OBJECT_LENGTH + 4..)?;
    let file = Compound::open(file)?;
    let streams: Vec<Vec<u8>> = file
        .streams()
        .filter_map(|path| file.stream(path))
        .collect();
    streams.iter().find_map(|stream| any_known(stream))
}

/// The type of a picture file, by how it starts.
fn kind(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if data.starts_with(b"GIF8") {
        Some("image/gif")
    } else if data.starts_with(b"BM") && data.get(6..10) == Some(&[0; 4]) {
        Some("image/bmp")
    } else {
        None
    }
}

fn known(data: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    kind(data).map(|kind| (kind, data.to_vec()))
}

/// A picture file that starts anywhere in the bytes.
fn any_known(data: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    let starts = (0..data.len()).filter_map(|at| data.get(at..));
    let mut found = starts.filter_map(known);
    found.next()
}

/// A bitmap without its file header, as a bitmap file.
fn bitmap(data: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    let word = |at: usize| {
        let bytes = data.get(at..at + 4)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    let header = word(0).filter(|len| (40..=124).contains(len))?;
    let bits = word(12)? >> 16;
    let colors = match (word(32)?, bits) {
        (0, 1 | 4 | 8) => 1 << bits,
        (0, _) => 0,
        (colors, _) => colors.min(1 << 16),
    };
    // Compression 3 of the short header has three masks behind it.
    let masks = if header == 40 && word(16)? == 3 {
        12
    } else {
        0
    };
    let len = u32::try_from(data.len()).ok()?;
    let mut file = b"BM".to_vec();
    file.extend((len.checked_add(FILE_HEADER)?).to_le_bytes());
    file.extend([0; 4]);
    file.extend((FILE_HEADER + header + masks + colors * 4).to_le_bytes());
    file.extend_from_slice(data);
    Some(("image/bmp", file))
}
