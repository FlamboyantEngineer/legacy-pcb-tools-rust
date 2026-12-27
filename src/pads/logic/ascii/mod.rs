//! The text files: a schematic export and the libraries of CAE decals and part types.

mod cursor;
mod items;
mod sheet;
mod symbols;

use super::data::{self, FontChoice, Schematic, Settings, Sheet};
use crate::notes::Notes;
use cursor::{Fields, Lines, keyword};
use ecad_model::Diagnostic;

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
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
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
    while let Some(line) = lines.next_section() {
        let Some(word) = keyword(line) else {
            continue;
        };
        match word {
            "END" => break,
            "SCH" => settings(&mut lines, &mut design.settings),
            "FIELDS" => fields(&mut lines, &mut design.fields),
            "SHT" => {
                let next = sheet_header(line);
                if std::mem::replace(&mut started, true) || !is_empty(&sheet) {
                    design.sheets.push(std::mem::replace(&mut sheet, next));
                } else {
                    sheet = next;
                }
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

/// The code page that the header names, as in `CP1250`.
pub(super) fn code_page(bytes: &[u8]) -> Option<u32> {
    let header = String::from_utf8_lossy(bytes.get(..HEADER).unwrap_or(bytes));
    let word = keyword(header.lines().next()?)?;
    word.split('-')
        .find_map(|part| part.strip_prefix("CP")?.parse().ok())
}

/// `*SHT* number name parent-number parent-name`. A sheet of the top level has the parent -1 or 0.
fn sheet_header(line: &str) -> Sheet {
    let mut fields = Fields::new(line);
    fields.word();
    let number = fields.integer();
    // A name can have spaces in it, so that the parent is taken from the right.
    let rest = fields.rest();
    let mut words = rest.rsplitn(3, char::is_whitespace);
    let _parent_name = words.next();
    let parent = words.next().and_then(cursor::number).unwrap_or(-1.0) as i64;
    let name = words.next().unwrap_or(rest).trim();
    Sheet {
        number,
        name: if name.starts_with("$$$") {
            String::new()
        } else {
            name.to_owned()
        },
        parent: (parent > 0).then_some(parent),
        ..Sheet::default()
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
        if word.starts_with("PADS-LIBRARY") {
            word.rsplit('-')
                .next()
                .unwrap_or_default()
                .clone_into(&mut version);
        }
        if word.starts_with(DECALS) {
            decals.extend(symbols::decals(&mut lines));
        } else if word.starts_with(PART_TYPES) {
            types.extend(symbols::part_types(&mut lines, true));
        }
    }
    (version, decals, types)
}
