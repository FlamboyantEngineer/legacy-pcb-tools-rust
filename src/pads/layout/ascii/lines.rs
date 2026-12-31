//! The lines of a file and the numbers in them.

use ecad_model::{Coord, Point};

/// The nanometres of one basic unit: 38100 of them are one thousandth of an inch.
const BASIC: f64 = 25_400.0 / 38_100.0;
/// No coordinate is further out. The program itself stops at 56 inches.
const FAR: f64 = 3e9;

/// The length of one unit of the file, in nanometres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in super::super) struct Unit(pub f64);

impl Unit {
    pub const BASIC: Unit = Unit(BASIC);
    pub const MIL: Unit = Unit(25_400.0);
    pub const MM: Unit = Unit(1e6);
    pub const INCH: Unit = Unit(25_400_000.0);

    /// The unit as its name in the first line of a file. `None` for a name that is not known.
    pub fn named(name: &str) -> Option<Unit> {
        match name {
            "BASIC" => Some(Self::BASIC),
            "MILS" | "MIL" => Some(Self::MIL),
            "METRIC" | "MM" => Some(Self::MM),
            "INCH" | "INCHES" => Some(Self::INCH),
            _ => None,
        }
    }

    /// The unit of a decal by its letter. In a file in basic units, everything is.
    pub fn of_decal(self, letter: &str) -> Unit {
        match letter {
            _ if self == Self::BASIC => self,
            "I" => Self::MIL,
            "M" => Self::MM,
            _ => self,
        }
    }

    /// A length in nanometres.
    pub fn length(self, value: f64) -> Coord {
        length(value * self.0)
    }

    /// A length from its text, zero when it is no number.
    pub fn read(self, token: Option<&&str>) -> Coord {
        number(token).map_or(0, |v| self.length(v))
    }

    /// A point from two numbers in a row.
    pub fn point(self, tokens: &[&str]) -> Option<Point> {
        let x = number(tokens.first())?;
        let y = number(tokens.get(1))?;
        Some(Point::new(self.length(x), self.length(y)))
    }
}

/// Nanometres that are kept within what a board can have.
pub(in super::super) fn length(nm: f64) -> Coord {
    if nm.is_finite() {
        nm.clamp(-FAR, FAR).round() as Coord
    } else {
        0
    }
}

/// A finite number.
pub(in super::super) fn number(token: Option<&&str>) -> Option<f64> {
    token?.parse().ok().filter(|v: &f64| v.is_finite())
}

/// A whole number.
pub(in super::super) fn integer(token: Option<&&str>) -> Option<i32> {
    token?.parse().ok()
}

/// A count of things that follow. A wrong one is zero, and the reader goes on with what it finds.
pub(in super::super) fn count(token: Option<&&str>) -> usize {
    token.and_then(|t| t.parse().ok()).unwrap_or(0)
}

/// The words of a line.
pub(in super::super) fn words(line: &str) -> Vec<&str> {
    line.split_whitespace().collect()
}

/// Reads the lines of one section in order.
#[derive(Debug, Clone)]
pub(in super::super) struct Lines<'a> {
    lines: &'a [&'a str],
    at: usize,
}

impl<'a> Lines<'a> {
    pub fn new(lines: &'a [&'a str]) -> Self {
        Self { lines, at: 0 }
    }

    /// Skip blank lines and comments between records. Both can be the content of a text.
    pub fn peek(&mut self) -> Option<&'a str> {
        while let Some(line) = self.lines.get(self.at) {
            let start = line.trim_start();
            if !start.is_empty() && !start.starts_with("*REMARK*") {
                return Some(line);
            }
            self.at += 1;
        }
        None
    }

    /// Takes the next line that is not empty.
    pub fn take(&mut self) -> Option<&'a str> {
        let line = self.peek()?;
        self.at += 1;
        Some(line)
    }

    /// Takes the next line when `wanted` agrees.
    pub fn take_if(&mut self, wanted: impl Fn(&str) -> bool) -> Option<&'a str> {
        let line = self.peek().filter(|l| wanted(l))?;
        self.at += 1;
        Some(line)
    }

    /// Takes the next line, also an empty one: the content of a text can be empty.
    pub fn content(&mut self) -> Option<&'a str> {
        let line = self.lines.get(self.at)?;
        self.at += 1;
        Some(line)
    }

    /// Takes the next line when it starts with this many numbers.
    pub fn row(&mut self, least: usize) -> Option<Vec<&'a str>> {
        let row = words(self.peek()?);
        if !(0..least).all(|i| number(row.get(i)).is_some()) {
            return None;
        }
        self.at += 1;
        Some(row)
    }

    /// Takes the next line when its first word is a number.
    pub fn numbers(&mut self) -> Option<Vec<&'a str>> {
        let line = self.take_if(|l| number(l.split_whitespace().next().as_ref()).is_some())?;
        Some(words(line))
    }
}
