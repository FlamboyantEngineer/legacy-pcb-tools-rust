//! Boards and footprints of EAGLE.

use ecad_model::board::Board;

use super::Node;
use crate::notes::Notes;

/// The board of a `.brd` file.
pub(super) fn board(_drawing: &Node, _board: &Node, _notes: &mut Notes) -> Board {
    Board::default()
}

/// The footprints of a library.
pub(super) fn footprints(_drawing: &Node, _library: &Node, _notes: &mut Notes) -> Vec<Board> {
    Vec::new()
}
