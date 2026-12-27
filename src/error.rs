//! Why a file could not be opened.

use std::fmt;

/// Why a reader gave no design. What a reader only left out is in
/// [`Design::diagnostics`](ecad_model::Design::diagnostics) instead.
///
/// ```
/// use legacy_pcb_tools::{Error, read_any};
///
/// assert_eq!(read_any("notes.txt", b"hello").unwrap_err(), Error::UnknownFormat);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The bytes are none of the formats that this library reads.
    UnknownFormat,
    /// The format is known, but not this version of it. Holds what the file says about its version.
    UnsupportedVersion(String),
    /// A file of a design is not there or could not be read. Holds its path and why.
    Unreadable(String),
    /// The file ends too early or contradicts itself. Holds what was being read.
    Damaged(String),
}

impl Error {
    pub(crate) fn damaged(what: impl Into<String>) -> Self {
        Self::Damaged(what.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFormat => {
                f.write_str("The file is no OrCAD, Allegro, EAGLE or PADS file that can be read.")
            }
            Self::UnsupportedVersion(version) => {
                write!(f, "This version of the format is not supported: {version}.")
            }
            Self::Unreadable(why) => write!(f, "The file cannot be read: {why}."),
            Self::Damaged(what) => write!(f, "The file is damaged: {what}."),
        }
    }
}

impl std::error::Error for Error {}
