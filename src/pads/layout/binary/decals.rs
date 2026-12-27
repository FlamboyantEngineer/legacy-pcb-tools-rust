//! The library in the board: pad stacks, decals and part types.

use std::collections::BTreeMap;

use super::drawings::{of_decal, pieces};
use super::sections::{Row, Sections};
use super::{table, texts};
use crate::pads::layout::model::{
    Decal, Finger, Form, Hole, INNER, Land, Layout, MOUNTED, PartType, Stack, Terminal,
};

/// How many decals a part type can name.
const DECALS_OF_TYPE: usize = 16;

/// Decals and part types by their place in the file, which is how parts and vias name them.
#[derive(Debug, Default)]
pub(super) struct Library {
    decals: Vec<(String, Decal)>,
    types: Vec<(String, PartType)>,
}

impl Library {
    pub fn read(file: &Sections<'_>, layout: &mut Layout) -> Self {
        let mut library = Self::default();
        for row in file.rows(table::DECALS) {
            let name = row.text(0, 44);
            let mut decal = Decal {
                terminals: terminals(file, row),
                stacks: stacks(file, row),
                labels: texts::labels(file, row.index(80)),
                texts: texts::owned(file, row.index(80), ecad_model::Point::default()),
                ..Decal::default()
            };
            if let Some(drawing) = of_decal(file, row.index(76), &name) {
                let origin = ecad_model::Point::default();
                decal.pieces = pieces(file, drawing, origin, &mut layout.notes);
                let own = texts::owned(file, drawing.index(72), origin);
                decal.texts.extend(own);
            }
            library.decals.push((name, decal));
        }
        for row in file.rows(table::TYPES) {
            let named = (0..DECALS_OF_TYPE).map_while(|slot| {
                let decal = row.index(52 + 8 * slot)?;
                library.decals.get(decal).map(|(name, _)| name.clone())
            });
            let kind = PartType {
                decals: named.collect(),
                pins: pin_names(file, row),
                ..PartType::default()
            };
            library.types.push((row.text(0, 36), kind));
        }
        library
    }

    pub fn type_name(&self, index: Option<usize>) -> Option<&str> {
        Some(self.types.get(index?)?.0.as_str())
    }

    /// The name and the pad stack of a via.
    pub fn via(&self, index: usize) -> Option<(&str, &Stack)> {
        let (name, decal) = self.decals.get(index)?;
        let stack = decal.stacks.get(&0).or_else(|| decal.stacks.get(&1))?;
        Some((name, stack))
    }

    /// The name of a pin by its number in the decal, from 1.
    pub fn pin(&self, kind: Option<usize>, alternate: usize, number: usize) -> Option<&str> {
        let (_, kind) = self.types.get(kind?)?;
        let decal = kind.decals.get(alternate).or_else(|| kind.decals.first())?;
        let (_, decal) = self.decals.iter().find(|(name, _)| name == decal)?;
        let at = number.checked_sub(1)?;
        let named = kind
            .pins
            .get(at)
            .filter(|_| kind.pins.len() == decal.terminals.len());
        let own = || decal.terminals.get(at).map(|t| t.name.as_str());
        named.map(String::as_str).or_else(own)
    }

    /// Hands the decals and part types over to the board.
    pub fn finish(self, layout: &mut Layout) {
        layout.decals.extend(self.decals);
        layout.types.extend(self.types);
    }
}

/// The pins of a decal. One without a name has its number.
fn terminals(file: &Sections<'_>, decal: Row<'_>) -> Vec<Terminal> {
    let run = file.run(table::TERMINALS, decal.index(68), decal.index(72));
    let rows = run.map(|i| file.row(table::TERMINALS, i));
    rows.enumerate()
        .map(|(at, row)| {
            let name = row.text(20, 16);
            Terminal {
                at: row.point(0),
                name: if name.is_empty() {
                    (at + 1).to_string()
                } else {
                    name
                },
            }
        })
        .collect()
}

/// The names that a part type gives to the pins.
fn pin_names(file: &Sections<'_>, kind: Row<'_>) -> Vec<String> {
    file.run(table::PIN_NAMES, kind.index(192), kind.index(44))
        .map(|i| file.row(table::PIN_NAMES, i).text(0, 16))
        .collect()
}

/// The pad stacks of a decal by the number of the terminal.
fn stacks(file: &Sections<'_>, decal: Row<'_>) -> BTreeMap<usize, Stack> {
    let run = file.run(table::TERMINAL_STACKS, decal.index(44), decal.index(88));
    let rows = run.map(|i| file.row(table::TERMINAL_STACKS, i));
    rows.filter_map(|row| Some((row.index(0)?, stack(file, row.index(4)?)?)))
        .collect()
}

/// A pad stack: the land on the mounted side and the hole, then a row for each other level.
fn stack(file: &Sections<'_>, index: usize) -> Option<Stack> {
    let row = file.row(table::STACKS, index);
    if row.len() == 0 {
        return None;
    }
    // Later versions have a corner radius, which moves what follows.
    let corners = row.len() > 52;
    let shift = 4 * usize::from(corners);
    let codes = 24 + shift;
    let finger = Finger {
        rotation: row.angle(16 + shift),
        length: row.length(8).max(0),
        offset: row.length(12),
    };
    let corner = if corners { row.length(16) } else { 0 };
    let mounted = Land {
        level: MOUNTED,
        size: row.length(0).max(0),
        form: form(row.byte(codes + 1), finger, corner)?,
    };
    let first = row.index(20 + shift).unwrap_or(0);
    let last = first.saturating_add(usize::from(row.byte(codes + 2)));
    let others = (first..last.min(file.count(table::LANDS))).filter_map(|i| land(file, i));
    let span = [codes + 3, codes + 4].map(|at| i32::from(row.byte(at)));
    Some(Stack {
        lands: std::iter::once(mounted).chain(others).collect(),
        drill: hole(row, codes),
        span: (span.iter().all(|l| *l > 0)).then_some((span[0].min(span[1]), span[0].max(span[1]))),
    })
}

/// The hole, which can be a slot.
fn hole(row: Row<'_>, codes: usize) -> Option<Hole> {
    const NOT_PLATED: u32 = 2;
    const SLOT: u32 = 8;
    let diameter = row.length(4);
    let flags = row.word(codes + 8);
    let slot = Finger {
        length: row.length(codes + 16),
        rotation: row.angle(codes + 20),
        offset: row.length(codes + 24),
    };
    (diameter > 0).then_some(Hole {
        diameter,
        plated: flags & NOT_PLATED == 0,
        slot: (flags & SLOT != 0 && slot.length > diameter).then_some(slot),
    })
}

/// The land of one level.
fn land(file: &Sections<'_>, index: usize) -> Option<Land> {
    let row = file.row(table::LANDS, index);
    let codes = row.len().checked_sub(4)?;
    let corners = codes > 16;
    let shift = 4 * usize::from(corners);
    let finger = Finger {
        rotation: row.angle(12 + shift),
        length: row.length(4).max(0),
        offset: row.length(8),
    };
    let corner = if corners { row.length(12) } else { 0 };
    Some(Land {
        level: match row.byte(codes) {
            0xFE => MOUNTED,
            0xFF => INNER,
            level => i32::from(level),
        },
        size: row.length(0).max(0),
        form: form(row.byte(codes + 1), finger, corner)?,
    })
}

/// The shape of a land. Thermal reliefs (6 and 7) and the clearances of planes (8 and 9) are no lands.
fn form(code: u8, finger: Finger, corner: ecad_model::Coord) -> Option<Form> {
    Some(match code {
        0 => Form::Oval(finger),
        1 => Form::Rectangle(finger, corner),
        2 => Form::Round,
        3 => Form::Square(corner),
        4 => Form::Annular(finger.length),
        5 => Form::Odd,
        _ => return None,
    })
}
