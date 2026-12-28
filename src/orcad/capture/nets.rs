//! The names on a page as labels of the model, so that the nets of its sheets are those of the file.
//!
//! In a folder of pages, ports and off-page connectors join the pages; the name of a supply joins the whole design.

use std::collections::{BTreeSet, HashMap, HashSet};

use ecad_model::geometry::{Point, Text};
use ecad_model::schematic::{LabelKind, LabelShape, NetLabel};

use super::page::Page;

/// Most lines of a bus that get names.
const MAX_MEMBERS: u32 = 1024;

/// One spelling for each net name: the program does not tell upper and lower case apart, the model does.
#[derive(Debug, Default)]
pub(super) struct Spelling {
    first: HashMap<String, String>,
    /// The first spelling of the part of bus names before the range, with all ranges.
    buses: HashMap<String, (String, BTreeSet<(u32, u32)>)>,
    /// Every way of writing a name, the first one first.
    seen: Vec<String>,
    is_seen: HashSet<String>,
}

impl Spelling {
    /// Takes the names of a page.
    pub fn learn(&mut self, page: &Page) {
        let aliases = page.wires.iter().flat_map(|w| &w.aliases);
        let items = page.supplies.iter().chain(&page.ports);
        let items = items.chain(&page.connectors);
        for name in aliases.map(|a| &a.name).chain(items.map(|i| &i.name)) {
            self.add(name);
        }
    }

    pub fn add(&mut self, name: &str) {
        let name = with_range(name);
        if let Some((bus, from, to)) = range(&name) {
            let known = self.buses.entry(bus.to_uppercase());
            let (_, ranges) = known.or_insert_with(|| (bus.to_owned(), BTreeSet::new()));
            ranges.insert((from.min(to), from.max(to)));
        } else {
            let first = self.first.entry(name.to_uppercase());
            first.or_insert_with(|| name.clone());
        }
        if self.is_seen.insert(name.clone()) {
            self.seen.push(name);
        }
    }

    /// The name as the model gets it.
    pub fn of(&self, name: &str) -> String {
        let name = with_range(name);
        if let Some((bus, ..)) = range(&name)
            && let Some((first, _)) = self.buses.get(&bus.to_uppercase())
            && let Some(range) = name.get(bus.len()..)
        {
            return format!("{first}{range}");
        }
        let line = self.line_of_bus(&name);
        line.or_else(|| self.first.get(&name.to_uppercase()).cloned())
            .unwrap_or(name)
    }

    /// The name of a line of a bus, which is written as the bus is.
    fn line_of_bus(&self, name: &str) -> Option<String> {
        let digits = name.bytes().rev().take_while(u8::is_ascii_digit).count();
        let first = name.len() - digits;
        // The name of the bus itself can end with digits.
        (first..name.len()).find_map(|at| {
            let (bus, number) = name.split_at_checked(at)?;
            let (spelled, ranges) = self.buses.get(&bus.to_uppercase())?;
            let line: u32 = number.parse().ok()?;
            let is_plain = number.len() == 1 || !number.starts_with('0');
            let has_line =
                |(from, to): &(u32, u32)| (*from..=*to).contains(&line) && to - from < MAX_MEMBERS;
            (is_plain && ranges.iter().any(has_line)).then(|| format!("{spelled}{number}"))
        })
    }

    /// Names that are written in several ways, as the model gets them.
    pub fn varied(&self) -> Vec<String> {
        let mut varied = Vec::new();
        let mut known = HashSet::new();
        for name in &self.seen {
            let spelled = self.of(name);
            if spelled != *name && known.insert(spelled.clone()) {
                varied.push(spelled);
            }
        }
        varied
    }
}

/// A bus name with the range as the model writes it: `D[7..0]` for `D[7:0]` and `D[7-0]`.
pub(super) fn with_range(name: &str) -> String {
    let range = name.strip_suffix(']').and_then(|n| n.rsplit_once('['));
    let Some((bus, range)) = range else {
        return name.to_owned();
    };
    let ends = range.split_once([':', '-']);
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    match ends {
        Some((from, to)) if is_number(from) && is_number(to) => format!("{bus}[{from}..{to}]"),
        _ => name.to_owned(),
    }
}

/// The name of a bus such as `D[7..0]` and the ends of its range.
fn range(bus: &str) -> Option<(&str, u32, u32)> {
    let (name, range) = bus.strip_suffix(']')?.rsplit_once('[')?;
    let (from, to) = range.split_once("..")?;
    Some((name, from.parse().ok()?, to.parse().ok()?))
}

/// Whether the range of a bus goes down. `None` for a name that is no bus.
pub(super) fn counts_down(bus: &str) -> Option<bool> {
    range(bus).map(|(_, from, to)| from > to)
}

/// The names of the lines of a bus, none for any other name.
pub(super) fn members(bus: &str) -> Vec<String> {
    let Some((name, from, to)) = range(bus).filter(|r| r.1.abs_diff(r.2) < MAX_MEMBERS) else {
        return Vec::new();
    };
    let numbers = from.min(to)..=from.max(to);
    numbers.map(|number| format!("{name}{number}")).collect()
}

/// The names of the lines of a bus from the first to the last end of its range.
pub(super) fn members_in_order(bus: &str) -> Vec<String> {
    let mut lines = members(bus);
    if counts_down(bus) == Some(true) {
        lines.reverse();
    }
    lines
}

/// What joins the pages of a folder with each other and with the page above.
#[derive(Debug, Default)]
pub(super) struct Reach {
    /// The folder with the topmost pages.
    pub is_root: bool,
    /// The folder is behind a block and has several pages.
    pub is_split: bool,
    /// Names of the ports of the folder in upper case.
    pub ports: HashSet<String>,
}

impl Reach {
    /// The label of a port of the folder.
    pub fn port(&self) -> LabelKind {
        if self.is_root {
            LabelKind::Global
        } else {
            LabelKind::Hierarchical
        }
    }

    /// The label of an off-page connector.
    pub fn connector(&self, name: &str) -> LabelKind {
        if self.is_root {
            LabelKind::Global
        } else if self.is_split || self.has_port(name) {
            LabelKind::Hierarchical
        } else {
            LabelKind::Local
        }
    }

    /// The label of a supply. One that has the name of a port of its folder stands for that port.
    pub fn supply(&self, name: &str) -> LabelKind {
        if !self.is_root && self.has_port(name) {
            LabelKind::Hierarchical
        } else {
            LabelKind::Power
        }
    }

    fn has_port(&self, name: &str) -> bool {
        self.ports.contains(&with_range(name).to_uppercase())
    }
}

/// A label that is not drawn: the page has a drawing or a text of its own for it, or none at all.
pub(super) fn hidden_label(kind: LabelKind, name: String, at: Point) -> NetLabel {
    let mut text = Text::new(name, at);
    text.visible = false;
    let shape = if kind == LabelKind::Power {
        LabelShape::PowerBar
    } else {
        LabelShape::None
    };
    NetLabel {
        shape,
        ..NetLabel::new(kind, text)
    }
}

#[cfg(test)]
mod tests {
    use super::{LabelKind, Reach, Spelling, members, with_range};

    #[test]
    fn a_bus_keeps_its_first_spelling_across_sheets() {
        // LG-CAPTURE-4.5, LG-CAPTURE-4.6, LG-CAPTURE-4.7
        let mut spelling = Spelling::default();
        for name in ["Data[7:0]", "DATA[7-0]", "data[7..0]", "DATA[0:7]"] {
            spelling.add(name);
        }
        assert_eq!(spelling.of("data[7-0]"), "Data[7..0]");
        assert_eq!(spelling.of("DATA[7..0]"), "Data[7..0]");
        assert_eq!(spelling.of("data[0..7]"), "Data[0..7]");
        assert_eq!(spelling.varied(), ["Data[7..0]", "Data[0..7]"]);
        let mut reach = Reach::default();
        reach.ports.insert("DATA[7..0]".to_owned());
        assert_eq!(reach.connector("data[7:0]"), LabelKind::Hierarchical);
        assert_eq!(reach.supply("Data[7-0]"), LabelKind::Hierarchical);
        assert_eq!(reach.connector("Data[0-7]"), LabelKind::Local);
    }

    #[test]
    fn the_lines_of_a_bus_are_written_as_the_bus_is() {
        // LG-CAPTURE-4.5, LG-CAPTURE-4.6
        let mut spelling = Spelling::default();
        for name in [
            "DATA0",
            "DATA8",
            "data08",
            "Data[7..0]",
            "Q2[0..15]",
            "q212",
        ] {
            spelling.add(name);
        }
        let lines = members(&spelling.of("DATA[0..7]"));
        assert_eq!(spelling.of("DATA0"), "Data0");
        assert!(lines.contains(&spelling.of("data7")));
        // These are no lines of the bus.
        assert_eq!(spelling.of("data8"), "DATA8");
        assert_eq!(spelling.of("DATA08"), "data08");
        assert_eq!(spelling.of("q212"), "Q212");
        assert_eq!(spelling.varied(), ["Data0", "Q212"]);
    }

    #[test]
    fn a_range_is_written_with_two_dots() {
        // LG-CAPTURE-4.7
        assert_eq!(with_range("D[7:0]"), "D[7..0]");
        assert_eq!(with_range("A[0-15]"), "A[0..15]");
        assert_eq!(with_range("X[2]"), "X[2]");
        assert_eq!(with_range("NET-[a:b]"), "NET-[a:b]");
    }

    #[test]
    fn a_bus_has_a_name_for_each_line() {
        // LG-CAPTURE-4.5
        assert_eq!(members("D[2..0]"), ["D0", "D1", "D2"]);
        assert_eq!(members("D[0..4000000000]"), [""; 0]);
        assert_eq!(members("D7"), [""; 0]);
    }

    #[test]
    fn letter_case_does_not_make_two_nets() {
        // LG-CAPTURE-4.6
        let mut spelling = Spelling::default();
        for name in ["Reset", "RESET", "Clk", "RESET"] {
            spelling.add(name);
        }
        assert_eq!(spelling.of("reset"), "Reset");
        assert_eq!(spelling.varied(), ["Reset"]);
    }
}
