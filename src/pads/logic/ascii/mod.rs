//! The text files: a schematic export and the libraries of CAE decals and part types.

mod cursor;
mod items;
mod sheet;
mod symbols;

use super::data::{self, FontChoice, Schematic, Settings, Sheet};
use crate::notes::Notes;
use cursor::{Fields, Lines, keyword};
use ecad_model::Diagnostic;
use std::collections::HashSet;

/// The first bytes of a schematic, before `LOGIC` of any product name such as `POWERLOGIC`.
const START: &[u8] = b"*PADS-";
/// The headers of the two libraries.
const DECALS: &str = "PADS-LIBRARY-SCH-DECALS";
const PART_TYPES: &str = "PADS-LIBRARY-PART-TYPES";
/// Longest header that is looked at.
const HEADER: usize = 80;

/// What a text file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TextKind {
    /// A schematic.
    Schematic,
    /// A library of decals or part types.
    Library,
}

/// The kind of a text file, by its header.
pub(super) fn kind(bytes: &[u8]) -> Option<TextKind> {
    let bytes = crate::text::start(bytes);
    if !bytes.starts_with(START) {
        return None;
    }
    let header = String::from_utf8_lossy(bytes.get(..HEADER).unwrap_or(bytes));
    let word = keyword(header.lines().next()?)?;
    if word.starts_with(DECALS) || word.starts_with(PART_TYPES) {
        return Some(TextKind::Library);
    }
    let product = word.strip_prefix("PADS-")?.split('-').next()?;
    product.ends_with("LOGIC").then_some(TextKind::Schematic)
}

/// Reads a schematic.
pub(super) fn read_schematic(text: &str, notes: &mut Notes) -> Schematic {
    let mut lines = Lines::new(text);
    let mut design = Schematic::default();
    let mut sheet = Sheet::default();
    let mut started = false;
    let mut titles = Vec::new();
    while let Some(line) = lines.next_section() {
        let Some(word) = keyword(line) else {
            continue;
        };
        match word {
            "END" => break,
            "SCH" => settings(&mut lines, &mut design.settings),
            "FIELDS" => fields(&mut lines, &mut design.fields),
            "SHT" => {
                let (next, title) = sheet_header(line);
                if std::mem::replace(&mut started, true) || !is_empty(&sheet) {
                    titles.resize(design.sheets.len() + 1, "");
                    design.sheets.push(std::mem::replace(&mut sheet, next));
                } else {
                    sheet = next;
                }
                titles.push(title);
            }
            "TEXT" => sheet.texts.extend(items::free_texts(&mut lines)),
            "LINES" => sheet.drawings.extend(items::drawings(&mut lines)),
            "CAEDECAL" => sheet.decals.extend(symbols::decals(&mut lines)),
            "PARTTYPE" => sheet
                .part_types
                .extend(symbols::part_types(&mut lines, false)),
            "PART" => {
                let parts = sheet::parts(&mut lines, &mut sheet.references);
                sheet.parts.extend(parts);
            }
            "BUSSES" => sheet.buses.extend(sheet::buses(&mut lines)),
            "OFFPAGE REFS" => sheet.references.extend(sheet::references(&mut lines)),
            "TIEDOTS" => sheet.dots.extend(sheet::dots(&mut lines)),
            "SIGNAL" => sheet.signals.push(sheet::signal(line, &mut lines)),
            "NETNAMES" => sheet.net_names.extend(sheet::net_names(&mut lines)),
            "CAE" | "CAM" | "MISC" | "CONNECTION" | "SHEETS" => {}
            _ if word.starts_with("PADS-") => header(line, &mut design),
            _ => notes.add(
                Diagnostic::info(
                    "pads.sch.section",
                    "A section that is not known is left out.",
                ),
                word,
            ),
        }
    }
    if started || !is_empty(&sheet) {
        design.sheets.push(sheet);
    }
    name_sheets(&mut design.sheets, &titles);
    if lines.peek_section().is_none() && !text.contains("*END*") {
        notes.add(
            Diagnostic::warning(
                "pads.sch.truncated",
                "The file has no end mark. The last items can be missing.",
            ),
            "",
        );
    }
    design
}

/// Whether nothing was read into a sheet yet.
fn is_empty(sheet: &Sheet) -> bool {
    sheet.texts.is_empty()
        && sheet.drawings.is_empty()
        && sheet.decals.is_empty()
        && sheet.part_types.is_empty()
        && sheet.parts.is_empty()
        && sheet.buses.is_empty()
        && sheet.references.is_empty()
        && sheet.signals.is_empty()
}

/// `*PADS-LOGIC-V9.0-CP1250* DESIGN EXPORT FILE FROM PADS LOGIC V9.5`.
fn header(line: &str, design: &mut Schematic) {
    let word = keyword(line).unwrap_or_default();
    let parts = word.split('-');
    let is_version = |part: &&str| {
        let digits = part.strip_prefix('V');
        digits.is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
    };
    if let Some(version) = parts.clone().find(is_version) {
        version.clone_into(&mut design.version);
    }
    if let Some((_, program)) = line.split_once("EXPORT FILE FROM ") {
        program.trim().clone_into(&mut design.generator);
    }
}

/// `*SHT* number name parent-number parent-name`. Gives what follows the number too.
fn sheet_header(line: &str) -> (Sheet, &str) {
    let mut fields = Fields::new(line);
    fields.word();
    let number = fields.integer();
    let sheet = Sheet {
        number,
        ..Sheet::default()
    };
    (sheet, fields.rest())
}

/// One way to read the title of a sheet.
#[derive(Clone, Copy)]
struct Title<'a> {
    name: &'a str,
    /// A sheet of the top level has the parent -1 or 0.
    parent: i64,
    parent_name: &'a str,
}

/// Every way to read a title. Both names can have spaces and numbers in them.
fn readings(title: &str) -> Vec<Title<'_>> {
    // No name has more words than this.
    const WORDS: usize = 32;
    let mut read = Vec::new();
    let mut from = 0;
    for word in title.split_whitespace().take(2 * WORDS) {
        let at = title.get(from..).and_then(|rest| rest.find(word));
        let at = from + at.unwrap_or(0);
        from = at + word.len();
        let (Some(name), Some(after)) = (title.get(..at), title.get(from..)) else {
            continue;
        };
        if let (false, Ok(parent)) = (name.trim().is_empty(), word.parse()) {
            read.push(Title {
                name: name.trim(),
                parent,
                parent_name: after.trim(),
            });
        }
    }
    read
}

/// Finds the name and the parent of each sheet: the parent has the number and the name that the title says.
fn name_sheets(sheets: &mut [Sheet], titles: &[&str]) {
    let read: Vec<Vec<Title<'_>>> = titles.iter().map(|title| readings(title)).collect();
    let numbered = sheets.iter().zip(&read);
    let known: HashSet<(i64, &str)> = numbered
        .flat_map(|(sheet, read)| read.iter().map(|title| (sheet.number, title.name)))
        .collect();
    for ((sheet, title), read) in sheets.iter_mut().zip(titles).zip(&read) {
        let find = |test: &dyn Fn(&Title<'_>) -> bool| read.iter().rev().find(|t| test(t)).copied();
        let top = |t: &Title<'_>| {
            t.parent <= 0 && (t.parent_name.is_empty() || t.parent_name.starts_with("$$$"))
        };
        let found = find(&|t| t.parent > 0 && known.contains(&(t.parent, t.parent_name)))
            .or_else(|| find(&top))
            .or_else(|| find(&|t| t.parent_name.split_whitespace().count() == 1))
            .or_else(|| find(&|t| !t.parent_name.is_empty()));
        let name = found.map_or(title.trim(), |t| t.name);
        if !name.starts_with("$$$") {
            name.clone_into(&mut sheet.name);
        }
        sheet.parent = found.map(|t| t.parent).filter(|parent| *parent > 0);
    }
}

fn settings(lines: &mut Lines<'_>, settings: &mut Settings) {
    let mut fonts = false;
    let mut font = FontChoice::Stroke;
    while let Some(line) = lines.next_filled() {
        let value = |name: &str| line.strip_prefix(name).map(str::trim);
        if let Some(size) = value("SHEET SIZE") {
            size.clone_into(&mut settings.paper);
        } else if let Some(name) = value("JOBNAME") {
            name.trim_matches('"').clone_into(&mut settings.job);
        } else if let Some(width) = value("BUSWIDTH") {
            settings.bus_width = items::setting(width);
        } else if let Some(size) = value("TIEDOTSIZE") {
            settings.dot_size = items::setting(size);
        } else if let Some(size) = value("NETNAMESIZE") {
            settings.net_name_height = items::setting(size);
        } else if let Some(mode) = value("FONT MODE") {
            fonts = mode.eq_ignore_ascii_case("System");
        } else if let Some(name) = value("DEFAULT FONT") {
            font = cursor::font(name);
        }
    }
    if let (true, FontChoice::Named(font)) = (fonts, font) {
        settings.default_font = Some(font);
    }
}

fn fields(lines: &mut Lines<'_>, fields: &mut Vec<(String, String)>) {
    while let Some(line) = lines.next_filled() {
        if line.starts_with('"') {
            fields.push(symbols::attribute(line));
        }
    }
}

/// Reads a library, or several in one file.
pub(super) fn read_library(text: &str) -> (String, Vec<data::Decal>, Vec<data::PartType>) {
    let mut lines = Lines::new(text);
    let (mut version, mut decals, mut types) = (String::new(), Vec::new(), Vec::new());
    while let Some(line) = lines.next_section() {
        let word = keyword(line).unwrap_or_default();
        if word.starts_with("PADS-LIBRARY")
            && let Some(value) = word.split('-').find(|v| v.starts_with('V'))
        {
            value.clone_into(&mut version);
        }
        if word.starts_with(DECALS) {
            decals.extend(symbols::decals(&mut lines));
        } else if word.starts_with(PART_TYPES) {
            types.extend(symbols::part_types(&mut lines, true));
        }
    }
    (version, decals, types)
}
