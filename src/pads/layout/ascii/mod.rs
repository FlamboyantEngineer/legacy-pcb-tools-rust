//! The text form of a board: sections that start with a name between two stars.

mod blocks;
mod decals;
mod lines;
mod nets;
mod parts;
mod pours;
mod shapes;
mod stacks;

use ecad_model::{Diagnostic, Point};

pub(super) use blocks::{Named, label_of, measure};
pub(super) use decals::{is_pad, terminals};
pub(super) use lines::{Lines, Unit, count, integer, length, number, words};
use nets::Nets;
pub(super) use shapes::{Columns, Style, font, pieces};
pub(super) use stacks::library_stack;

use super::model::{Drawing, DrawingKind, Layout};
use crate::Error;

/// The first word of a board file.
const HEADER: &str = "!PADS-POWERPCB";

/// How the names of the sections begin, as far as that tells them apart. All of them end with a star.
const SECTIONS: [&str; 20] = [
    "*PCB*",
    "*REUSE*",
    "*TEXT*",
    "*LINES*",
    "*VIA*",
    "*PARTD",
    "*PARTT",
    "*PART*",
    "*CONN",
    "*NET",
    "*ROUTE",
    "*POUR*",
    "*TESTPOINT",
    "*CLUSTER*",
    "*JUMPER",
    "*MISC*",
    "*STANDARD*",
    "*DIFF",
    "*ATTR",
    "*END*",
];

/// Whether a file starts like a board in the text form.
pub(super) fn is_ascii(bytes: &[u8]) -> bool {
    crate::text::start(bytes).starts_with(HEADER.as_bytes())
}

/// The note for a line that has no known meaning at its place.
fn skipped() -> Diagnostic {
    Diagnostic::warning(
        "pads.pcb.unknown-line",
        "A line could not be read and was left out.",
    )
}

/// The note for a track that is not on copper.
fn no_copper() -> Diagnostic {
    Diagnostic::warning(
        "pads.pcb.track-not-on-copper",
        "A track on a layer that is not a copper layer was left out.",
    )
}

/// Reads a board in the text form.
pub(super) fn read(bytes: &[u8]) -> Result<Layout, Error> {
    let mut notes = crate::notes::Notes::default();
    let text = crate::pads::codepage::text(bytes, "pads.pcb.code-page", &mut notes);
    let all: Vec<&str> = text.lines().collect();
    let first = all.first().copied().unwrap_or_default();
    let (version, unit) = header(first)?;
    let (major, minor) = blocks::version_numbers(&version);
    let styled = (9..2000).contains(&major) && (major > 9 || minor >= 4);
    let style = Style {
        columns: if styled {
            Columns::StyleLevel
        } else {
            Columns::Level
        },
        fonts: (9..2000).contains(&major),
    };
    let sections = sections(&all, style.fonts);
    let mut layout = Layout {
        version,
        notes,
        ..Layout::default()
    };
    if major < 3 {
        layout.notes.add(
            Diagnostic::warning(
                "pads.pcb.version",
                "The version of the file is older than those that were tested.",
            ),
            layout.version.clone(),
        );
    }
    let reader = Reader {
        unit,
        style,
        corners: decals::has_corners(major),
    };
    let mut nets = Nets::default();
    layout.copper = copper_layers(&sections);
    // The attributes name parts and decals, so they come after them.
    let is_misc = |name: &str| name.starts_with("*MISC") || name.starts_with("*ATTR");
    for late in [false, true] {
        for section in sections.iter().filter(|s| is_misc(s.name) == late) {
            reader.section(section, &mut layout, &mut nets);
        }
    }
    layout.nets = nets.finish();
    layout.program = "PADS Layout".to_owned();
    Ok(layout)
}

/// The version and the unit in the first line: `!PADS-POWERPCB-V9.5-MILS! …`.
fn header(line: &str) -> Result<(String, Unit), Error> {
    let start = line.find(HEADER).and_then(|at| line.get(at..));
    let start = start.ok_or(Error::UnknownFormat)?;
    let tag = start.trim_start_matches('!').split('!').next();
    let mut fields = tag.unwrap_or_default().split('-').skip(2);
    let version = fields.next().unwrap_or_default().trim_start_matches('V');
    let unit = fields.find_map(Unit::named);
    let unit = unit.ok_or_else(|| Error::damaged("the first line names no unit"))?;
    Ok((version.to_owned(), unit))
}

struct Section<'a> {
    name: &'a str,
    lines: &'a [&'a str],
}

/// Whether a line is the name of a section, such as `*PART*       ITEMS`.
fn is_heading(line: &str) -> bool {
    let name = line.strip_prefix('*').and_then(|l| l.split_once('*'));
    let plain = |c: char| c.is_ascii_uppercase() || matches!(c, '_' | ' ');
    name.is_some_and(|(name, _)| name.chars().all(plain))
        && SECTIONS.iter().any(|start| line.starts_with(start))
}

/// Splits the lines at the names of the sections. What a text says is no name, whatever it is.
fn sections<'a>(all: &'a [&'a str], fonts: bool) -> Vec<Section<'a>> {
    let mut heads = Vec::new();
    let (mut texts, mut labels) = (false, false);
    let mut lines = all.iter().enumerate().peekable();
    while let Some((index, line)) = lines.next() {
        if is_heading(line) {
            heads.push(index);
            let decals = line.starts_with("*PARTD");
            texts = decals || line.starts_with("*TEXT*") || line.starts_with("*LINES*");
            labels = decals || line.starts_with("*PART*") || line.starts_with("*JUMPER");
        } else if (texts && shapes::is_place(line)) || (labels && shapes::is_label_place(line)) {
            if fonts {
                lines.next_if(|(_, line)| shapes::is_font(line));
            }
            // Consume exactly one content line, even if it looks like a font or another place.
            lines.next();
        }
    }
    let ends = heads.iter().skip(1).copied().chain([all.len()]);
    let sections = heads.iter().zip(ends).filter_map(|(&head, end)| {
        Some(Section {
            name: all.get(head)?,
            lines: all.get(head + 1..end)?,
        })
    });
    sections.collect()
}

/// The number of copper layers in the general parameters.
fn copper_layers(sections: &[Section<'_>]) -> i32 {
    let general = sections.iter().find(|s| s.name.starts_with("*PCB*"));
    let rows = general.map(|s| s.lines).unwrap_or_default();
    let layers = rows.iter().find_map(|line| {
        let row = words(line);
        (row.first() == Some(&"MAXIMUMLAYER")).then(|| integer(row.get(1)))
    });
    layers.flatten().unwrap_or(0)
}

struct Reader {
    unit: Unit,
    style: Style,
    corners: bool,
}

impl Reader {
    fn section(&self, section: &Section<'_>, layout: &mut Layout, nets: &mut Nets) {
        let lines = &mut Lines::new(section.lines);
        let (unit, style) = (self.unit, self.style);
        let Layout { notes, .. } = layout;
        let is = |name: &str| section.name.starts_with(name);
        if is("*TEXT*") {
            while lines.peek().is_some() {
                match shapes::text(lines, unit, Point::default(), style) {
                    Some(text) => layout.texts.push(text),
                    None => {
                        notes.add(skipped(), lines.take().unwrap_or_default().trim());
                    }
                }
            }
        } else if is("*LINES*") {
            self.drawings(lines, layout);
        } else if is("*VIA*") {
            layout.vias.extend(stacks::vias(lines, unit));
        } else if is("*PARTD") {
            let decals = decals::decals(lines, unit, style, self.corners, notes);
            layout.decals.extend(decals);
        } else if is("*PARTT") {
            layout.types.extend(decals::part_types(lines, notes));
        } else if is("*PART*") {
            layout.parts.extend(parts::parts(lines, unit, style, notes));
        } else if is("*CONN") || is("*NET") || is("*ROUTE") {
            let copper = if layout.copper > 0 { layout.copper } else { 64 };
            nets.read(lines, unit, copper, notes);
        } else if is("*POUR*") {
            layout.pours.extend(pours::pours(lines, unit, notes));
        } else if is("*TESTPOINT") {
            layout.test_points.extend(parts::test_points(lines, unit));
        } else if is("*JUMPER") {
            layout.jumpers.extend(parts::jumpers(lines, unit, style));
        } else if is("*MISC*") || is("*ATTR") {
            blocks::misc(lines, unit, layout);
        }
    }

    /// The drawings of the board: `name type x y pieces [flags] [texts] [net]`.
    fn drawings(&self, lines: &mut Lines<'_>, layout: &mut Layout) {
        while let Some(line) = lines.take() {
            let head = words(line);
            let kind = match head.get(1).copied() {
                Some("LINES") => DrawingKind::Lines,
                Some("BOARD") => DrawingKind::Board,
                Some("COPPER") => DrawingKind::Copper,
                Some("COPCUT") => DrawingKind::PourCut,
                Some("KEEPOUT") => DrawingKind::Keepout,
                _ => {
                    layout.notes.add(skipped(), line.trim());
                    continue;
                }
            };
            let origin = head.get(2..).and_then(|w| self.unit.point(w));
            let origin = origin.unwrap_or_default();
            // The circuit that it is reused from is not in the model.
            let _ = lines.take_if(|l| l.trim_start().starts_with(".REUSE."));
            let pieces = pieces(lines, count(head.get(4)), self.unit, origin, self.style);
            while let Some(text) = shapes::text(lines, self.unit, origin, self.style) {
                layout.texts.push(text);
            }
            // The numbers before the net are the flags and the count of the texts. One can be missing.
            let after = head.get(5..).unwrap_or_default();
            let name = after.iter().find(|w| integer(Some(w)).is_none());
            let net = name.or_else(|| after.get(2));
            layout.drawings.push(Drawing {
                name: head.first().copied().unwrap_or_default().to_owned(),
                kind,
                pieces,
                net: net
                    .filter(|n| !matches!(**n, "-1" | "0"))
                    .map(|n| (*n).to_owned()),
            });
        }
    }
}
