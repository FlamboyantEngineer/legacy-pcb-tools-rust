//! The binary form of a board.
//!
//! The file is a copy of the tables that the program has in memory. Every record is read here at the place where it
//! really starts, so all versions share one description. A table that is shorter than others say gives fewer items, not
//! an error.

mod decals;
mod drawings;
mod layers;
mod nets;
mod parts;
mod pours;
mod routes;
mod sections;
mod texts;

use ecad_model::Diagnostic;

use super::model::Layout;
use crate::Error;
use sections::Sections;

/// The numbers of the tables that are read.
mod table {
    pub(super) const STACKS: usize = 4;
    pub(super) const LANDS: usize = 5;
    pub(super) const TEXTS: usize = 8;
    pub(super) const STRINGS: usize = 9;
    pub(super) const DRAWINGS: usize = 10;
    pub(super) const PIECES: usize = 11;
    pub(super) const CORNERS: usize = 12;
    pub(super) const ARCS: usize = 13;
    pub(super) const DECALS: usize = 14;
    pub(super) const TERMINALS: usize = 15;
    pub(super) const TERMINAL_STACKS: usize = 16;
    pub(super) const TYPES: usize = 17;
    pub(super) const PIN_NAMES: usize = 21;
    pub(super) const PARTS: usize = 22;
    pub(super) const NETS: usize = 23;
    pub(super) const CONNECTIONS: usize = 24;
    pub(super) const NODE_PAGES: usize = 25;
    pub(super) const PAGES: usize = 26;
    pub(super) const LAYER_NODES: usize = 27;
    pub(super) const NODES_BY_LAYER: usize = 29;
    pub(super) const NET_JUNCTIONS: usize = 49;
    pub(super) const POURS: usize = 52;
    pub(super) const POUR_PIECES: usize = 53;
    pub(super) const POUR_CORNERS: usize = 54;
    pub(super) const POUR_ARCS: usize = 55;
    pub(super) const JUNCTIONS: usize = 60;
    pub(super) const NODES: usize = 61;
    pub(super) const TRACKS: usize = 62;
    pub(super) const LAYER_ORDER: usize = 63;
    pub(super) const TRACK_CORNERS: usize = 64;
    pub(super) const LAYERS: usize = 69;
}

/// Whether the bytes are a binary board.
pub(super) fn is_binary(bytes: &[u8]) -> bool {
    sections::header(bytes).is_some()
}

/// Reads a binary board.
pub(super) fn read(bytes: &[u8]) -> Result<Layout, Error> {
    let file = Sections::open(bytes)?;
    let mut layout = Layout {
        version: format!("{:04X}", file.version),
        program: "PADS Layout".to_owned(),
        copper: file.copper,
        layers: layers::layers(&file),
        ..Layout::default()
    };
    if !file.is_tested() {
        layout.notes.add(
            Diagnostic::warning(
                "pads.pcb.version",
                "No file of this version was tested. Compare the board with the original.",
            ),
            layout.version.clone(),
        );
    }
    drawings::drawings(&file, &mut layout);
    layout.texts.extend(texts::free(&file));
    let library = decals::Library::read(&file, &mut layout);
    layout.parts = parts::parts(&file, &library);
    let mut nets = nets::Nets::read(&file, &library, &layout.parts);
    routes::vias(&file, &library, &mut nets, &mut layout);
    routes::tracks(&file, &layout.layers, &mut nets, &mut layout.notes);
    layout.pours = pours::pours(&file, &nets);
    library.finish(&mut layout);
    layout.nets = nets.finish();
    layout.notes.add(
        Diagnostic::info(
            "pads.pcb.binary",
            "The binary file was read without its attributes, net classes, jumpers, test points and types of planes. \
             The text export of the same board has them.",
        ),
        "",
    );
    Ok(layout)
}
