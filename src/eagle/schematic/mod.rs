//! Schematics and symbols of EAGLE.

use ecad_model::schematic::{SchSymbol, Schematic};

use super::Node;
use crate::notes::Notes;

/// The schematic of a `.sch` file.
pub(super) fn schematic(
    _file_name: &str,
    _drawing: &Node,
    _schematic: &Node,
    _notes: &mut Notes,
) -> Schematic {
    Schematic::default()
}

/// The symbols of a library.
pub(super) fn symbols(_drawing: &Node, _library: &Node, _notes: &mut Notes) -> Vec<SchSymbol> {
    Vec::new()
}
