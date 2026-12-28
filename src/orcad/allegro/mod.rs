//! Boards and package symbols of Allegro and OrCAD PCB Editor.
//!
//! A drawing is one flat list of blocks that point at each other. [`blocks`] finds them, and the other modules turn
//! each kind into its part of the model. What a block belongs to is read from the block itself, not from the lists of
//! the header: those leave out some items, such as the outline of some boards.

mod artwork;
mod blocks;
mod copper;
mod layers;
mod nets;
mod padstack;
mod parts;
mod paths;
mod stackup;
mod symbol;
mod unused;

use std::collections::HashMap;

use ecad_model::board::{NetId, NetInterner};
use ecad_model::{Board, Coord, Design, Diagnostic, Point, SourceFormat};

use crate::Error;
use crate::notes::Notes;
pub(crate) use blocks::is_drawing;
use blocks::{Block, Database, kind};
use layers::Layers;
use padstack::Padstack;

/// The role of a drawing that is a package symbol.
const PACKAGE_SYMBOL: u32 = 2;

/// Reads the file.
pub(crate) fn read(file_name: &str, bytes: &[u8]) -> Result<Design, Error> {
    let db = Database::read(bytes)?;
    let release = db.release;
    let mut reader = Reader::new(db);
    let is_symbol = reader.is_symbol;
    if is_symbol {
        reader.read_symbol(file_name);
    } else {
        reader.read_board();
    }
    let (board, notes) = reader.finish();
    let mut design = Design::new(SourceFormat::OrCad, file_name);
    design.source.generator = Some("Allegro PCB Editor".to_owned());
    design.source.version = Some(format!("{}.{}", release / 10, release % 10));
    design.diagnostics = notes.finish();
    if is_symbol {
        design.footprints.push(board);
    } else {
        design.board = Some(board);
    }
    Ok(design)
}

/// What an item belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    /// The board itself.
    Board,
    /// A placed part, by its index.
    Part(usize),
    /// A pad, and with it the part of this index.
    Pad(Option<usize>),
    /// The definition of a footprint, which is not on the board. Its placements have copies of their own.
    Definition,
}

impl Owner {
    fn part(self) -> Option<usize> {
        match self {
            Owner::Part(part) => Some(part),
            Owner::Pad(part) => part,
            Owner::Board | Owner::Definition => None,
        }
    }
}

/// Builds the board from the blocks.
struct Reader<'a> {
    db: Database<'a>,
    board: Board,
    /// Whether the drawing is a package symbol.
    is_symbol: bool,
    layers: Layers,
    notes: Notes,
    /// Placed parts by the key of their block.
    parts: HashMap<u32, usize>,
    nets: NetInterner,
    padstacks: HashMap<u32, Padstack>,
}

impl<'a> Reader<'a> {
    fn new(db: Database<'a>) -> Self {
        let layers = Layers::new(&db);
        let board = Board::new(layers.copper_count());
        Self {
            is_symbol: db.role == PACKAGE_SYMBOL,
            nets: NetInterner::new(&board),
            db,
            board,
            layers,
            notes: Notes::default(),
            parts: HashMap::new(),
            padstacks: HashMap::new(),
        }
    }

    fn read_board(&mut self) {
        self.read_nets();
        self.read_parts();
        self.read_pads();
        self.read_copper();
        self.remove_unused_lands();
        self.read_artwork();
        self.read_outline();
        self.read_stackup();
        self.board.update_lengths();
    }

    fn finish(mut self) -> (Board, Notes) {
        if self.db.unread > 0 {
            let text = format!("The last {} bytes could not be read.", self.db.unread);
            let note = Diagnostic::error(self.code("unread-end"), text);
            self.notes.add(note, "");
        }
        if self.db.exhausted() {
            let text = "The items of the file point at each other in circles. Some are left out.";
            let note = Diagnostic::error(self.code("circular-items"), text);
            self.notes.add(note, "");
        }
        self.board.layers = self.layers.infos();
        (self.board, self.notes)
    }

    fn warn(&mut self, name: &str, message: &str, item: impl Into<String>) {
        let note = Diagnostic::warning(self.code(name), message);
        self.notes.add(note, item);
    }

    /// The code of a note about this drawing.
    fn code(&self, name: &str) -> String {
        let part = if self.is_symbol { "lib" } else { "pcb" };
        format!("allegro.{part}.{name}")
    }

    /// Every block of one kind.
    fn blocks_of(&self, kind: u8) -> Vec<Block<'a>> {
        self.db.blocks().filter(|b| b.kind == kind).collect()
    }

    /// What the item is part of whose block names this one as its parent.
    fn owner(&self, parent: u32) -> Owner {
        let part = |key: u32| self.parts.get(&key).copied();
        let drawing = self.drawing();
        let Some(block) = self.db.get(parent) else {
            return drawing;
        };
        match block.kind {
            kind::FOOTPRINT_USE => part(parent).map_or(drawing, Owner::Part),
            kind::FOOTPRINT => Owner::Definition,
            kind::PAD => Owner::Pad(part(block.word(6 + self.db.wide()))),
            kind::DRAWING_PIN => Owner::Pad(drawing.part()),
            _ => drawing,
        }
    }

    /// What an item belongs to that names no parent. All of a package symbol is one part.
    fn drawing(&self) -> Owner {
        if self.is_symbol {
            Owner::Part(0)
        } else {
            Owner::Board
        }
    }

    fn net_of(&self, assignment: u32) -> Option<NetId> {
        self.net_named_by(self.db.get_kind(assignment, kind::ASSIGNMENT)?.word(3))
    }

    fn net_named_by(&self, net: u32) -> Option<NetId> {
        let net = self.db.get_kind(net, kind::NET)?;
        self.nets.get(self.db.string(net.word(3))?.trim())
    }
}

impl Database<'_> {
    /// A length of the file in nanometres.
    fn length(&self, units: i32) -> Coord {
        (f64::from(units) * self.scale).round() as Coord
    }

    /// The point in words `n` and `n + 1`.
    fn point(&self, block: &Block<'_>, n: usize) -> Point {
        Point::new(self.length(block.int(n)), self.length(block.int(n + 1)))
    }
}

/// Degrees from thousandths of a degree, in `[0, 360)`.
fn degrees(thousandths: i32) -> f64 {
    normalized(f64::from(thousandths) / 1000.0)
}

fn normalized(degrees: f64) -> f64 {
    // An angle just below 0 would round up to 360.
    let turned = degrees.rem_euclid(360.0);
    if turned >= 360.0 { 0.0 } else { turned }
}
