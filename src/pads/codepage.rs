//! Code pages that a text file can name in its header.

use std::borrow::Cow;

use crate::notes::Notes;
use crate::text;
use ecad_model::Diagnostic;

/// The characters 0x80 to 0xFF of Windows-1250, Central Europe. `\u{fffd}` stands for the bytes that have none.
const CENTRAL_EUROPE: &str = "€\u{fffd}‚\u{fffd}„…†‡\u{fffd}‰Š‹ŚŤŽŹ\u{fffd}‘’“”•–—\u{fffd}™š›śťžź\
    \u{a0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{ad}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢß\
    ŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";

/// The characters 0x80 to 0xFF of Windows-1251, Cyrillic.
const CYRILLIC: &str = "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—\u{fffd}™љ›њќћџ\
    \u{a0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{ad}®Ї°±Ііґµ¶·ё№є»јЅѕїАБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ\
    абвгдежзийклмнопрстуфхцчшщъыьэюя";

/// The page is a field in the header, before its closing star or exclamation mark.
pub(super) fn text<'a>(bytes: &'a [u8], code: &str, notes: &mut Notes) -> Cow<'a, str> {
    let bytes = text::start(bytes);
    let header = String::from_utf8_lossy(bytes.get(..256).unwrap_or(bytes));
    let word = header.trim_start_matches(['!', '*']);
    let word = word
        .split(['!', '*', '\r', '\n'])
        .next()
        .unwrap_or_default();
    let page = word
        .split('-')
        .find_map(|v| v.strip_prefix("CP")?.parse().ok());
    decode(bytes, page, code, notes)
}

fn decode<'a>(bytes: &'a [u8], page: Option<u32>, code: &str, notes: &mut Notes) -> Cow<'a, str> {
    let page = page.unwrap_or(65001);
    // Every supported code page has the ASCII characters in common.
    if page == 65001 || bytes.is_ascii() {
        return text::borrow_or_decode(bytes);
    }
    let table = match page {
        1250 => CENTRAL_EUROPE,
        1251 => CYRILLIC,
        1252 => return Cow::Owned(text::windows(bytes)),
        _ => {
            let what =
                "The texts are in a code page that is not known. Letters outside ASCII are wrong.";
            let note = Diagnostic::warning(code, what);
            notes.add(note, format!("CP{page}"));
            return text::borrow_or_decode(bytes);
        }
    };
    let high: Vec<char> = table.chars().collect();
    let char_of = |b: &u8| {
        let high = high.get(usize::from(*b).wrapping_sub(0x80));
        high.copied().unwrap_or(char::from(*b))
    };
    Cow::Owned(bytes.iter().map(char_of).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "pads.sch.code-page";

    #[test]
    fn code_pages_have_their_letters() {
        // LG-PSCH-1.3
        let mut notes = Notes::default();
        assert_eq!(CENTRAL_EUROPE.chars().count(), 128);
        assert_eq!(CYRILLIC.chars().count(), 128);
        assert_eq!(
            decode(b"sv\xECtlovod \xB5", Some(1250), CODE, &mut notes),
            "světlovod µ"
        );
        assert_eq!(decode(b"\xD0\xE5\xE7", Some(1251), CODE, &mut notes), "Рез");
        assert_eq!(decode(b"\xB5F", None, CODE, &mut notes), "µF");
        assert_eq!(notes.finish(), []);
        let mut notes = Notes::default();
        decode(b"\xB5F", Some(936), CODE, &mut notes);
        assert_eq!(notes.finish()[0].items, ["CP936"]);
    }
}
