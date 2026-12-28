//! The binary files of EAGLE before version 6, as the same elements that the XML has.
//!
//! The file is a stream of records of 24 bytes, a list of long texts and a few blocks with the design rules and the
//! net classes. A record counts the records inside it, so the stream is a tree. It refers to libraries, packages, parts
//! and pins by their place in the list; the elements made here have their names, as in the XML.

mod board;
mod library;
mod records;
mod schematic;
mod shapes;
mod trailer;

use records::{Kind, Record};
use trailer::Trailer;

use super::tree::Node;
use crate::{Error, FileKind};

/// The versions whose records are known.
const VERSIONS: std::ops::RangeInclusive<u8> = 3..=5;

/// What the drawing is, if the bytes start as a binary file of EAGLE.
pub(super) fn identify(bytes: &[u8]) -> Option<FileKind> {
    let records = bytes.as_chunks::<{ records::LEN }>().0;
    let (first, rest) = records.split_first()?;
    let is_drawing =
        first[0] == Kind::Drawing.code() && matches!(first[1], 0 | 0x80) && first[8] < 6;
    // A grid and layers without anything inside come first.
    let content = rest
        .iter()
        .find(|r| !matches!(r[0], 0x11..=0x13))
        .and_then(|r| Kind::of(r[0]));
    match content {
        Some(Kind::Board) if is_drawing => Some(FileKind::EagleBoard),
        Some(Kind::Schematic) if is_drawing => Some(FileKind::EagleSchematic),
        Some(Kind::Library) if is_drawing => Some(FileKind::EagleLibrary),
        _ => None,
    }
}

/// Reads the file.
pub(super) fn read(bytes: &[u8]) -> Result<Node, Error> {
    let records = bytes.as_chunks::<{ records::LEN }>().0;
    let header = records
        .first()
        .ok_or_else(|| Error::damaged("the EAGLE file has no header"))?;
    let (major, minor) = (header[8], header[9]);
    let version = format!("{major}.{minor}");
    if !VERSIONS.contains(&major) {
        return Err(Error::UnsupportedVersion(format!("EAGLE {version}")));
    }
    let count = Record::plain(header).u32_at(4) as usize;
    let trailer = Trailer::read(bytes.get(count.saturating_mul(records::LEN)..));
    let top = records::tree(
        records.get(1..count).unwrap_or(&records[1..]),
        major,
        trailer.texts.iter(),
    );

    let layers = top.iter().filter(|r| r.kind == Some(Kind::Layer));
    let mut drawing =
        Node::new("drawing").with_child(Node::new("layers").with_children(layers.map(layer)));
    for record in &top {
        drawing.children.extend(match record.kind {
            Some(Kind::Board) => Some(board::board(record, &trailer)),
            Some(Kind::Schematic) => Some(schematic::schematic(record, &trailer)),
            Some(Kind::Library) => Some(library::library(record, library::name_of(record))),
            _ => None,
        });
    }
    Ok(Node::new("eagle")
        .with("version", version)
        .with_child(drawing))
}

fn layer(record: &Record<'_>) -> Node {
    let flags = record.byte(2);
    let yes_no = |yes: bool| if yes { "yes" } else { "no" };
    Node::new("layer")
        .with("number", record.byte(3))
        .with("name", record.text(15))
        .with("color", record.byte(6))
        .with("fill", record.byte(5))
        .with("visible", yes_no(flags & 0x0C != 0))
        .with("active", yes_no(flags & 0x02 != 0))
}

#[cfg(test)]
mod tests;
