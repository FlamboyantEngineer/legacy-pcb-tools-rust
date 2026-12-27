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
pub(crate) fn identify(file_name: &str, bytes: &[u8]) -> Option<FileKind> {
    if binary::is_binary(bytes) {
        let extension = file_name.rsplit('.').next().unwrap_or_default();
        return Some(match extension.to_ascii_lowercase().as_str() {
            "sch" => FileKind::EagleSchematic,
            "lbr" => FileKind::EagleLibrary,
            _ => FileKind::EagleBoard,
        });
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
    let root = if binary::is_binary(bytes) {
        binary::read(bytes)?
    } else {
        tree::parse(bytes)?
    };
    let drawing = root
        .child("drawing")
        .ok_or_else(|| Error::damaged("the EAGLE file has no drawing"))?;
    let mut design = Design::new(SourceFormat::Other, file_name);
    design.source.generator = Some("EAGLE".to_owned());
    design.source.version = root.attr("version").map(str::to_owned);
    let mut notes = Notes::default();
    if let Some(board) = drawing.child("board") {
        design.board = Some(board::board(drawing, board, &mut notes));
        design.source.board_file = Some(file_name.to_owned());
    }
    if let Some(schematic) = drawing.child("schematic") {
        let (sheets, variants) = schematic::schematic(file_name, drawing, schematic, &mut notes);
        design.schematic = Some(sheets);
        design.variants = variants;
    }
    if let Some(library) = drawing.child("library") {
        design.footprints = board::footprints(drawing, library, &mut notes);
        design.symbols = schematic::symbols(drawing, library, &mut notes);
    }
    design.diagnostics = notes.finish();
    Ok(design)
}
