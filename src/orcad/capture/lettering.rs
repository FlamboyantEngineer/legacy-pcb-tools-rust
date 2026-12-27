//! Fonts, colours and the texts of a file as texts of the model.

use ecad_model::Point;
use ecad_model::geometry::{Color, HAlign, Text, TextStyle, VAlign};

use super::library::{Font, Library};

/// Nanometres in a unit of font heights, which is the unit of the page. It is also the distance of two lines.
const FONT_UNIT: f64 = 254_000.0;
/// Size of the letters over the height of the font, as measured in printed pages.
const LETTERS: f64 = 0.96;
/// The model spaces the lines of a text by this many sizes of the letters.
const LINES: f64 = 1.2;
/// Height of a cell of text over the size of its letters.
const CELL: f64 = 1.15;
/// The size of the letters over the text size of the model.
const EM: f64 = 1.4;
/// The space above capitals in a cell of text, as a part of the size of the letters.
const ABOVE_CAPITALS: f64 = 0.19;
/// Biggest text, in nanometres.
const MAX_TEXT: f64 = 1e9;

/// What a text is for. The design template has a font for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    Alias = 5,
    Property = 9,
    PinName = 10,
    PinNumber = 11,
}

/// The palette of the program. 48 stands for the colour that the reader's settings have.
const PALETTE: [[u8; 3]; 48] = [
    [0, 0, 0],
    [255, 255, 128],
    [128, 255, 128],
    [0, 255, 128],
    [128, 255, 255],
    [0, 128, 255],
    [255, 128, 192],
    [255, 128, 255],
    [255, 0, 0],
    [255, 255, 0],
    [128, 255, 0],
    [0, 255, 64],
    [0, 255, 255],
    [0, 128, 192],
    [128, 128, 192],
    [255, 0, 255],
    [128, 64, 64],
    [255, 128, 64],
    [0, 255, 0],
    [0, 128, 128],
    [0, 64, 128],
    [128, 128, 255],
    [128, 0, 64],
    [255, 0, 128],
    [128, 0, 0],
    [255, 128, 0],
    [0, 128, 0],
    [0, 128, 64],
    [0, 0, 255],
    [0, 0, 160],
    [128, 0, 128],
    [128, 0, 255],
    [64, 0, 0],
    [128, 64, 0],
    [0, 64, 0],
    [0, 64, 64],
    [0, 0, 128],
    [0, 0, 64],
    [64, 0, 64],
    [64, 0, 128],
    [0, 0, 0],
    [128, 128, 0],
    [128, 128, 64],
    [128, 128, 128],
    [64, 128, 128],
    [192, 192, 192],
    [64, 0, 64],
    [255, 255, 255],
];

/// The colour of this number. `None` leaves it to the theme.
pub(super) fn color(number: u32) -> Option<Color> {
    let [r, g, b] = *PALETTE.get(number as usize)?;
    Some(Color::rgb(r, g, b))
}

/// Size of the letters of a font in nanometres.
fn em(font: &Font) -> f64 {
    let height = font.height as f64 * FONT_UNIT * LETTERS;
    let em = if height < 0.0 { -height } else { height / CELL };
    em.min(MAX_TEXT)
}

/// The font of this number, or the one that the template has for the purpose.
fn font_for(library: &Library, number: usize, purpose: Purpose) -> Option<&Font> {
    let own = || library.template(purpose as usize);
    match number {
        0 => own().or_else(|| library.font(0)),
        _ => library.font(number).or_else(own),
    }
}

/// The text height of the model for the pins of all symbols.
pub(super) fn pin_text_height(library: &Library, purpose: Purpose) -> i64 {
    let font = font_for(library, 0, purpose);
    font.map_or_else(|| TextStyle::default().height, |f| (em(f) / EM) as i64)
}

/// The lines of a text. A return alone is where the program broke a line to fit the box.
fn with_breaks(content: &str) -> String {
    content.replace("\r\n", "\n").replace('\r', "\n")
}

/// A text whose cell has its upper left corner at `corner`. An odd number of quarter turns makes it read upwards,
/// with that corner of the turned cell at the same place.
pub(super) fn text(
    library: &Library,
    content: &str,
    corner: Point,
    font: (usize, Purpose),
    quarter_turns: u32,
) -> Text {
    let mut text = Text::new(with_breaks(content), corner);
    text.style.h_align = HAlign::Left;
    text.style.v_align = VAlign::Top;
    let Some(font) = font_for(library, font.0, font.1) else {
        return text;
    };
    let em = em(font);
    text.style.height = (em / EM) as i64;
    text.style.line_spacing = 1.0 / (LETTERS * LINES);
    text.style.bold = font.bold;
    text.style.italic = font.italic;
    text.style.font = (!font.face.is_empty()).then(|| font.face.clone());
    let above = (em * ABOVE_CAPITALS) as i64;
    let is_turned = (font.turn / 900 + i64::from(quarter_turns)) % 2 != 0;
    if is_turned {
        text.rotation = 90.0;
        text.style.h_align = HAlign::Right;
        text.position.x = corner.x.saturating_add(above);
    } else {
        text.position.y = corner.y.saturating_sub(above);
    }
    text
}

/// A net name beside a wire: its cell stands on `corner`, which is where the text begins in both directions.
pub(super) fn alias(
    library: &Library,
    content: &str,
    corner: Point,
    font: usize,
    quarter_turns: u32,
) -> Text {
    let mut text = text(
        library,
        content,
        corner,
        (font, Purpose::Alias),
        quarter_turns,
    );
    text.position = corner;
    text.style.h_align = HAlign::Left;
    text.style.v_align = VAlign::Bottom;
    let below = text.style.height / 4;
    if text.rotation == 0.0 {
        text.position.y = corner.y.saturating_add(below);
    } else {
        text.position.x = corner.x.saturating_sub(below);
    }
    text
}

/// A pin name with the bars of the model. A backslash stands behind each letter that has a bar, or before each if the
/// name starts with one. Two at the start are an empty letter with a bar.
pub(super) fn with_bars(name: &str) -> String {
    if !name.contains('\\') {
        return name.to_owned();
    }
    let name = name.strip_prefix("\\\\").unwrap_or(name);
    let is_before = name.starts_with('\\');
    let mut out = String::new();
    let mut barred = String::new();
    let mut letters = name.chars().peekable();
    let end_bar = |out: &mut String, barred: &mut String| {
        if !barred.is_empty() {
            out.push_str("~{");
            out.push_str(barred);
            out.push('}');
            barred.clear();
        }
    };
    while let Some(letter) = letters.next() {
        if is_before && letter == '\\' {
            barred.extend(letters.next());
        } else if !is_before && letters.peek() == Some(&'\\') {
            letters.next();
            barred.push(letter);
        } else {
            end_bar(&mut out, &mut barred);
            out.push(letter);
        }
    }
    end_bar(&mut out, &mut barred);
    out
}

#[cfg(test)]
mod tests {
    use super::with_bars;

    #[test]
    fn a_backslash_puts_a_bar_over_its_letter() {
        // LG-CAPTURE-3.5
        assert_eq!(with_bars("R\\E\\S\\E\\T\\"), "~{RESET}");
        assert_eq!(with_bars("R/W\\"), "R/~{W}");
        assert_eq!(with_bars("\\C\\S0"), "~{CS}0");
        assert_eq!(with_bars("\\\\C\\S\\ ADD1"), "~{CS} ADD1");
        assert_eq!(with_bars("OE"), "OE");
    }
}
