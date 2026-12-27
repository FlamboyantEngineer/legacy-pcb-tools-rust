//! The parts on the board.

use super::decals::Library;
use super::sections::{Row, Sections};
use super::{table, texts};
use crate::pads::layout::model::Part;

/// Reads the parts in the order of the file, by which the nets know them.
pub(super) fn parts(file: &Sections<'_>, library: &Library) -> Vec<Part> {
    let rows = file.rows(table::PARTS);
    rows.map(|row| Part {
        name: row.text(0, 16),
        kind: library.type_name(kind(row)).unwrap_or_default().to_owned(),
        alternate: alternate(row),
        at: Some(file.place(row, 16)),
        rotation: row.angle(24),
        bottom: row.int(28) & 1 != 0,
        labels: texts::labels(file, row.index(52)),
        ..Part::default()
    })
    .collect()
}

/// The place of the part type in its table.
pub(super) fn kind(row: Row<'_>) -> Option<usize> {
    row.index(72)
}

/// Which decal of the part type the part has.
pub(super) fn alternate(row: Row<'_>) -> usize {
    usize::from(row.byte(85))
}
