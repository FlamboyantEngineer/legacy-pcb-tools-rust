//! What the numbered layers of EAGLE are in the model.

use std::collections::{BTreeMap, BTreeSet};

use ecad_model::board::KeepOut;
use ecad_model::layer::{Layer, LayerInfo, Side};

use super::values;
use crate::eagle::tree::Node;

/// The layers of copper have the numbers up to this one.
const LAST_COPPER: u8 = 16;

/// What a drawing on a layer becomes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Place {
    /// Copper.
    Copper(Layer),
    /// A line of the board outline or of a cut-out.
    Edge,
    /// An area that is kept free of something on a layer.
    Restrict(Layer, KeepOut),
    /// A drawing.
    Drawing(Layer),
    /// An airwire, which the model finds itself.
    Airwire,
    /// A copper layer that the board does not have, or no layer at all.
    Missing,
}

/// The layers of a file.
#[derive(Debug, Default)]
pub(super) struct Layers {
    /// The numbers of the copper layers, from the top.
    copper: Vec<u8>,
    names: BTreeMap<u8, String>,
    /// The layers that something was drawn on.
    used: BTreeSet<u8>,
}

impl Layers {
    /// `setup` is the rule `layerSetup`, such as `(1*16)` or `(1+2*15+16)`. `more` are copper layers that the board has
    /// whatever the rule says.
    pub fn new(drawing: &Node, setup: &str, more: impl IntoIterator<Item = u8>) -> Self {
        let mut copper: BTreeSet<u8> = setup_layers(setup).into_iter().map(|(n, _)| n).collect();
        copper.extend(more);
        copper.extend([1, LAST_COPPER]);
        let names = drawing.list("layers").filter_map(|l| {
            let number = l.attr("number")?.parse().ok()?;
            Some((number, l.attr("name")?.to_owned()))
        });
        Self {
            copper: copper
                .into_iter()
                .filter(|n| (1..=LAST_COPPER).contains(n))
                .collect(),
            names: names.collect(),
            used: BTreeSet::new(),
        }
    }

    pub fn copper(&self) -> &[u8] {
        &self.copper
    }

    /// The copper layer with a number.
    pub fn copper_layer(&self, number: u8) -> Option<Layer> {
        let index = self.copper.iter().position(|n| *n == number)?;
        Some(if index + 1 == self.copper.len() {
            Layer::BOTTOM_COPPER
        } else {
            Layer::Copper(u8::try_from(index).ok()?)
        })
    }

    /// The outermost copper layers reached by a via. A single land cannot join two layers.
    pub fn span(&self, first: u8, last: u8) -> Option<[Layer; 2]> {
        let (first, last) = (first.min(last), first.max(last));
        let mut inside = self.copper.iter().filter(|n| (first..=last).contains(*n));
        let from = *inside.next()?;
        let to = *inside.next_back()?;
        Some([self.copper_layer(from)?, self.copper_layer(to)?])
    }

    /// What a drawing on the layer with this number is. A mirrored part has its layers on the other side.
    pub fn place(&mut self, number: u8, mirrored: bool) -> Place {
        let number = if mirrored { mirror(number) } else { number };
        let place = self.meaning(number);
        if !matches!(place, Place::Missing | Place::Airwire) {
            self.used.insert(number);
        }
        place
    }

    fn meaning(&self, number: u8) -> Place {
        let copper_area = KeepOut {
            tracks: true,
            pours: true,
            ..NOTHING
        };
        let side = if number % 2 == 1 {
            Side::Top
        } else {
            Side::Bottom
        };
        match number {
            0 => Place::Missing,
            1..=LAST_COPPER => self
                .copper_layer(number)
                .map_or(Place::Missing, Place::Copper),
            19 => Place::Airwire,
            20 => Place::Edge,
            21 | 22 | 25 | 26 => Place::Drawing(Layer::Silkscreen(side)),
            27 | 28 | 51 | 52 => Place::Drawing(Layer::Fabrication(side)),
            29 | 30 => Place::Drawing(Layer::SolderMask(side)),
            31 | 32 => Place::Drawing(Layer::SolderPaste(side)),
            35 | 36 => Place::Drawing(Layer::Adhesive(side)),
            39 | 40 => Place::Drawing(Layer::Courtyard(side)),
            41 => Place::Restrict(Layer::TOP_COPPER, copper_area),
            42 => Place::Restrict(Layer::BOTTOM_COPPER, copper_area),
            43 => Place::Restrict(
                Layer::KeepOut,
                KeepOut {
                    vias: true,
                    ..NOTHING
                },
            ),
            44 => Place::Drawing(Layer::Drill),
            _ => Place::Drawing(Layer::Mechanical(number)),
        }
    }

    /// The copper layers, and the others that something was drawn on, with their names in the file.
    pub fn infos(&self) -> Vec<LayerInfo> {
        let mut infos: Vec<LayerInfo> = Vec::new();
        let used = self.used.iter().filter(|n| **n > LAST_COPPER);
        for number in self.copper.iter().chain(used) {
            let layer = match self.meaning(*number) {
                Place::Copper(layer) | Place::Drawing(layer) => layer,
                Place::Edge => Layer::BoardOutline,
                // An area on these belongs to the layer that it restricts.
                Place::Restrict(..) | Place::Airwire | Place::Missing => continue,
            };
            if infos.iter().all(|i| i.layer != layer) {
                infos.push(LayerInfo::new(layer, self.name(*number)));
            }
        }
        infos
    }

    pub fn name(&self, number: u8) -> String {
        let name = self.names.get(&number).cloned();
        name.unwrap_or_else(|| format!("Layer {number}"))
    }
}

/// A keep-out that keeps nothing out, to set what it does.
const NOTHING: KeepOut = KeepOut {
    tracks: false,
    vias: false,
    pads: false,
    pours: false,
    footprints: false,
};

/// The layer on the other side: copper is counted from there, and the others of parts are pairs.
pub(super) fn mirror(number: u8) -> u8 {
    match number {
        1..=LAST_COPPER => LAST_COPPER + 1 - number,
        21..=42 | 51 | 52 if number % 2 == 1 => number + 1,
        21..=42 | 51 | 52 => number - 1,
        _ => number,
    }
}

/// The copper layers of the rule `layerSetup`, each with the sign after it: `*` for a core and `+` for a prepreg. Depths
/// of blind vias stand next to the brackets, as in `[2:1+((2*3)+(14*15))+16:15]`.
pub(super) fn setup_layers(setup: &str) -> Vec<(u8, Option<char>)> {
    let mut layers: Vec<(u8, Option<char>)> = Vec::new();
    let mut digits = String::new();
    let mut before = ' ';
    for c in setup.chars().chain([' ']) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        let number = std::mem::take(&mut digits).parse();
        if let Ok(number) = number
            && before != '['
            && c != ']'
        {
            layers.push((number, None));
        }
        before = c;
        if let ('*' | '+', Some((_, sign))) = (c, layers.last_mut()) {
            *sign = Some(c);
        }
    }
    layers
}

/// The layer numbers of a via in EAGLE, before mapping them to the board's active layers.
pub(super) fn extent(via: &Node) -> Option<[u8; 2]> {
    let (start, end) = via.attr("extent").unwrap_or("1-16").split_once('-')?;
    let active = |n: &u8| (1..=LAST_COPPER).contains(n);
    let layer = |s: &str| s.trim().parse().ok().filter(active);
    let (from, to) = (layer(start)?, layer(end)?);
    (from != to).then_some([from, to])
}

/// A via may be the only evidence of an inner layer in a file without a layer setup.
pub(super) fn copper_of_signals(board: &Node, setup: &str) -> BTreeSet<u8> {
    let infer = setup.trim().is_empty();
    let mut layers = BTreeSet::new();
    for item in board.list("signals").flat_map(|s| &s.children) {
        match item.name.as_str() {
            "wire" | "polygon" => {
                layers.insert(values::layer(item));
            }
            "via" if infer => {
                if let Some(numbers) = extent(item) {
                    layers.extend(numbers);
                }
            }
            _ => {}
        }
    }
    layers
}

#[cfg(test)]
mod tests {
    use super::{Layers, Node, Place, mirror, setup_layers};
    use ecad_model::layer::{Layer, Side};

    #[test]
    fn the_setup_lists_the_copper_layers() {
        // LG-EPCB-2.1
        let numbers = |setup| -> Vec<u8> { setup_layers(setup).iter().map(|l| l.0).collect() };
        assert_eq!(numbers("(1*16)"), [1, 16]);
        assert_eq!(numbers("(1+2*15+16)"), [1, 2, 15, 16]);
        assert_eq!(
            numbers("[2:1+((2*3)+(14*15))+16:15]"),
            [1, 2, 3, 14, 15, 16]
        );
        assert_eq!(setup_layers("(1+2*15+16)")[1], (2, Some('*')));
    }

    #[test]
    fn copper_is_counted_from_the_top() {
        // LG-EPCB-2.1
        let layers = Layers::new(&Node::default(), "(1+2*15+16)", []);
        assert_eq!(layers.copper_layer(1), Some(Layer::Copper(0)));
        assert_eq!(layers.copper_layer(15), Some(Layer::Copper(2)));
        assert_eq!(layers.copper_layer(16), Some(Layer::BOTTOM_COPPER));
        assert_eq!(layers.copper_layer(3), None);
        assert_eq!(
            layers.span(1, 3),
            Some([Layer::Copper(0), Layer::Copper(1)])
        );
    }

    #[test]
    fn a_mirrored_part_changes_sides() {
        // LG-EPCB-3.3
        assert_eq!(
            [1, 16, 2, 21, 52, 121].map(mirror),
            [16, 1, 15, 22, 51, 121]
        );
        let mut layers = Layers::new(&Node::default(), "(1*16)", []);
        let silk = Place::Drawing(Layer::Silkscreen(Side::Bottom));
        assert_eq!(layers.place(21, true), silk);
        assert_eq!(layers.place(1, true), Place::Copper(Layer::BOTTOM_COPPER));
    }
}
