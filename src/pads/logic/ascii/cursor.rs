//! Lines and fields of the text files.

use ecad_model::geometry::Point;

use super::super::data::{Font, FontChoice, mils};

/// The lines of a file, read one after the other. Comments are left out.
pub(super) struct Lines<'a> {
    lines: Vec<&'a str>,
    at: usize,
}

/// The keyword of a line that starts a section or a net, such as `PART` of `*PART*`.
pub(super) fn keyword(line: &str) -> Option<&str> {
    let (word, _) = line.strip_prefix('*')?.split_once('*')?;
    let starts = word.starts_with(|c: char| c.is_ascii_uppercase());
    let plain = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || "-_. ".contains(c);
    (starts && word.chars().all(plain)).then_some(word)
}

impl<'a> Lines<'a> {
    pub fn new(text: &'a str) -> Self {
        let lines = text
            .split('\n')
            .map(str::trim_end)
            .filter(|line| !line.starts_with("*REMARK*"))
            .collect();
        Self { lines, at: 0 }
    }

    /// The next line, unless a section or a net starts there.
    pub fn peek(&self) -> Option<&'a str> {
        let line = *self.lines.get(self.at)?;
        keyword(line).is_none().then_some(line)
    }

    /// Takes the next line of this section.
    pub fn next(&mut self) -> Option<&'a str> {
        let line = self.peek()?;
        self.at += 1;
        Some(line)
    }

    /// Takes the next line, whatever it is: what a text says can look like the start of a section.
    pub fn content(&mut self) -> Option<&'a str> {
        let line = *self.lines.get(self.at)?;
        self.at += 1;
        Some(line)
    }

    /// Takes the next line of this section that is not empty.
    pub fn next_filled(&mut self) -> Option<&'a str> {
        loop {
            let line = self.next()?;
            if !line.trim().is_empty() {
                return Some(line);
            }
        }
    }

    /// Takes the next line when it holds what is looked for.
    pub fn next_if(&mut self, test: impl Fn(&str) -> bool) -> Option<&'a str> {
        self.peek().filter(|line| test(line))?;
        self.next()
    }

    /// Goes to the next section or net and takes its first line.
    pub fn next_section(&mut self) -> Option<&'a str> {
        while let Some(line) = self.lines.get(self.at) {
            self.at += 1;
            if keyword(line).is_some() {
                return Some(line);
            }
        }
        None
    }

    /// The first line of the next section or net, without taking it.
    pub fn peek_section(&self) -> Option<&'a str> {
        let mut rest = self.lines.iter().skip(self.at);
        rest.find(|line| keyword(line).is_some()).copied()
    }
}

/// The fields of a line, taken from the left.
pub(super) struct Fields<'a> {
    rest: &'a str,
}

impl<'a> Fields<'a> {
    pub fn new(line: &'a str) -> Self {
        Self { rest: line.trim() }
    }

    /// The next field; empty at the end of the line.
    pub fn word(&mut self) -> &'a str {
        let end = self
            .rest
            .find(char::is_whitespace)
            .unwrap_or(self.rest.len());
        let (word, rest) = self.rest.split_at(end);
        self.rest = rest.trim_start();
        word
    }

    /// What is left of the line.
    pub fn rest(&self) -> &'a str {
        self.rest
    }

    /// The next field as a number, 0 when it is none.
    pub fn number(&mut self) -> f64 {
        number(self.word()).unwrap_or(0.0)
    }

    /// The next field as a whole number.
    pub fn integer(&mut self) -> i64 {
        self.number() as i64
    }

    /// The next field as a count, which can only be as large as the file has lines.
    pub fn count(&mut self) -> usize {
        self.number().max(0.0) as usize
    }

    /// The next field as a length in mils.
    pub fn length(&mut self) -> i64 {
        mils(self.number())
    }

    /// The next two fields as a point in mils.
    pub fn point(&mut self) -> Point {
        let x = self.length();
        Point::new(x, self.length())
    }

    /// Whether a number comes next.
    pub fn is_number(&self) -> bool {
        let word = self.rest.split_whitespace().next();
        word.is_some_and(|word| number(word).is_some())
    }

    /// A quoted text, or else the next field.
    pub fn quoted(&mut self) -> &'a str {
        let Some((text, rest)) = self.rest.strip_prefix('"').and_then(|r| r.split_once('"')) else {
            return self.word();
        };
        self.rest = rest.trim_start();
        text
    }
}

/// A finite number.
pub(super) fn number(word: &str) -> Option<f64> {
    // `inf` and `nan` also parse, and a name can be one of them.
    let digits = word.contains(|c: char| c.is_ascii_digit());
    word.parse().ok().filter(|n: &f64| digits && n.is_finite())
}

/// Whether the first `count` fields of a line are numbers.
pub(super) fn starts_with_numbers(line: &str, count: usize) -> bool {
    let mut words = line.split_whitespace();
    (0..count).all(|_| words.next().is_some_and(|word| number(word).is_some()))
}

/// The angle of a text, in degrees. Libraries write tenths of a degree, and some programs a 1 for a quarter turn.
pub(super) fn upright(angle: f64) -> bool {
    let angle = if angle.abs() >= 360.0 {
        angle / 10.0
    } else {
        angle
    };
    (angle.abs() - 1.0).abs() < 1e-6 || (45.0..135.0).contains(&angle.rem_euclid(180.0))
}

/// A font such as `"Bold Italic Arial"`. A text without one has the default font of the design.
pub(super) fn font(text: &str) -> FontChoice {
    let mut rest = text.trim().trim_matches('"').trim();
    if rest.contains("Stroke Font") {
        return FontChoice::Stroke;
    }
    if rest.is_empty() || rest == "Default Font" {
        return FontChoice::Default;
    }
    let mut font = Font::default();
    while let Some((word, after)) = rest.split_once([' ', ',']) {
        match word {
            "Regular" | "Underline" | "" => {}
            "Bold" => font.bold = true,
            "Italic" => font.italic = true,
            _ => break,
        }
        rest = after;
    }
    rest.clone_into(&mut font.family);
    FontChoice::Named(font)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_of_a_line() {
        // LG-PSCH-1.4
        let mut fields = Fields::new("  U1-A  12.5 -3 \"PCB DECAL\"  SO 8");
        assert_eq!((fields.word(), fields.number()), ("U1-A", 12.5));
        assert!(fields.is_number());
        assert_eq!((fields.integer(), fields.quoted()), (-3, "PCB DECAL"));
        assert_eq!((fields.rest(), fields.is_number()), ("SO 8", false));
        assert_eq!(number("inf"), None);
    }

    #[test]
    fn keywords_are_no_attribute_places() {
        // LG-PSCH-1.4
        assert_eq!(keyword("*OFFPAGE REFS* off sheet"), Some("OFFPAGE REFS"));
        assert_eq!(keyword("*"), None);
        assert_eq!(keyword("*see note*"), None);
    }

    #[test]
    fn fonts_have_a_style() {
        // LG-PSCH-4.2
        let named = |family: &str, bold, italic| {
            let family = family.to_owned();
            FontChoice::Named(Font {
                family,
                bold,
                italic,
            })
        };
        assert_eq!(
            font("\"Bold Italic Times New Roman\""),
            named("Times New Roman", true, true)
        );
        assert_eq!(font("Regular Arial"), named("Arial", false, false));
        assert_eq!(font("\"Default Font\""), FontChoice::Default);
        assert_eq!(font("Regular <PADS Stroke Font>"), FontChoice::Stroke);
        assert_eq!(font(""), FontChoice::Default);
    }
}
