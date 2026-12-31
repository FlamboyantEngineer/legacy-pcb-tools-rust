//! Pictures on pages and in symbols: bitmaps, and the files that other programs put into a page.

use crate::compound::Compound;

/// Length of the header that a bitmap file has in front of the bitmap itself.
const FILE_HEADER: u32 = 14;
/// Separates a bitmap preview from the length and bytes of the original file.
const PICTURE_MARK: &[u8] = b"~~CI_IMAGE~~";
/// Where the length of the compound file stands in an embedded object, just before the file.
const OBJECT_LENGTH: usize = 22;

/// A picture as a type and the bytes of a file of that type. `None` for a kind that viewers do not show.
pub(super) fn image(data: &[u8], is_object: bool) -> Option<(&'static str, Vec<u8>)> {
    if !is_object && let Some(file) = known(data) {
        return Some(file);
    }
    let marked = data
        .windows(PICTURE_MARK.len())
        .position(|w| w == PICTURE_MARK);
    if let Some(picture) = marked.and_then(|at| data.get(at + PICTURE_MARK.len()..)) {
        let (&count, rest) = picture.strip_prefix(&[0])?.split_first()?;
        let (digits, file) = rest.split_at_checked(usize::from(count))?;
        if !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let length = str::from_utf8(digits).ok()?.parse::<usize>().ok()?;
        return known(file.get(..length)?);
    }
    if !is_object {
        return bitmap(data);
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

#[cfg(test)]
mod tests {
    use super::image;

    #[test]
    fn a_bitmap_preview_gives_way_to_the_marked_file() {
        // LG-CAPTURE-3.4: a one-pixel, 24-bit bitmap followed by a compressed picture.
        let mut data = vec![0; 44];
        data[..16].copy_from_slice(b"(\0\0\0\x01\0\0\0\x01\0\0\0\x01\0\x18\0");
        assert_eq!(image(&data, false).unwrap().0, "image/bmp");
        data.extend(b"~~CI_IMAGE~~\0\x0210\x89PNG\r\n\x1a\nabextra");
        for is_object in [false, true] {
            assert_eq!(
                image(&data, is_object),
                Some(("image/png", b"\x89PNG\r\n\x1a\nab".to_vec()))
            );
        }
    }

    #[test]
    fn a_marked_picture_stays_within_its_declared_length() {
        // LG-CAPTURE-3.4, LG-CAPTURE-6.1
        for length in ["2", "4", "+3", "18446744073709551616"] {
            let mut data = b"~~CI_IMAGE~~\0".to_vec();
            data.push(length.len() as u8);
            data.extend(length.as_bytes());
            data.extend([0xff, 0xd8, 0xff]);
            assert!(image(&data, false).is_none());
            assert!(image(&data, true).is_none());
        }
    }
}
