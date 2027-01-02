//! EAGLE: boards, schematics and libraries, as XML since version 6 and binary before.

mod binary;
mod board;
mod budget;
mod curves;
mod schematic;
mod tree;

use std::collections::HashMap;

use ecad_model::{Design, SourceFormat, Variant};

use crate::notes::Notes;
use crate::{Error, FileKind};
use tree::Node;

/// A cheap filter before asking the XML parser about the root. The prologue can be long.
pub(crate) fn may_be_xml(bytes: &[u8]) -> bool {
    let text = crate::text::start(bytes);
    text.starts_with(b"<") && text.windows(6).any(|w| w == b"<eagle")
}

/// What the file is, if it is one of EAGLE.
pub(crate) fn identify(bytes: &[u8]) -> Option<FileKind> {
    if !may_be_xml(bytes) {
        return binary::identify(bytes);
    }
    let source = crate::text::borrow_or_decode(bytes);
    let Ok(document) = tree::document(&source) else {
        return damaged_kind(&source);
    };
    let root = document.root_element();
    if !root.has_tag_name("eagle") {
        return None;
    }
    let drawing = root.children().find(|n| n.has_tag_name("drawing"))?;
    drawing.children().find_map(|n| match n.tag_name().name() {
        "board" => Some(FileKind::EagleBoard),
        "schematic" => Some(FileKind::EagleSchematic),
        "library" => Some(FileKind::EagleLibrary),
        _ => None,
    })
}

/// What an XML file that is damaged somewhere was: the first element that says so comes before all its content.
fn damaged_kind(source: &str) -> Option<FileKind> {
    let (_, drawing) = source.split_once("<eagle")?.1.split_once("<drawing")?;
    let kind = |tag: &str| {
        let name = tag
            .split(|c: char| c == '>' || c == '/' || c.is_whitespace())
            .next();
        match name {
            Some("board") => Some(FileKind::EagleBoard),
            Some("schematic") => Some(FileKind::EagleSchematic),
            Some("library") => Some(FileKind::EagleLibrary),
            _ => None,
        }
    };
    drawing.split('<').find_map(kind)
}

/// Reads the file.
pub(crate) fn read(file_name: &str, bytes: &[u8]) -> Result<Design, Error> {
    let root = if binary::identify(bytes).is_some() {
        binary::read(bytes)?
    } else {
        tree::parse(bytes)?
    };
    if root.name != "eagle" {
        return Err(Error::UnknownFormat);
    }
    let drawing = root
        .child("drawing")
        .ok_or_else(|| Error::damaged("the EAGLE file has no drawing"))?;
    let kinds = ["board", "schematic", "library"];
    if !kinds.iter().any(|kind| drawing.child(kind).is_some()) {
        return Err(Error::damaged("the EAGLE drawing has no design or library"));
    }
    let mut design = Design::new(SourceFormat::Eagle, file_name);
    design.source.generator = Some("EAGLE".to_owned());
    design.source.version = root.attr("version").map(str::to_owned);
    let mut notes = Notes::default();
    if let Some(board) = drawing.child("board") {
        design.board = Some(board::board(file_name, drawing, board, &mut notes));
        design.source.board_file = Some(file_name.to_owned());
        let names = board.list("variantdefs").filter_map(|v| v.attr("name"));
        design.variants = variants(names, board.list("elements"));
    }
    if let Some(schematic) = drawing.child("schematic") {
        design.schematic = Some(schematic::schematic(
            file_name, drawing, schematic, &mut notes,
        ));
        let names = schematic
            .list("variantdefs")
            .map(|v| v.attr("name").unwrap_or_default());
        design.variants = variants(names, schematic.list("parts"));
    }
    if let Some(library) = drawing.child("library") {
        design.footprints = board::footprints(file_name, drawing, library, &mut notes);
        design.symbols = schematic::symbols(drawing, library, &mut notes);
    }
    design.diagnostics = notes.finish();
    Ok(design)
}

/// Changes to top-level parts. A module instance has its own names for its parts.
fn variants<'a>(
    names: impl Iterator<Item = &'a str>,
    parts: impl Iterator<Item = &'a Node>,
) -> Vec<Variant> {
    let mut variants = Vec::new();
    let mut by_name = HashMap::new();
    for name in names {
        by_name.entry(name).or_insert(variants.len());
        variants.push(Variant::new(name));
    }
    if variants.is_empty() {
        return variants;
    }
    for part in parts {
        for change in part.all("variant") {
            let wanted = change.attr("name").unwrap_or_default();
            let Some(&index) = by_name.get(wanted) else {
                continue;
            };
            let entry = variants[index].part_mut(part.attr("name").unwrap_or_default());
            if change.attr("populate") == Some("no") {
                entry.dnp = Some(true);
            }
            if let Some(value) = change.attr("value") {
                entry.fields.insert("Value".to_owned(), value.to_owned());
            }
        }
    }
    variants
}

/// The name of a file without folders and its extension.
fn stem(file_name: &str) -> &str {
    let name = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    name.rsplit_once('.').map_or(name, |(name, _)| name)
}

fn only_vector_font(drawing: &Node) -> bool {
    let mut settings = drawing.list("settings");
    settings.any(|s| s.attr("alwaysvectorfont") == Some("yes"))
}

/// The name that a text consists of, if it is a placeholder such as `>NAME`.
fn placeholder(text: &str) -> Option<String> {
    let name = text.trim().strip_prefix('>')?;
    let is_name = !name.is_empty() && !name.contains(char::is_whitespace);
    is_name.then(|| name.to_uppercase())
}

/// The vector font is drawn with lines and needs no font name.
fn font(node: &Node, only_vector_font: bool) -> Option<String> {
    match node.attr("font") {
        _ if only_vector_font => None,
        Some("vector") => None,
        Some("fixed") => Some("Courier New".to_owned()),
        _ => Some("Arial".to_owned()),
    }
}
