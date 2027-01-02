//! Character sets of the older files.

use std::borrow::Cow;

/// The characters 0x80 to 0x9F of Windows-1252. The five it leaves open stay control characters.
const WINDOWS: [char; 32] = [
    '\u{20ac}', '\u{81}', '\u{201a}', '\u{192}', '\u{201e}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{2c6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8d}', '\u{17d}', '\u{8f}',
    '\u{90}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{2dc}', '\u{2122}', '\u{161}', '\u{203a}', '\u{153}', '\u{9d}', '\u{17e}', '\u{178}',
];

/// The start of a text after an optional UTF-8 byte order mark and white space.
pub(crate) fn start(bytes: &[u8]) -> &[u8] {
    without_mark(bytes).trim_ascii_start()
}

fn without_mark(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)
}

/// Text that is UTF-8, or else Windows-1252.
pub(crate) fn decode(bytes: &[u8]) -> String {
    borrow_or_decode(bytes).into_owned()
}

/// A text file in memory. Only a Windows code page needs a separate buffer.
pub(crate) fn borrow_or_decode(bytes: &[u8]) -> Cow<'_, str> {
    let bytes = without_mark(bytes);
    std::str::from_utf8(bytes).map_or_else(|_| Cow::Owned(windows(bytes)), Cow::Borrowed)
}

/// A file that names Windows-1252 takes its bytes literally, even when they form valid UTF-8.
pub(crate) fn windows(bytes: &[u8]) -> String {
    let char_of = |b: &u8| match WINDOWS.get(usize::from(*b).wrapping_sub(0x80)) {
        Some(c) => *c,
        None => char::from(*b),
    };
    bytes.iter().map(char_of).collect()
}

#[cfg(test)]
mod tests {
    use super::{Cow, borrow_or_decode, decode};

    #[test]
    fn text_is_utf8_or_windows() {
        // LG-CORE-1.4
        assert_eq!(decode("µF".as_bytes()), "µF");
        assert!(matches!(
            borrow_or_decode("µF".as_bytes()),
            Cow::Borrowed("µF")
        ));
        assert_eq!(decode(b"\xB5F \x80 \xFF"), "µF € ÿ");
        assert_eq!(decode(b"\xEF\xBB\xBFa"), "a");
    }
}
