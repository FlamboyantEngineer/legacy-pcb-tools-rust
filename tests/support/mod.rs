//! Common checks and inputs for the format readers.

use ecad_model::schematic::{Schematic, Sheet};
use ecad_model::{Board, Design, Layer, Point};
use legacy_pcb_tools::{Error, read_any};

/// Diagnostic codes in the order the file produced them.
pub fn codes(design: &Design) -> Vec<&str> {
    design.diagnostics.iter().map(|d| d.code.as_str()).collect()
}

/// Check one note without imposing any order on the others.
pub fn has_code(design: &Design, code: &str) -> bool {
    design.diagnostics.iter().any(|note| note.code == code)
}

/// The exact name in the layer table. `Board::layer_named` also accepts aliases and stackup names.
pub fn named_layer(board: &Board, name: &str) -> Option<Layer> {
    board
        .layers
        .iter()
        .find(|l| l.name == name)
        .map(|l| l.layer)
}

/// # Panics
/// When this file did not yield a schematic.
pub fn schematic(design: &Design) -> &Schematic {
    design.schematic.as_ref().expect("a schematic")
}

/// A sheet in file order.
///
/// # Panics
/// When this file has no such sheet.
pub fn sheet(design: &Design, index: usize) -> &Sheet {
    &schematic(design).sheets[index]
}

/// A file coordinate given in millimetres.
pub fn mm(x: f64, y: f64) -> Point {
    Point::from_mm(x, y)
}

/// Damage just one byte per read without copying the entire file for every position.
///
/// # Errors
/// Returns the error of the reader on the changed file.
pub fn read_with_byte(
    name: &str,
    bytes: &mut [u8],
    at: usize,
    change: impl FnOnce(u8) -> u8,
) -> Result<Design, Error> {
    let original = bytes[at];
    bytes[at] = change(original);
    let result = read_any(name, bytes);
    bytes[at] = original;
    result
}
