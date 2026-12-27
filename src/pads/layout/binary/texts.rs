//! Texts: free ones, those of drawings and decals, and the labels of parts.

use ecad_model::Point;
use ecad_model::geometry::{HAlign, VAlign};

use super::sections::{Row, Sections};
use super::table;
use crate::pads::layout::model::{Font, Label, Text};

/// What the highest byte of the link of a text says: another text follows.
const FOLLOWED: u32 = 0x08;
/// The longest text.
const LONGEST: usize = 4096;

/// What the kind of a text says that it shows.
const FREE: u8 = 0;
const REFERENCE: u8 = 2;
const PART_TYPE: u8 = 3;

/// The texts that belong to nothing.
pub(super) fn free(file: &Sections<'_>) -> Vec<Text> {
    let rows = file.rows(table::TEXTS);
    let free = rows.filter(|r| r.word(48) == 0 && kind(*r) == FREE && r.half(40) == 0xFFFE);
    free.map(|r| Text {
        at: file.place(r, 8),
        ..text(file, r)
    })
    .collect()
}

fn kind(row: Row<'_>) -> u8 {
    row.byte(62) & 0x07
}

/// The records from the first one of an owner to its last one.
fn chain<'a>(file: &Sections<'a>, first: Option<usize>) -> Vec<Row<'a>> {
    let mut rows = Vec::new();
    let mut next = first;
    while let Some(index) = next {
        if file.run(table::TEXTS, next, Some(1)).is_empty() {
            break;
        }
        let row = file.row(table::TEXTS, index);
        rows.push(row);
        let link = row.word(48);
        next = (link >> 24 == FOLLOWED)
            .then(|| usize::try_from(link & 0x00FF_FFFF).ok())
            .flatten();
    }
    rows
}

/// The texts of a drawing or a decal, moved by `origin`.
pub(super) fn owned(file: &Sections<'_>, first: Option<usize>, origin: Point) -> Vec<Text> {
    let rows = chain(file, first).into_iter().filter(|r| kind(*r) == FREE);
    rows.map(|r| {
        let mut text = text(file, r);
        text.at = text.at + origin;
        text
    })
    .collect()
}

/// The labels of a part or a decal.
pub(super) fn labels(file: &Sections<'_>, first: Option<usize>) -> Vec<Label> {
    let rows = chain(file, first).into_iter().filter(|r| kind(*r) != FREE);
    rows.map(|row| {
        let mut text = text(file, row);
        match kind(row) {
            REFERENCE => "Ref.Des.".clone_into(&mut text.content),
            PART_TYPE => "Part Type".clone_into(&mut text.content),
            _ => {}
        }
        Label {
            text,
            value: row.byte(62) & 0x20 != 0,
            name: false,
            upright: row.byte(62) & 0x18 != 0,
        }
    })
    .collect()
}

fn text(file: &Sections<'_>, row: Row<'_>) -> Text {
    let alignment = row.byte(63);
    let content = row
        .index(44)
        .map(|at| file.whole(table::STRINGS).text(at, LONGEST));
    Text {
        at: row.point(8),
        rotation: row.angle(16),
        level: i32::from(row.byte(60)),
        height: row.length(0).max(0),
        pen: row.length(4).max(0),
        mirrored: row.int(20) & 1 != 0,
        h_align: match alignment & 0x03 {
            1 => HAlign::Center,
            2 => HAlign::Right,
            _ => HAlign::Left,
        },
        v_align: match alignment >> 4 & 0x03 {
            1 => VAlign::Middle,
            2 => VAlign::Top,
            _ => VAlign::Bottom,
        },
        font: Font::default(),
        content: content.unwrap_or_default().replace("\\n", "\n"),
    }
}
