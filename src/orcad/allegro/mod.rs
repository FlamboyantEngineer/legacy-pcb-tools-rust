//! Boards and package symbols of Allegro and OrCAD PCB Editor.

mod blocks;

use ecad_model::Design;

use crate::Error;
pub(crate) use blocks::is_drawing;

/// Reads the file.
pub(crate) fn read(_file_name: &str, _bytes: &[u8]) -> Result<Design, Error> {
    Err(Error::UnknownFormat)
}
