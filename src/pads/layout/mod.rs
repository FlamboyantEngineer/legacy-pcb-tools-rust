//! PADS Layout: boards as text (`.asc`) and as a binary file (`.pcb`), and decal libraries as text (`.d`).

mod ascii;
mod binary;
mod build;
mod library;
mod model;

use ecad_model::Design;

use crate::Error;

/// Whether the bytes are a board or a decal library of PADS Layout.
pub(crate) fn is_layout(_file_name: &str, bytes: &[u8]) -> bool {
    ascii::is_ascii(bytes) || binary::is_binary(bytes)
}

/// Whether the bytes are a library of decals.
pub(crate) fn is_library(bytes: &[u8]) -> bool {
    library::is_library(bytes)
}

/// Reads a board, or a decal library as footprints.
pub(crate) fn read(file_name: &str, bytes: &[u8]) -> Result<Design, Error> {
    if library::is_library(bytes) {
        return Ok(build::library(file_name, library::read(bytes)));
    }
    if ascii::is_ascii(bytes) {
        return Ok(build::board(file_name, ascii::read(bytes)?));
    }
    if binary::is_binary(bytes) {
        return Ok(build::board(file_name, binary::read(bytes)?));
    }
    Err(Error::UnknownFormat)
}
