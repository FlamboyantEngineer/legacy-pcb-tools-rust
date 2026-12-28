//! What a schematic of PADS Logic holds, in the terms of PADS and the same for its text and its binary file.
//!
//! Lengths are nanometres, Y up. Everything that belongs to a symbol or a part is relative to its origin, before the
//! part is turned.

use ecad_model::geometry::{Coord, Dash, NM_PER_MIL, Point};

/// The largest coordinate that is kept, 10 metres. Sums of a few of them stay far from overflow.
const LIMIT: f64 = 1e10;

/// Nanometres of a length in mils. A number that no sheet can hold is cut to the limit.
pub(super) fn mils(value: f64) -> Coord {
    if value.is_finite() {
        (value * NM_PER_MIL).round().clamp(-LIMIT, LIMIT) as Coord
    } else {
        0
    }
}

/// A design: its settings, title fields and sheets.
#[derive(Debug, Clone, Default)]
pub(super) struct Schematic {
    /// The program that wrote the file.
    pub generator: String,
    /// The version of the file format.
    pub version: String,
    pub settings: Settings,
    /// Title fields such as `Title` with their values, for all sheets.
    pub fields: Vec<(String, String)>,
    pub sheets: Vec<Sheet>,
    /// Pictures and other objects that the file embeds.
    pub objects: Vec<EmbeddedObject>,
}

/// Settings of the whole design.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Settings {
    /// Name of the paper size, such as `B` or `A3`.
    pub paper: String,
    /// The file name that the program noted.
    pub job: String,
    pub bus_width: Coord,
    pub dot_size: Coord,
    /// Height of a net name that says none itself.
    pub net_name_height: Coord,
    /// The typeface behind the name `Default Font`; none is the stroke font.
    pub default_font: Option<Font>,
}

/// One sheet.
#[derive(Debug, Clone, Default)]
pub(super) struct Sheet {
    pub number: i64,
    pub name: String,
    /// Number of the sheet above it, when it is a sheet of a hierarchy.
    pub parent: Option<i64>,
    pub texts: Vec<TextItem>,
    pub drawings: Vec<Drawing>,
    pub decals: Vec<Decal>,
    pub part_types: Vec<PartType>,
    pub parts: Vec<Part>,
    pub buses: Vec<Bus>,
    pub references: Vec<Reference>,
    /// Tie dots with their names in the file, such as `@@@D0`.
    pub dots: Vec<(String, Point)>,
    pub signals: Vec<Signal>,
    pub net_names: Vec<NetName>,
}

/// A typeface with its style.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Font {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
}

/// Which font a text has.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) enum FontChoice {
    /// The stroke font of the program.
    Stroke,
    /// The default font of the design. Files before version 2005 have none, so that it is the stroke font.
    #[default]
    Default,
    /// A font of its own.
    Named(Font),
}

/// Place and look of a text, without its content.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct TextPlace {
    pub at: Point,
    /// Whether the text runs upwards.
    pub upright: bool,
    /// Bits: 1 right, 2 top, 4 centre, 8 middle. Bits 1 and 2 change places in a text that runs upwards.
    pub justification: u8,
    pub height: Coord,
    pub width: Coord,
    pub font: FontChoice,
}

/// A text on a sheet, in a drawing or in a symbol.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct TextItem {
    pub place: TextPlace,
    pub text: String,
    /// The text is the name of a title field and stands for its value.
    pub field: bool,
}

/// The form of a piece of a drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum PieceKind {
    #[default]
    Open,
    Closed,
    /// Two opposite points of the circle.
    Circle,
    Filled,
}

/// A corner. With an arc, the piece goes to the next corner along it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Corner {
    pub at: Point,
    pub arc: Option<Arc>,
}

/// An arc by the box around its whole circle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Arc {
    pub min: Point,
    pub max: Point,
    pub clockwise: bool,
}

/// A line, polygon or circle.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Piece {
    pub kind: PieceKind,
    pub width: Coord,
    pub dash: Dash,
    pub corners: Vec<Corner>,
}

/// A group of pieces and texts on a sheet, such as a border with its title block.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Drawing {
    pub name: String,
    pub at: Point,
    pub pieces: Vec<Piece>,
    pub texts: Vec<TextItem>,
}

/// Bits of [`Part::hidden`] and [`Decal::hidden`].
pub(super) mod hidden {
    /// The designator, on a connector with its pin number.
    pub const REFERENCE: u32 = 1;
    /// The name of the part type.
    pub const PART_TYPE: u32 = 2;
    /// The names of the pins.
    pub const PIN_NAMES: u32 = 8;
    /// The numbers of the pins.
    pub const PIN_NUMBERS: u32 = 16;
}

/// A CAE decal: the drawing of a gate, a pin, a supply or an off-page reference.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Decal {
    pub name: String,
    pub labels: Vec<Label>,
    pub pieces: Vec<Piece>,
    pub texts: Vec<TextItem>,
    pub terminals: Vec<Terminal>,
    pub number_look: PinText,
    pub name_look: PinText,
    pub hidden: u32,
}

/// The place of an attribute beside a symbol.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Label {
    pub place: TextPlace,
    /// `REF-DES`, `PART-TYPE`, the name of an attribute, or `*` for a free place.
    pub name: String,
    pub hidden: bool,
}

/// Where a pin of a decal connects and how it is drawn.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Terminal {
    pub at: Point,
    /// The pin decal is turned by 90 degrees.
    pub turned: bool,
    /// Bit 1 mirrors the pin decal left to right, bit 2 top to bottom, after it is turned.
    pub mirror: u8,
    /// Place of the pin number, relative to the terminal and in the frame of the pin decal.
    pub number: LabelSpot,
    /// Place of the pin name, in the same way.
    pub name: LabelSpot,
    pub pin_decal: String,
}

/// Size and font of pin numbers or names.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct PinText {
    pub height: Coord,
    pub width: Coord,
    pub font: FontChoice,
}

/// The place of a pin number or name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct LabelSpot {
    pub at: Point,
    pub upright: bool,
    pub justification: u8,
}

/// A part type: what connects gates and their pins to decals.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct PartType {
    pub name: String,
    pub family: String,
    /// Names of the PCB decals, in a library only.
    pub footprints: Vec<String>,
    pub attributes: Vec<(String, String)>,
    pub kind: PartKind,
    pub gates: Vec<Gate>,
    /// The decals of a connector, a supply or an off-page reference, by variant.
    pub variants: Vec<Variant>,
    /// Pins that the sheet does not show, with their nets.
    pub signal_pins: Vec<(String, String)>,
}

/// What a part type is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum PartKind {
    #[default]
    Part,
    /// Each pin is placed as a symbol of its own.
    Connector,
    Ground,
    Power,
    OffPage,
}

/// A gate with its alternate decals and its pins.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Gate {
    pub decals: Vec<String>,
    pub pins: Vec<GatePin>,
    pub swap: i64,
}

/// A pin of a gate.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct GatePin {
    pub number: String,
    pub swap: i64,
    /// The letter of its electrical type.
    pub kind: char,
    pub name: String,
}

/// One drawing of a connector pin, a supply or an off-page reference.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Variant {
    pub decal: String,
    pub kind: char,
}

/// A gate or a connector pin on a sheet.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Part {
    /// The designator as drawn, with the gate or the pin: `U1-A`, `J1-3`.
    pub reference: String,
    pub type_name: String,
    pub at: Point,
    pub rotation: f64,
    /// Bit 1 mirrors left to right, bit 2 top to bottom, after the part is turned.
    pub mirror: u8,
    pub labels: Vec<Label>,
    pub attributes: Vec<(String, String)>,
    pub number_look: PinText,
    pub name_look: PinText,
    /// Number places by pin, where they differ from the decal.
    pub numbers: Vec<(usize, LabelSpot)>,
    /// Which of the alternate decals is shown.
    pub alternate: usize,
    pub hidden: u32,
}

/// A bus.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Bus {
    /// Name in the file, such as `@@@B0`.
    pub id: String,
    pub net: String,
    pub corners: Vec<Point>,
}

/// What a [`Reference`] is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ReferenceKind {
    /// The end of a wire without a symbol.
    End,
    /// A wire that leaves a bus.
    BusEntry,
    /// A supply or off-page symbol: the part type and the variant.
    Symbol(String, usize),
}

/// An off-page reference, a supply symbol, a bus entry or a loose wire end.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Reference {
    /// Name in the file, such as `@@@O0`.
    pub id: String,
    pub net: String,
    pub kind: ReferenceKind,
    /// The bus of a bus entry.
    pub bus: Option<String>,
    pub at: Point,
    pub rotation: f64,
    pub mirror: u8,
}

/// A net on one sheet.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Signal {
    pub name: String,
    /// The nets of a bus.
    pub members: Vec<String>,
    pub wires: Vec<Wire>,
}

/// A connection with its two ends, such as `U1-A.3` or `@@@O0`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Wire {
    pub from: String,
    pub to: String,
    pub corners: Vec<Point>,
}

/// A net name that is drawn beside a pin, a reference or a bus.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct NetName {
    pub net: String,
    /// What the name stands beside: `U1-A.3`, `@@@O0` or `@@@B0`.
    pub owner: String,
    /// Relative to the owner, in sheet directions.
    pub place: TextPlace,
}

/// A picture or another document inside the schematic.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct EmbeddedObject {
    pub sheet: usize,
    pub min: Point,
    pub max: Point,
    pub mime: &'static str,
    pub data: Vec<u8>,
}

impl LabelSpot {
    /// The place with the size and the font of the pin numbers or names.
    pub(super) fn with_look(self, look: &PinText) -> TextPlace {
        TextPlace {
            at: self.at,
            upright: self.upright,
            justification: self.justification,
            height: look.height,
            width: look.width,
            font: look.font.clone(),
        }
    }
}

/// The part type that carries the drawings of supplies or off-page references, by its name.
pub(super) fn special_kind(name: &str) -> Option<PartKind> {
    match name {
        "$PWR_SYMS" => Some(PartKind::Power),
        "$GND_SYMS" => Some(PartKind::Ground),
        "$OSR_SYMS" => Some(PartKind::OffPage),
        _ => None,
    }
}

/// The dash style by its number in the file: 0 is the old dashed line, -1 to -5 are the styles since version 9.4.
pub(super) fn dash(style: i64) -> Dash {
    match style {
        0 | 254 | -2 => Dash::Dash,
        253 | -3 => Dash::Dot,
        252 | -4 => Dash::DashDot,
        251 | -5 => Dash::DashDotDot,
        _ => Dash::Solid,
    }
}
