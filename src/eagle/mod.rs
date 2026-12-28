//! EAGLE: boards, schematics and libraries, as XML since version 6 and binary before.

mod binary;
mod board;
mod budget;
mod schematic;
mod tree;

use ecad_model::{Design, SourceFormat};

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
    let source = crate::text::decode(bytes);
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
        design.variants = board::variants(board, "elements");
    }
    if let Some(schematic) = drawing.child("schematic") {
        let (sheets, variants) = schematic::schematic(file_name, drawing, schematic, &mut notes);
        design.schematic = Some(sheets);
        design.variants = variants;
    }
    if let Some(library) = drawing.child("library") {
        design.footprints = board::footprints(file_name, drawing, library, &mut notes);
        design.symbols = schematic::symbols(drawing, library, &mut notes);
    }
    design.diagnostics = notes.finish();
    Ok(design)
}
