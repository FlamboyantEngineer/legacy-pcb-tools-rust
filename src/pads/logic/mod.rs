//! Schematics, symbols and part types of PADS Logic.

use ecad_model::Design;

use crate::Error;

/// Whether the bytes are a schematic or a library of symbols or part types.
pub(crate) fn is_logic(_file_name: &str, _bytes: &[u8]) -> bool {
    false
}

/// Reads the file.
pub(crate) fn read(_file_name: &str, _bytes: &[u8]) -> Result<Design, Error> {
    Err(Error::UnknownFormat)
}
