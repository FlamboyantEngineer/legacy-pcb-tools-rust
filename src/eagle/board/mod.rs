//! Boards and footprints of EAGLE.

mod builder;
mod dimensions;
mod layers;
mod pads;
mod parts;
mod rules;
mod signals;
mod stackup;
mod texts;
mod turn;
mod values;

use std::collections::BTreeMap;

use ecad_model::board::Board;
use ecad_model::geometry::{Coord, Shape};
use ecad_model::outline::{DEFAULT_TOLERANCE, assemble};

use super::Node;
use crate::notes::Notes;
use builder::{Builder, Edge, Owner};
use layers::{Layers, copper_of_signals};
use rules::Rules;
use texts::{Drawing, Part, attributes};
use turn::Frame;

pub(super) use parts::variants;

/// The designator of the part of a footprint, which has none yet.
const NO_DESIGNATOR: &str = "REF**";

/// The board of a `.brd` file.
pub(super) fn board(file_name: &str, drawing: &Node, board: &Node, notes: &mut Notes) -> Board {
    let rules = Rules::new(board.child("designrules"));
    let used = copper_of_signals(board, &rules.setup);
    let layers = Layers::new(drawing, &rules.setup, used);
    let of_drawing = attributes(board.list("attributes"));
    let texts = Drawing {
        name: file_name
            .rsplit_once('.')
            .map_or(file_name, |(name, _)| name),
        attributes: &of_drawing,
        only_vector_font: only_vector_font(drawing),
    };
    let mut builder = Builder::new("pcb", layers, rules, texts, notes);
    let on_board = Owner::default();
    for item in board.list("plain") {
        match item.name.as_str() {
            "text" => builder.text(item, None, &on_board),
            "dimension" => builder.dimension(item, &on_board),
            _ => builder.draw(item, &on_board),
        }
    }
    let pads = builder.parts(board);
    builder.signals(board, &pads);
    outline(&mut builder);
    finish(builder)
}

/// The name of a file without folders and its extension.
fn stem(file_name: &str) -> &str {
    let name = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    name.rsplit_once('.').map_or(name, |(name, _)| name)
}

fn only_vector_font(drawing: &Node) -> bool {
    let mut settings = drawing.list("settings");
    settings.any(|s| s.attr("alwaysvectorfont") == Some("yes"))
}

/// Lines on the layer Dimension that are at least this wide are the path of a mill and not the edge itself.
const LEAST_SLOT: Coord = 400_000;

/// Joins the lines of the layer Dimension. Wide ones that are no part of the outline are milled slots.
fn outline(builder: &mut Builder<'_>) {
    let edges = std::mem::take(&mut builder.edges);
    let is_slot =
        |edge: &Edge| edge.width >= LEAST_SLOT && matches!(edge.shape, Shape::Line { .. });
    let shapes = |wanted: &dyn Fn(&Edge) -> bool| {
        let wanted = edges.iter().filter(|e| wanted(e));
        assemble(
            &wanted.map(|e| e.shape.clone()).collect::<Vec<_>>(),
            DEFAULT_TOLERANCE,
        )
    };
    let mut joined = shapes(&|_| true);
    if joined.open_segments > 0 {
        let narrow = shapes(&|e| !is_slot(e));
        if !narrow.outlines.is_empty() && narrow.open_segments < joined.open_segments {
            joined = narrow;
            edges
                .iter()
                .filter(|e| is_slot(e))
                .for_each(|e| builder.slot(e));
        }
    }
    if joined.open_segments > 0 {
        builder.warn(
            "outline-open",
            "Lines on the layer Dimension do not close and are no edge of the board.",
            format!("{} lines", joined.open_segments),
        );
    }
    if joined.outlines.is_empty() {
        builder.warn(
            "outline-missing",
            "The board has no closed outline on the layer Dimension.",
            "",
        );
    }
    builder.board.outlines = joined.outlines;
    builder.board.cutouts = joined.cutouts;
}

fn finish(builder: Builder<'_>) -> Board {
    let mut board = builder.board;
    stackup::stack_up(&mut board, &builder.layers, &builder.rules);
    board.copper_layer_count = u8::try_from(builder.layers.copper().len()).unwrap_or(2);
    board.layers = builder.layers.infos();
    board.update_lengths();
    board
}

/// The footprints of a library.
pub(super) fn footprints(
    file_name: &str,
    drawing: &Node,
    library: &Node,
    notes: &mut Notes,
) -> Vec<Board> {
    // The XML of a library does not have its name.
    let library_name = library.attr("name").unwrap_or_else(|| stem(file_name));
    let nothing = BTreeMap::new();
    let texts = Drawing {
        name: "",
        attributes: &nothing,
        only_vector_font: only_vector_font(drawing),
    };
    let packages = library.list("packages");
    let footprint = |package: &Node| {
        let layers = Layers::new(drawing, "", []);
        let mut builder = Builder::new("lib", layers, Rules::new(None), texts, notes);
        let name = package.attr("name").unwrap_or_default();
        let part = Part {
            name: NO_DESIGNATOR,
            value: name,
            attributes: &nothing,
        };
        let mut component = parts::component(&part, &Frame::default(), Some(package));
        name.clone_into(&mut component.footprint);
        component.library = Some(library_name.to_owned());
        builder.board.components.push(component);
        let owner = Owner {
            component: Some(0),
            ..Owner::default()
        };
        builder.package(package, &part, false, &owner);
        finish(builder)
    };
    packages.map(footprint).collect()
}
