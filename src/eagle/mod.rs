//! EAGLE: boards, schematics and libraries, as XML since version 6 and binary before.

mod binary;
mod board;
mod schematic;
mod tree;

use ecad_model::{Design, SourceFormat};

use crate::notes::Notes;
use crate::{Error, FileKind};
use tree::Node;

/// What the file is, if it is one of EAGLE.
pub(crate) fn identify(bytes: &[u8]) -> Option<FileKind> {
    if let Some(kind) = binary::identify(bytes) {
        return Some(kind);
    }
    let head = bytes.get(..bytes.len().min(4096)).unwrap_or_default();
    let is_eagle = head.windows(6).any(|w| w == b"<eagle");
    if !is_eagle {
        return None;
    }
    let holds = |tag: &[u8]| bytes.windows(tag.len()).any(|w| w == tag);
    // Boards and schematics have libraries inside.
    Some(if holds(b"<board") {
        FileKind::EagleBoard
    } else if holds(b"<schematic") {
        FileKind::EagleSchematic
    } else {
        FileKind::EagleLibrary
    })
}

/// Reads the file.
pub(crate) fn read(file_name: &str, bytes: &[u8]) -> Result<Design, Error> {
    let root = if binary::identify(bytes).is_some() {
        binary::read(bytes)?
    } else {
        tree::parse(bytes)?
    };
    let drawing = root
        .child("drawing")
        .ok_or_else(|| Error::damaged("the EAGLE file has no drawing"))?;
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
