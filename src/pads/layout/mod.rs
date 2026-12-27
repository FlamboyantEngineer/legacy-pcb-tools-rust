//! Boards and decals of PADS Layout.

use ecad_model::Design;

use crate::Error;

/// Whether the bytes are a board or a library of decals.
pub(crate) fn is_layout(_file_name: &str, _bytes: &[u8]) -> bool {
    false
}

/// Reads the file.
pub(crate) fn read(_file_name: &str, _bytes: &[u8]) -> Result<Design, Error> {
    Err(Error::UnknownFormat)
}
