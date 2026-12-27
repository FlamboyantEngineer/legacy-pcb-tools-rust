//! The binary files of EAGLE before version 6, as the same elements that the XML has.

use super::tree::Node;
use crate::Error;

/// Whether the bytes start as a binary file of EAGLE.
pub(super) fn is_binary(_bytes: &[u8]) -> bool {
    false
}

/// Reads the file.
pub(super) fn read(_bytes: &[u8]) -> Result<Node, Error> {
    Err(Error::UnknownFormat)
}
