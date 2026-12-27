//! Schematics and symbol libraries of OrCAD Capture.

use ecad_model::Design;

use crate::Error;

/// Whether the bytes are a Capture design or library.
pub(crate) fn is_design(_bytes: &[u8]) -> bool {
    false
}

/// Reads the file.
pub(crate) fn read(_file_name: &str, _bytes: &[u8]) -> Result<Design, Error> {
    Err(Error::UnknownFormat)
}
