//! Which layer of the model a class and a subclass are.
//!
//! The program has no layer for the legend. It prints the classes and subclasses that a film lists, and each design
//! chooses them, so the films say what is on the silkscreen.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ecad_model::Layer;
use ecad_model::board::KeepOut;
use ecad_model::layer::{LayerInfo, Side};

use super::blocks::{Database, LayerCode, kind};

pub(super) const BOARD_GEOMETRY: u8 = 0x01;
pub(super) const COMPONENT_VALUE: u8 = 0x02;
pub(super) const DRAWING_FORMAT: u8 = 0x04;
pub(super) const ETCH: u8 = 0x06;
const MANUFACTURING: u8 = 0x07;
pub(super) const PACKAGE_GEOMETRY: u8 = 0x09;
const PACKAGE_KEEPOUT: u8 = 0x0B;
pub(super) const DESIGNATOR: u8 = 0x0D;
const ROUTE_KEEPOUT: u8 = 0x0F;
const VIA_KEEPOUT: u8 = 0x13;
pub(super) const BOUNDARY: u8 = 0x15;

/// The board edge, and holes cut into the board.
pub(super) const OUTLINE: u8 = 0xEA;
pub(super) const CUTOUT: u8 = 0xE9;
/// The board edge as the class of the drawing formats and older designs name it.
pub(super) const DESIGN_OUTLINE: u8 = 0xFD;

const CLASS_NAMES: [&str; 23] = [
    "",
    "BOARD GEOMETRY",
    "COMPONENT VALUE",
    "DEVICE TYPE",
    "DRAWING FORMAT",
    "DRC ERROR",
    "ETCH",
    "MANUFACTURING",
    "ANALYSIS",
    "PACKAGE GEOMETRY",
    "PACKAGE KEEPIN",
    "PACKAGE KEEPOUT",
    "PIN",
    "REF DES",
    "ROUTE KEEPIN",
    "ROUTE KEEPOUT",
    "TOLERANCE",
    "USER PART NUMBER",
    "VIA CLASS",
    "VIA KEEPOUT",
    "ANTI ETCH",
    "BOUNDARY",
    "CONSTRAINT REGION",
];

/// The fixed subclasses of a class, from the highest number 0xFD down.
fn fixed_names(class: u8) -> &'static [&'static str] {
    match class {
        BOARD_GEOMETRY => &[
            "DESIGN_OUTLINE",
            "PLATING_BAR",
            "ASSEMBLY_NOTES",
            "TOOLING_CORNERS",
            "DIMENSION",
            "PLACE_GRID_TOP",
            "PLACE_GRID_BOTTOM",
            "TOP_ROOM",
            "BOTTOM_ROOM",
            "BOTH_ROOMS",
            "SWITCH_AREA_TOP",
            "SWITCH_AREA_BOTTOM",
            "SILKSCREEN_TOP",
            "SILKSCREEN_BOTTOM",
            "ASSEMBLY_DETAIL",
            "SOLDERMASK_TOP",
            "SOLDERMASK_BOTTOM",
            "OFF_GRID_AREA",
            "CONSTRAINT_AREA",
            "OUTLINE",
            "CUTOUT",
        ],
        DRAWING_FORMAT => &[
            "OUTLINE",
            "TITLE_BLOCK",
            "TITLE_DATA",
            "REVISION_BLOCK",
            "REVISION_DATA",
        ],
        MANUFACTURING => &[
            "PHOTOPLOT_OUTLINE",
            "NO_GLOSS_ALL",
            "NO_GLOSS_TOP",
            "NO_GLOSS_BOTTOM",
            "NO_GLOSS_INTERNAL",
            "NCDRILL_LEGEND",
            "NCDRILL_FIGURE",
            "PROBE_TOP",
            "PROBE_BOTTOM",
            "AUTOSILK_TOP",
            "AUTOSILK_BOTTOM",
            "NO_PROBE_TOP",
            "NO_PROBE_BOTTOM",
            "XSECTION_CHART",
        ],
        PACKAGE_GEOMETRY => &[
            "ASSEMBLY_TOP",
            "ASSEMBLY_BOTTOM",
            "PLACE_BOUND_TOP",
            "PLACE_BOUND_BOTTOM",
            "PIN_NUMBER",
            "PADSTACK_NAME",
            "SILKSCREEN_TOP",
            "SILKSCREEN_BOTTOM",
            "BODY_CENTER",
            "SOLDERMASK_TOP",
            "SOLDERMASK_BOTTOM",
            "DISPLAY_TOP",
            "DISPLAY_BOTTOM",
            "F0",
            "DFA_BOUND_TOP",
            "DFA_BOUND_BOTTOM",
            "PASTEMASK_TOP",
            "PASTEMASK_BOTTOM",
        ],
        // The texts of a part.
        COMPONENT_VALUE | 0x03 | DESIGNATOR | 0x10 | 0x11 => &[
            "ASSEMBLY_TOP",
            "ASSEMBLY_BOTTOM",
            "SILKSCREEN_TOP",
            "SILKSCREEN_BOTTOM",
            "DISPLAY_TOP",
            "DISPLAY_BOTTOM",
        ],
        0x0A | 0x0E | 0x16 => &["ALL"],
        PACKAGE_KEEPOUT | ROUTE_KEEPOUT | VIA_KEEPOUT => &["ALL", "TOP", "BOTTOM"],
        _ => &[],
    }
}

/// The layers of one drawing.
#[derive(Debug)]
pub(super) struct Layers {
    /// Names of the copper layers, the top one first.
    copper: Vec<String>,
    /// Names of the subclasses that the design added, by class.
    added: Vec<Vec<String>>,
    /// The copper layers without the lands that nothing connects to, from the top.
    connected_only: BTreeSet<usize>,
    silkscreen: HashMap<LayerCode, Side>,
    /// The classes and subclasses without a layer of the model, by their number.
    mechanical: BTreeMap<LayerCode, u8>,
    /// Other layers with something on them, with the name of the first subclass there.
    used: BTreeMap<Layer, String>,
}

impl Layers {
    pub fn new(db: &Database<'_>) -> Self {
        let added: Vec<_> = (0..CLASS_NAMES.len() as u8)
            .map(|class| db.subclasses(class))
            .collect();
        let mut copper = db.subclasses(ETCH);
        copper.truncate(usize::from(u8::MAX) - 1);
        if copper.is_empty() {
            copper = ["TOP", "BOTTOM"].map(str::to_owned).into();
        }
        let mut layers = Self {
            copper,
            added,
            connected_only: db.connected_only_layers(ETCH),
            silkscreen: HashMap::new(),
            mechanical: BTreeMap::new(),
            used: BTreeMap::new(),
        };
        let films = films(db);
        for side in [Side::Top, Side::Bottom] {
            for code in layers.printed(&films, side) {
                layers.silkscreen.entry(code).or_insert(side);
            }
        }
        layers
    }

    /// The classes and subclasses that are printed on one side: those of its silkscreen film, or the usual ones when
    /// the design has no such film.
    fn printed(&self, films: &[BTreeSet<LayerCode>], side: Side) -> BTreeSet<LayerCode> {
        let prints = |film: &BTreeSet<LayerCode>, side| {
            let (package, automatic) = silkscreen_codes(side);
            film.contains(&package) || film.contains(&automatic)
        };
        let has_both =
            |film: &BTreeSet<LayerCode>| prints(film, side) && prints(film, side.flipped());
        // A drawing for the assembly may show the silkscreen too. The film itself has the fewest layers.
        let found = films.iter().filter(|film| prints(film, side));
        let film = found.min_by_key(|film| (has_both(film), film.len()));
        let mut codes = film.cloned().unwrap_or_else(|| usual_silkscreen(side));
        // One film for both sides says by the names which side is which. The top has what names none.
        if film.is_some_and(has_both) {
            codes.retain(|code| {
                let name = self.subclass_name(*code);
                match side {
                    Side::Top => !name.contains("BOT"),
                    Side::Bottom => name.contains("BOT"),
                }
            });
        }
        // The frame around the film and the board edge are not printed.
        codes.retain(|code| {
            let edge = [OUTLINE, CUTOUT, DESIGN_OUTLINE].contains(&code.subclass);
            code.class != DRAWING_FORMAT && !(code.class == BOARD_GEOMETRY && edge)
        });
        codes
    }

    pub fn copper_count(&self) -> u8 {
        // The names were cut to fit when they were read.
        self.copper.len() as u8
    }

    /// The copper layer of this number from the top. `None` for one that the board does not have.
    pub fn copper(&self, index: usize) -> Option<Layer> {
        let last = self.copper.len() - 1;
        match index {
            0 => Some(Layer::TOP_COPPER),
            _ if index == last => Some(Layer::BOTTOM_COPPER),
            _ if index < last => Some(Layer::Copper(index as u8)),
            _ => None,
        }
    }

    /// The copper layer that a subclass of the etch names, or of a class that shares its subclasses.
    pub fn copper_of(&self, code: LayerCode) -> Option<Layer> {
        self.copper(usize::from(code.subclass))
    }

    /// The layers that have only the lands with a connection.
    pub fn without_unused_lands(&self) -> BTreeSet<Layer> {
        let layers = self.connected_only.iter();
        layers.filter_map(|index| self.copper(*index)).collect()
    }

    /// The name of a copper layer.
    pub fn name(&self, layer: Layer) -> String {
        let place = (0..self.copper.len()).find(|i| self.copper(*i) == Some(layer));
        place
            .and_then(|i| self.copper.get(i))
            .cloned()
            .unwrap_or_default()
    }

    /// The layer that artwork of this class and subclass is on. `None` when there are too many of them.
    pub fn artwork(&mut self, code: LayerCode) -> Option<Layer> {
        if code.class == ETCH
            && let Some(layer) = self.copper_of(code)
        {
            return Some(layer);
        }
        let side = self.silkscreen.get(&code);
        let known = side
            .map(|side| Layer::Silkscreen(*side))
            .or_else(|| technical(code));
        let known = known.or_else(|| technical_by_name(&self.subclass_name(code)));
        let Some(layer) = known else {
            let next = u8::try_from(self.mechanical.len() + 1).ok();
            let number = match self.mechanical.get(&code) {
                Some(number) => *number,
                None => *self.mechanical.entry(code).or_insert(next?),
            };
            return Some(Layer::Mechanical(number));
        };
        let name = self.subclass_name(code);
        self.used.entry(layer).or_insert(name);
        Some(layer)
    }

    /// What a keep-out area of this class restricts, and where. `None` for the other classes.
    pub fn keepout(&self, code: LayerCode) -> Option<(Layer, KeepOut)> {
        let restricts = match code.class {
            ROUTE_KEEPOUT => KeepOut {
                tracks: true,
                vias: true,
                pours: true,
                ..KeepOut::NONE
            },
            VIA_KEEPOUT => KeepOut {
                vias: true,
                ..KeepOut::NONE
            },
            PACKAGE_KEEPOUT => KeepOut {
                footprints: true,
                ..KeepOut::NONE
            },
            _ => return None,
        };
        let layer = match code.subclass {
            0xFB => Layer::BOTTOM_COPPER,
            0xFC => Layer::TOP_COPPER,
            _ => self.copper_of(code).unwrap_or(Layer::KeepOut),
        };
        Some((layer, restricts))
    }

    /// The name of the subclass, as the program shows it.
    fn subclass_name(&self, code: LayerCode) -> String {
        let added = self.added.get(usize::from(code.class));
        if let Some(name) = added.and_then(|names| names.get(usize::from(code.subclass))) {
            return name.clone();
        }
        let place = usize::from(0xFDu8.wrapping_sub(code.subclass));
        match fixed_names(code.class).get(place) {
            Some(name) => (*name).to_owned(),
            None => format!("{:02X}", code.subclass),
        }
    }

    /// Every layer with its name: copper, then the other ones in use.
    pub fn infos(&self) -> Vec<LayerInfo> {
        let copper = self.copper.iter().enumerate();
        let copper = copper.filter_map(|(i, name)| Some(LayerInfo::new(self.copper(i)?, name)));
        let used = self
            .used
            .iter()
            .map(|(layer, name)| LayerInfo::new(*layer, name));
        let mut mechanical: Vec<_> = self
            .mechanical
            .iter()
            .map(|(code, n)| (*n, *code))
            .collect();
        mechanical.sort_by_key(|(n, _)| *n);
        let mechanical = mechanical.into_iter().map(|(n, code)| {
            let class = CLASS_NAMES
                .get(usize::from(code.class))
                .filter(|name| !name.is_empty());
            let class =
                class.map_or_else(|| format!("{:02X}", code.class), |name| (*name).to_owned());
            LayerInfo::new(
                Layer::Mechanical(n),
                format!("{class}/{}", self.subclass_name(code)),
            )
        });
        copper.chain(used).chain(mechanical).collect()
    }
}

/// The layers that mean the same in every design.
fn technical(code: LayerCode) -> Option<Layer> {
    use Side::{Bottom, Top};
    Some(match (code.class, code.subclass) {
        (PACKAGE_GEOMETRY, 0xF4) | (BOARD_GEOMETRY, 0xEE) => Layer::SolderMask(Top),
        (PACKAGE_GEOMETRY, 0xF3) | (BOARD_GEOMETRY, 0xED) => Layer::SolderMask(Bottom),
        (PACKAGE_GEOMETRY, 0xED) => Layer::SolderPaste(Top),
        (PACKAGE_GEOMETRY, 0xEC) => Layer::SolderPaste(Bottom),
        (PACKAGE_GEOMETRY, 0xFB) => Layer::Courtyard(Top),
        (PACKAGE_GEOMETRY, 0xFA) => Layer::Courtyard(Bottom),
        (PACKAGE_GEOMETRY | DESIGNATOR | COMPONENT_VALUE, 0xFD) => Layer::Fabrication(Top),
        (PACKAGE_GEOMETRY | DESIGNATOR | COMPONENT_VALUE, 0xFC) => Layer::Fabrication(Bottom),
        _ => return None,
    })
}

/// The mask and paste layers that designs add under these names, which the board geometry lacks in older releases.
fn technical_by_name(name: &str) -> Option<Layer> {
    Some(match name {
        "SOLDERMASK_TOP" => Layer::SolderMask(Side::Top),
        "SOLDERMASK_BOTTOM" => Layer::SolderMask(Side::Bottom),
        "PASTEMASK_TOP" => Layer::SolderPaste(Side::Top),
        "PASTEMASK_BOTTOM" => Layer::SolderPaste(Side::Bottom),
        _ => return None,
    })
}

/// The silkscreen of the packages on a side, and what the program makes of all of it.
fn silkscreen_codes(side: Side) -> (LayerCode, LayerCode) {
    let [package, automatic] = match side {
        Side::Top => [0xF7, 0xF4],
        Side::Bottom => [0xF6, 0xF3],
    };
    let package = LayerCode::new(PACKAGE_GEOMETRY, package);
    (package, LayerCode::new(MANUFACTURING, automatic))
}

fn usual_silkscreen(side: Side) -> BTreeSet<LayerCode> {
    let [board, designator] = match side {
        Side::Top => [0xF1, 0xFB],
        Side::Bottom => [0xF0, 0xFA],
    };
    let board = LayerCode::new(BOARD_GEOMETRY, board);
    let designator = LayerCode::new(DESIGNATOR, designator);
    [silkscreen_codes(side).0, board, designator].into()
}

/// The classes and subclasses of every film without copper.
fn films(db: &Database<'_>) -> Vec<BTreeSet<LayerCode>> {
    let films = db.blocks().filter(|b| b.kind == kind::FILM_LAYERS);
    let layers = films.map(|film| {
        let nodes = db.chain(film.word(3), film.key());
        nodes.map(|node| node.layer()).collect::<BTreeSet<_>>()
    });
    layers
        .filter(|film| !film.iter().any(|code| code.class == ETCH))
        .collect()
}
