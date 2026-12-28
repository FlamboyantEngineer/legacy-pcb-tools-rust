//! Reads the files of OrCAD, Allegro, EAGLE and PADS into the format-neutral [`ecad_model`] design, so that they show
//! in the same viewers as a KiCad or Altium design. It only reads: nothing here writes these formats.
//!
//! | Format | Board | Schematic | Libraries |
//! | --- | --- | --- | --- |
//! | OrCAD | `.brd` of Allegro and OrCAD PCB Editor | `.dsn` of Capture | `.dra`, `.olb` |
//! | EAGLE | `.brd` | `.sch` | `.lbr` |
//! | PADS | `.pcb`, `.asc` | `.sch`, `.txt` | `.d`, `.c`, `.p` |
//!
//! [`read_any`] tells the formats apart by their content. [`identify`] only says what a file is.
//! [`find_designs`] finds the designs in a folder, each board with its schematic, and [`open_design`] opens them.
//!
//! ```
//! use legacy_pcb_tools::{FileKind, identify};
//!
//! let board = b"<?xml version=\"1.0\"?><eagle version=\"9.6.2\"><drawing><board/></drawing></eagle>";
//! assert_eq!(identify("clock.brd", board), Some(FileKind::EagleBoard));
//! ```
//!
//! # Conventions
//!
//! Lengths are integer nanometres, Y up, angles in degrees counter-clockwise. Input is taken from memory only, so the
//! crate also runs in a browser. Damaged input never panics. What a reader left out is in
//! [`Design::diagnostics`], with a stable code. The requirements are in the
//! [specification](https://github.com/FlamboyantEngineer/legacy-pcb-tools-rust/tree/main/specs).

#![cfg_attr(
    not(test),
    warn(
        clippy::print_stderr,
        clippy::print_stdout,
        clippy::unwrap_in_result,
        clippy::unwrap_used
    )
)]
#![forbid(unsafe_code)]

mod compound;
mod designs;
mod eagle;
mod error;
mod notes;
mod orcad;
mod pads;
mod text;

use ecad_model::Design;

pub use designs::{
    DESIGN_START, DesignOptions, find_designs, find_designs_with, has_design_name, may_be_design,
    open_design,
};
pub use error::Error;

/// What a file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FileKind {
    /// A board or a package symbol of Allegro or OrCAD PCB Editor (`.brd`, `.dra`).
    AllegroDrawing,
    /// A design or a symbol library of OrCAD Capture (`.dsn`, `.olb`).
    CaptureDesign,
    /// An EAGLE board (`.brd`).
    EagleBoard,
    /// An EAGLE schematic (`.sch`).
    EagleSchematic,
    /// An EAGLE library with footprints and symbols (`.lbr`).
    EagleLibrary,
    /// A PADS Layout board, binary or ASCII (`.pcb`, `.asc`).
    PadsLayout,
    /// A PADS Logic schematic, binary or ASCII (`.sch`, `.txt`).
    PadsLogic,
    /// An ASCII library of PADS: footprints (`.d`), symbols (`.c`) or part types (`.p`).
    PadsLibrary,
}

/// What a file is, by its content. The name only decides where the content does not.
///
/// A damaged file is still what it was, as far as that can be told, and [`read_any`] says what is wrong with it.
pub fn identify(file_name: &str, bytes: &[u8]) -> Option<FileKind> {
    if let Some(kind) = eagle::identify(bytes) {
        return Some(kind);
    }
    if orcad::capture::is_design(file_name, bytes) {
        return Some(FileKind::CaptureDesign);
    }
    if pads::layout::is_library(bytes) || pads::logic::is_library(bytes) {
        return Some(FileKind::PadsLibrary);
    }
    if pads::layout::is_layout(file_name, bytes) {
        return Some(FileKind::PadsLayout);
    }
    if pads::logic::is_logic(file_name, bytes) {
        return Some(FileKind::PadsLogic);
    }
    orcad::allegro::is_drawing(bytes).then_some(FileKind::AllegroDrawing)
}

/// Reads one file of any of the formats.
///
/// A board is in [`Design::board`], a schematic in [`Design::schematic`], and what a library holds in
/// [`Design::footprints`] and [`Design::symbols`].
///
/// # Errors
///
/// When the format is unknown, its version is not supported, or the file is too damaged to open. Smaller faults are
/// notes in [`Design::diagnostics`].
pub fn read_any(file_name: &str, bytes: &[u8]) -> Result<Design, Error> {
    // Parse XML only once here, and let the reader explain malformed documents.
    if eagle::may_be_xml(bytes) {
        return eagle::read(file_name, bytes);
    }
    match identify(file_name, bytes).ok_or(Error::UnknownFormat)? {
        FileKind::AllegroDrawing => orcad::allegro::read(file_name, bytes),
        FileKind::CaptureDesign => orcad::capture::read(file_name, bytes),
        FileKind::EagleBoard | FileKind::EagleSchematic | FileKind::EagleLibrary => {
            eagle::read(file_name, bytes)
        }
        FileKind::PadsLayout => pads::layout::read(file_name, bytes),
        FileKind::PadsLibrary if pads::layout::is_library(bytes) => {
            pads::layout::read(file_name, bytes)
        }
        FileKind::PadsLogic | FileKind::PadsLibrary => pads::logic::read(file_name, bytes),
    }
}
