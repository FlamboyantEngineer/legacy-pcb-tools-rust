//! The table of the layers.

use super::sections::Sections;
use super::table;
use crate::pads::layout::model::{LayerKind, LayerRow};

/// Where a copper layer has the numbers of its silkscreen, paste, mask and assembly layers.
const BELONGING: [usize; 4] = [36, 40, 44, 48];

/// The layers from number 1. The first record is no layer: things on it are on all layers.
pub(super) fn layers(file: &Sections<'_>) -> Vec<LayerRow> {
    let mut layers: Vec<LayerRow> = (1..file.count(table::LAYERS))
        .filter_map(|index| {
            let row = file.row(table::LAYERS, index);
            let constant = f64::from(row.float(60));
            Some(LayerRow {
                number: i32::try_from(index).ok()?,
                name: row.text(0, 32),
                kind: kind(file.before(table::LAYERS, index).word(0)),
                of: None,
                plane: false,
                copper: row.length(56).max(0),
                material: row.length(52).max(0),
                constant: (1.0..100.0).contains(&constant).then_some(constant),
            })
        })
        .collect();
    let outer = [1, file.copper];
    for copper in outer {
        let row = file.row(table::LAYERS, usize::try_from(copper).unwrap_or(0));
        let belonging = BELONGING.map(|at| row.int(at));
        for layer in &mut layers {
            if belonging.contains(&layer.number) {
                layer.of = layer.of.or(Some(copper));
            }
        }
    }
    layers
}

fn kind(code: u32) -> LayerKind {
    match code {
        0 => LayerKind::Unassigned,
        1 => LayerKind::Copper,
        2 => LayerKind::Drill,
        3 => LayerKind::Silkscreen,
        4 => LayerKind::Paste,
        5 => LayerKind::Mask,
        6 => LayerKind::Assembly,
        _ => LayerKind::Document,
    }
}
