//! Makes the board of the model from the tables of a file.

mod copper;
mod layers;
mod pads;
mod parts;
mod shapes;
mod texts;

use ecad_model::board::{NetId, NetInterner};
use ecad_model::geometry::Shape;
use ecad_model::outline::{DEFAULT_TOLERANCE, assemble};
use ecad_model::{Board, Design, Diagnostic, SourceFormat};

use super::model::{Decal, Layout, Part};
use crate::notes::Notes;
use layers::Layers;
use pads::Frame;
use parts::PinNets;

/// The board while it is made.
struct Builder {
    board: Board,
    nets: NetInterner,
    layers: Layers,
    notes: Notes,
}

impl Builder {
    fn new(layers: Layers, notes: Notes) -> Self {
        let board = Board::new(u8::try_from(layers.copper_count()).unwrap_or(2));
        Self {
            nets: NetInterner::new(&board),
            board,
            layers,
            notes,
        }
    }

    fn net(&mut self, name: &str) -> Option<NetId> {
        self.nets.intern(&mut self.board, name)
    }
}

/// Makes the design of a board file.
pub(super) fn board(file_name: &str, mut layout: Layout) -> Design {
    let layers = Layers::new(&layout.layers, layout.copper);
    let mut builder = Builder::new(layers, std::mem::take(&mut layout.notes));
    let (layers, board) = (&builder.layers, &mut builder.board);
    layers.describe(&layout.layers, board, &mut builder.notes);
    let pins = nets(&layout, &mut builder);
    if !layout.parts.is_empty() && layout.parts.iter().all(|p| p.at.is_none()) {
        builder.notes.add(
            Diagnostic::warning(
                "pads.pcb.netlist",
                "The file is a netlist: it says which parts are connected, but not where they are.",
            ),
            "",
        );
    }
    for part in &layout.parts {
        builder.part(part, &layout, &pins);
    }
    let mut edge: Vec<Shape> = Vec::new();
    for drawing in &layout.drawings {
        builder.drawing(drawing, &mut edge);
    }
    for net in &layout.nets {
        builder.routed(net, &layout);
    }
    builder.pours(&layout.pours);
    let (layers, board) = (&builder.layers, &builder.board);
    layers.possible_planes(&layout.layers, board, &mut builder.notes);
    for text in &layout.texts {
        builder.text(text);
    }
    for point in &layout.test_points {
        builder.test_point(point);
    }
    outline(&edge, &mut builder);
    builder.board.update_lengths();
    finish(file_name, &layout, builder)
}

fn finish(file_name: &str, layout: &Layout, builder: Builder) -> Design {
    let mut design = Design::new(SourceFormat::Pads, file_name);
    design.source.version = Some(layout.version.clone());
    design.source.generator = Some(layout.program.clone());
    design.diagnostics = builder.notes.finish();
    design.board = Some(builder.board);
    design
}

/// Makes a design of footprints, one board for each decal.
pub(super) fn library(file_name: &str, mut layout: Layout) -> Design {
    let notes = std::mem::take(&mut layout.notes);
    let mut builder = Builder::new(Layers::new(&layout.layers, 2), notes);
    let mut footprints = Vec::new();
    for (name, decal) in &layout.decals {
        builder.board = Board::new(2);
        builder.nets = NetInterner::new(&builder.board);
        builder.footprint(name, decal);
        footprints.push(std::mem::take(&mut builder.board));
    }
    let mut design = finish(file_name, &layout, builder);
    design.board = None;
    design.footprints = footprints;
    design
}

impl Builder {
    fn footprint(&mut self, name: &str, decal: &Decal) {
        let part = Part {
            kind: name.to_owned(),
            labels: decal.labels.clone(),
            ..Part::default()
        };
        let shown = texts::Shown {
            part: &part,
            decal: Some(decal),
            kind: None,
        };
        let component = self.component(&shown, name, Frame::default());
        self.decal(decal, None, Frame::default(), component, |_| None);
        self.labels(&shown, Frame::default(), component);
    }
}

/// Names the nets with their classes, and finds the net of each pin.
fn nets(layout: &Layout, builder: &mut Builder) -> PinNets {
    let mut pins = PinNets::new();
    for net in &layout.nets {
        let Some(id) = builder.net(&net.name) else {
            continue;
        };
        for pin in &net.pins {
            pins.insert(pin.clone(), id);
        }
    }
    for (class, members) in &layout.classes {
        for name in members {
            let id = builder.nets.get(name);
            if let Some(net) = id.and_then(|id| builder.board.nets.get_mut(id)) {
                net.class.get_or_insert_with(|| class.clone());
                net.classes.push(class.clone());
            }
        }
    }
    pins
}

fn outline(edge: &[Shape], builder: &mut Builder) {
    let found = assemble(edge, DEFAULT_TOLERANCE);
    if found.outlines.is_empty() {
        builder.notes.add(
            Diagnostic::warning(
                "pads.pcb.no-outline",
                "The file has no closed outline of the board.",
            ),
            "",
        );
    } else if found.open_segments > 0 {
        builder.notes.add(
            Diagnostic::warning(
                "pads.pcb.open-outline",
                "Lines of the outline of the board do not join.",
            ),
            format!("{} lines", found.open_segments),
        );
    }
    builder.board.outlines = found.outlines;
    builder.board.cutouts = found.cutouts;
}
