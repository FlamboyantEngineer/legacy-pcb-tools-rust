//! What both files of the layout program say, in nanometres: the text form and the binary form fill the same tables,
//! and the board is built from them.

use std::collections::BTreeMap;

use ecad_model::geometry::{Contour, Dash, HAlign, TextMetrics, TextStyle, VAlign};
use ecad_model::{Coord, Point};

use crate::notes::Notes;

/// The pad stack level of the side that a part is mounted on, and of the top for a via.
pub(super) const MOUNTED: i32 = -2;
/// The pad stack level of every inner layer.
pub(super) const INNER: i32 = -1;
/// The pad stack level of the side across from the part.
pub(super) const OPPOSITE: i32 = 0;

/// The capitals of the drawn font as a share of the height of a text. A text is as high as its box in the dimensions
/// that the program draws, which end at the base line.
const CAPITALS: f64 = 0.75;
/// The width of a drawn letter as a share of the height of a text, from the width of the same boxes.
const LETTER_WIDTH: f64 = 0.48;
/// The capitals of an outline font as a share of the height, which is that of a whole line.
const CAPITALS_OF_FACE: f64 = 0.62;

/// A board file, before the numbers of its layers are resolved.
#[derive(Debug, Default)]
pub(super) struct Layout {
    /// The version, as the file writes it.
    pub version: String,
    /// The program that wrote the file.
    pub program: String,
    /// The number of copper layers.
    pub copper: i32,
    pub layers: Vec<LayerRow>,
    pub vias: BTreeMap<String, Stack>,
    pub decals: BTreeMap<String, Decal>,
    pub types: BTreeMap<String, PartType>,
    pub parts: Vec<Part>,
    pub nets: Vec<Net>,
    pub drawings: Vec<Drawing>,
    pub texts: Vec<Text>,
    pub pours: Vec<Pour>,
    pub jumpers: BTreeMap<String, JumperKind>,
    pub test_points: Vec<TestPoint>,
    /// The names of the net classes and their nets.
    pub classes: Vec<(String, Vec<String>)>,
    pub notes: Notes,
}

/// One row of the layer table.
#[derive(Debug, Clone, Default)]
pub(super) struct LayerRow {
    pub number: i32,
    pub name: String,
    pub kind: LayerKind,
    /// The copper layer that this layer is the silkscreen, mask, paste or assembly of.
    pub of: Option<i32>,
    /// Whether it is a plane that is drawn as a negative. `None` when the file is not read for it.
    pub plane: Option<bool>,
    pub copper: Coord,
    /// The thickness of the material below a copper layer.
    pub material: Coord,
    pub constant: Option<f64>,
}

/// What a layer is used for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum LayerKind {
    #[default]
    Unassigned,
    Copper,
    Mask,
    Paste,
    Silkscreen,
    Assembly,
    Drill,
    Document,
}

/// A line, a closed outline or a circle.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Path {
    pub contour: Contour,
    pub closed: bool,
}

/// What a drawn piece is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PieceKind {
    Line,
    BoardCut,
    /// An area of copper.
    Copper,
    /// A line of copper.
    CopperLine,
    CopperCut,
    Keepout,
    GroupStart,
    GroupEnd,
}

/// What a keep-out keeps out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Restrictions {
    pub parts: bool,
    pub height: bool,
    pub tracks: bool,
    pub pours: bool,
    pub vias: bool,
    pub other: bool,
}

impl Restrictions {
    /// What a keep-out that names nothing keeps out.
    pub const ALL: Self = Self {
        parts: true,
        height: false,
        tracks: true,
        pours: true,
        vias: true,
        other: false,
    };
}

/// One piece of a drawing or a decal.
#[derive(Debug, Clone)]
pub(super) struct Piece {
    pub kind: PieceKind,
    pub path: Path,
    pub width: Coord,
    pub level: i32,
    pub dash: Dash,
    pub restrictions: Restrictions,
    /// The terminal of the decal that the copper belongs to, from 0.
    pub terminal: Option<usize>,
}

/// What a drawing is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DrawingKind {
    Lines,
    Board,
    Copper,
    PourCut,
    Keepout,
}

/// A drawing of the board: pieces that belong together, in board coordinates.
#[derive(Debug, Clone)]
pub(super) struct Drawing {
    pub name: String,
    pub kind: DrawingKind,
    pub pieces: Vec<Piece>,
    pub net: Option<String>,
}

/// A text, in the coordinates of its board or decal.
#[derive(Debug, Clone, Default)]
pub(super) struct Text {
    pub at: Point,
    pub rotation: f64,
    pub level: i32,
    pub height: Coord,
    pub pen: Coord,
    pub mirrored: bool,
    pub h_align: HAlign,
    pub v_align: VAlign,
    pub font: Font,
    pub content: String,
}

/// The typeface of a text.
#[derive(Debug, Clone, Default)]
pub(super) struct Font {
    /// The outline font. `None` is the stroke font.
    pub face: Option<String>,
    pub bold: bool,
    pub italic: bool,
}

/// Where the reference, the part type or an attribute of a part is shown.
#[derive(Debug, Clone, Default)]
pub(super) struct Label {
    /// The text is the name of the attribute.
    pub text: Text,
    /// Whether the value is shown.
    pub value: bool,
    /// Whether the name is shown before the value.
    pub name: bool,
    /// Whether the text is turned to stay readable.
    pub upright: bool,
}

/// A pad or via at each level.
#[derive(Debug, Clone, Default)]
pub(super) struct Stack {
    pub lands: Vec<Land>,
    pub drill: Option<Hole>,
    /// The first and last copper layer of a via that does not go through the board.
    pub span: Option<(i32, i32)>,
}

/// The hole of a pad stack.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Hole {
    pub diameter: Coord,
    pub plated: bool,
    pub slot: Option<Finger>,
}

/// A long pad or slot, turned and moved along its own axis.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Finger {
    pub rotation: f64,
    pub length: Coord,
    pub offset: Coord,
}

/// The copper of a pad stack at one level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Land {
    pub level: i32,
    /// The diameter, the side or the width.
    pub size: Coord,
    pub form: Form,
}

/// The shape of a land.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Form {
    Round,
    /// The corner radius, or below zero the chamfer.
    Square(Coord),
    /// The inner diameter.
    Annular(Coord),
    Oval(Finger),
    /// The finger and its corner radius, or below zero the chamfer.
    Rectangle(Finger, Coord),
    /// A marker, drawn round.
    Odd,
}

/// A pin of a decal.
#[derive(Debug, Clone, Default)]
pub(super) struct Terminal {
    pub at: Point,
    pub name: String,
}

/// A footprint.
#[derive(Debug, Clone, Default)]
pub(super) struct Decal {
    pub pieces: Vec<Piece>,
    pub terminals: Vec<Terminal>,
    /// Pad stacks by the number of the terminal, from 1. Number 0 is that of every other terminal.
    pub stacks: BTreeMap<usize, Stack>,
    pub texts: Vec<Text>,
    pub labels: Vec<Label>,
    pub attributes: BTreeMap<String, String>,
}

/// A part of the library: its decals and the names of its pins.
#[derive(Debug, Clone, Default)]
pub(super) struct PartType {
    pub decals: Vec<String>,
    /// The names of the pins in the order of the terminals, when the decal's own numbers do not count.
    pub pins: Vec<String>,
    /// What the pins do, by their names.
    pub functions: BTreeMap<String, String>,
    pub attributes: BTreeMap<String, String>,
}

/// A part on the board.
#[derive(Debug, Clone, Default)]
pub(super) struct Part {
    pub name: String,
    pub kind: String,
    /// The decal, when the file names it and not only its number.
    pub decal: Option<String>,
    /// Which decal of the part type.
    pub alternate: usize,
    /// Where the part is. A netlist has no places.
    pub at: Option<Point>,
    pub rotation: f64,
    pub bottom: bool,
    pub labels: Vec<Label>,
    pub attributes: BTreeMap<String, String>,
    /// The instance of a reused circuit that the part is in.
    pub reuse: Option<String>,
}

/// A net with its pins and copper.
#[derive(Debug, Clone, Default)]
pub(super) struct Net {
    pub name: String,
    /// The part and the pin of each connection.
    pub pins: Vec<(String, String)>,
    pub tracks: Vec<Segment>,
    pub vias: Vec<Via>,
    pub jumpers: Vec<Jumper>,
}

/// One piece of a track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Segment {
    pub layer: i32,
    pub width: Coord,
    pub start: Point,
    pub end: Point,
    /// The centre, and whether the arc runs counter-clockwise.
    pub arc: Option<(Point, bool)>,
}

/// A via at its place.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Via {
    pub at: Point,
    pub kind: String,
}

/// A wire bridge at its place.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Jumper {
    pub name: String,
    pub start: Point,
    pub end: Point,
}

/// The pads of a wire bridge.
#[derive(Debug, Clone, Default)]
pub(super) struct JumperKind {
    pub start: String,
    pub end: String,
    pub labels: Vec<Label>,
}

/// What an outline of a poured area is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PourKind {
    /// What the user drew.
    Outline,
    /// An area of copper that the program filled.
    Fill,
    /// A hole in a filled area.
    Void,
    /// The spokes of a pad or via.
    Thermal,
}

/// A poured area, in board coordinates.
#[derive(Debug, Clone)]
pub(super) struct Pour {
    pub name: String,
    pub kind: PourKind,
    /// The outline or filled area that this one belongs to.
    pub owner: Option<String>,
    pub net: Option<String>,
    pub grid: Coord,
    /// The lowest number is filled first.
    pub priority: Option<i32>,
    pub pieces: Vec<PourPiece>,
}

/// One loop or line of a poured area.
#[derive(Debug, Clone)]
pub(super) struct PourPiece {
    pub path: Path,
    /// Whether the loop is a hole in the loops before it.
    pub cut: bool,
    pub width: Coord,
    pub level: i32,
}

/// A place that a probe can touch.
#[derive(Debug, Clone)]
pub(super) struct TestPoint {
    pub at: Point,
    pub bottom: bool,
    pub net: Option<String>,
}

impl Text {
    /// The style of the text. `turned` says that the text is seen from the other side.
    pub fn style(&self, turned: bool) -> TextStyle {
        let of_height = |share: f64| (self.height as f64 * share).round() as Coord;
        let (height, width) = match self.font.face {
            Some(_) => (of_height(CAPITALS_OF_FACE), 0),
            None => (of_height(CAPITALS), of_height(LETTER_WIDTH)),
        };
        TextStyle {
            height,
            width,
            metrics: TextMetrics::Altium,
            thickness: self.pen,
            font: self.font.face.clone(),
            bold: self.font.bold,
            italic: self.font.italic,
            h_align: self.h_align,
            v_align: self.v_align,
            mirrored: self.mirrored != turned,
            ..TextStyle::default()
        }
    }
}
