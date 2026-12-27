//! The layers of copper with what is between them.

use ecad_model::board::Board;
use ecad_model::layer::{DEFAULT_BOARD_THICKNESS, StackEntry, StackMaterial};
use ecad_model::stackup::DielectricKind;

use super::layers::{Layers, setup_layers};
use super::rules::Rules;

/// Fills in the stack-up and the thickness from the design rules. They have a thickness for each of the 16 layers, and
/// one for what is below it.
pub(super) fn stack_up(board: &mut Board, layers: &Layers, rules: &Rules) {
    let setup = setup_layers(&rules.setup);
    let numbers = layers.copper();
    let mut entries = Vec::new();
    for (index, number) in numbers.iter().enumerate() {
        let at = usize::from(*number).saturating_sub(1);
        let (Some(copper), isolate) = (rules.copper.get(at), rules.isolate.get(at)) else {
            board.thickness = DEFAULT_BOARD_THICKNESS;
            return;
        };
        entries.push(StackEntry {
            layer: layers.copper_layer(*number),
            material: StackMaterial::Copper,
            thickness: *copper,
            name: layers.name(*number),
            ..StackEntry::default()
        });
        if index + 1 == numbers.len() {
            break;
        }
        let sign = setup.iter().find(|(n, _)| n == number).and_then(|s| s.1);
        entries.push(StackEntry {
            material: StackMaterial::Dielectric,
            thickness: isolate.copied().unwrap_or_default(),
            kind: match sign {
                Some('*') => Some(DielectricKind::Core),
                Some('+') => Some(DielectricKind::Prepreg),
                _ => None,
            },
            ..StackEntry::default()
        });
    }
    board.thickness = entries.iter().map(|e| e.thickness.max(0)).sum();
    board.stackup = entries;
}
