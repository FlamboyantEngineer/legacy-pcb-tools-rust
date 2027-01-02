//! The layers of the file and what they are on the board.

use std::collections::{BTreeMap, BTreeSet};

use ecad_model::layer::DEFAULT_BOARD_THICKNESS;
use ecad_model::layer::{LayerInfo, StackEntry, StackMaterial};
use ecad_model::{Board, Coord, Diagnostic, Layer, Side};

use crate::notes::Notes;
use crate::pads::layout::model::{INNER, LayerKind, LayerRow, MOUNTED, OPPOSITE};

/// The most copper layers that a board can have. The program stops at 64.
const MOST_COPPER: i32 = 64;
/// What the numbers of the technical layers grow by when a board can have more than 30 copper layers.
const EXTENDED: i32 = 100;

/// One way to tell the place of a layer.
type Way<'a> = &'a dyn Fn(&LayerRow) -> Option<Layer>;

/// Finds the layers of the board by their numbers in the file.
#[derive(Debug, Default)]
pub(super) struct Layers {
    copper: i32,
    by_number: BTreeMap<i32, Layer>,
}

impl Layers {
    /// Sorts out the layer table. `copper` is the number of copper layers, or zero when the file does not say.
    pub fn new(rows: &[LayerRow], copper: i32) -> Self {
        let counted = rows.iter().filter(|r| r.kind == LayerKind::Copper);
        let counted = counted.map(|r| r.number).max().unwrap_or(0);
        let copper = if copper > 0 { copper } else { counted.max(2) };
        let copper = copper.clamp(1, MOST_COPPER);
        let mut layers = Self {
            copper,
            by_number: BTreeMap::new(),
        };
        for number in 1..=copper {
            layers.by_number.insert(number, layers.copper_layer(number));
        }
        layers.technical(rows);
        layers
    }

    pub fn copper_count(&self) -> i32 {
        self.copper
    }

    fn copper_layer(&self, number: i32) -> Layer {
        match number {
            1 => Layer::TOP_COPPER,
            n if n >= self.copper => Layer::BOTTOM_COPPER,
            n => Layer::Copper(u8::try_from(n - 1).unwrap_or(1)),
        }
    }

    /// Gives each layer with a use its place, the surest first: the layers that an outer copper layer names as its
    /// own, then those whose names say their side, then those with the usual number, then the drill layer. A place is
    /// given once.
    fn technical(&mut self, rows: &[LayerRow]) {
        let mut taken: BTreeSet<Layer> = BTreeSet::new();
        let side_of = |row: &LayerRow| match row.of {
            Some(1) => Some(Side::Top),
            Some(n) if n == self.copper => Some(Side::Bottom),
            _ => None,
        };
        let rows: Vec<&LayerRow> = rows.iter().filter(|r| r.number > self.copper).collect();
        let named = |row: &LayerRow| layer_of(kind_of(row), side_word(&row.name)?);
        let ways: [Way<'_>; 4] = [
            &|row| layer_of(kind_of(row), side_of(row)?),
            &named,
            &|row| {
                let usual = usual(row.number)?;
                let same = kind_of(row) == usual.0 || kind_of(row) == LayerKind::Unassigned;
                (same && row.name.is_empty()).then(|| layer_of(usual.0, usual.1))?
            },
            // The layer for the drill has no side that its name could say.
            &|row| (row.kind == LayerKind::Drill).then_some(Layer::Drill),
        ];
        let mut found = Vec::new();
        for way in ways {
            for row in &rows {
                if found.iter().any(|(n, _)| *n == row.number) {
                    continue;
                }
                if let Some(layer) = way(row)
                    && taken.insert(layer)
                {
                    found.push((row.number, layer));
                }
            }
        }
        for row in rows {
            let known = found.iter().find(|(n, _)| *n == row.number);
            let layer = known.map_or_else(|| mechanical(row.number), |(_, layer)| *layer);
            self.by_number.insert(row.number, layer);
        }
        for number in (self.copper + 1)..=(2 * EXTENDED + 50) {
            let Some((kind, side)) = usual(number) else {
                continue;
            };
            // Without a layer table, the numbers have their usual meaning.
            if let Some(layer) = layer_of(kind, side).filter(|l| !taken.contains(l))
                && !self.by_number.contains_key(&number)
            {
                self.by_number.insert(number, layer);
            }
        }
    }

    /// The layer of a level, as it is on the top side.
    pub fn of(&self, level: i32) -> Layer {
        if level == 0 {
            return Layer::User(0);
        }
        let known = self.by_number.get(&level).copied();
        known.unwrap_or_else(|| mechanical(level))
    }

    /// The copper layer of a level.
    pub fn copper(&self, level: i32) -> Option<Layer> {
        (1..=self.copper)
            .contains(&level)
            .then(|| self.copper_layer(level))
    }

    /// Every copper layer with its number, from the top.
    pub fn all_copper(&self) -> impl Iterator<Item = (i32, Layer)> + '_ {
        (1..=self.copper).map(|n| (n, self.copper_layer(n)))
    }

    /// The number of the copper layer that a part on the bottom has for a level of its decal.
    pub fn mirrored(&self, level: i32, bottom: bool) -> i32 {
        if bottom && (1..=self.copper).contains(&level) {
            self.copper + 1 - level
        } else {
            level
        }
    }

    /// The layer of a drawing or text of a part. Decals are drawn on the outer copper layers or on all layers to be
    /// printed with the silkscreen, so they are silkscreen here.
    pub fn of_part(&self, level: i32, bottom: bool) -> Layer {
        let side = |bottom: bool| if bottom { Side::Bottom } else { Side::Top };
        match self.mirrored(level, bottom) {
            0 => Layer::Silkscreen(side(bottom)),
            1 => Layer::Silkscreen(Side::Top),
            n if n == self.copper => Layer::Silkscreen(Side::Bottom),
            n => {
                let layer = self.of(n);
                if bottom && !layer.is_copper() {
                    layer.flipped()
                } else {
                    layer
                }
            }
        }
    }

    /// The layer of a label of a part. What a decal has on the outer copper layers is printed, but boards rarely print
    /// more than the reference, so the other labels are for the assembly.
    pub fn of_label(&self, level: i32, bottom: bool, reference: bool) -> Layer {
        let layer = self.of_part(level, bottom);
        let on_copper = level == 0 || level == 1 || level == self.copper;
        match layer {
            Layer::Silkscreen(side) if on_copper && !reference => Layer::Fabrication(side),
            layer => layer,
        }
    }

    /// The layers of a copper piece of a decal: a level, or the codes for the inner layers and the far side.
    pub fn copper_of_part(&self, level: i32, bottom: bool) -> Vec<Layer> {
        let (near, far) = if bottom {
            (Layer::BOTTOM_COPPER, Layer::TOP_COPPER)
        } else {
            (Layer::TOP_COPPER, Layer::BOTTOM_COPPER)
        };
        match level {
            -2 => (2..self.copper).map(|n| self.copper_layer(n)).collect(),
            -1 => vec![far],
            0 => vec![near],
            n => vec![self.of_level(n, bottom)],
        }
    }

    fn of_level(&self, level: i32, bottom: bool) -> Layer {
        let layer = self.of(self.mirrored(level, bottom));
        if bottom && !layer.is_copper() {
            layer.flipped()
        } else {
            layer
        }
    }

    /// The pad stack level that counts for a copper layer of a part or via, when the stack does not name the layer.
    /// `outer` are the first and the last layer.
    pub fn level_of(number: i32, outer: (i32, i32), bottom: bool) -> i32 {
        let (near, far) = if bottom { (outer.1, outer.0) } else { outer };
        if number == near {
            MOUNTED
        } else if number == far {
            OPPOSITE
        } else {
            INNER
        }
    }

    /// Writes the layer list, the planes and the stackup.
    pub fn describe(&self, rows: &[LayerRow], board: &mut Board, notes: &mut Notes) {
        let row = |number: i32| rows.iter().find(|r| r.number == number);
        for (number, layer) in &self.by_number {
            let source = row(*number);
            let name = source
                .filter(|r| !r.name.trim().is_empty())
                .map(|r| r.name.clone());
            if source.is_none() && !layer.is_copper() {
                continue;
            }
            if layer.is_copper() && source.is_some_and(|r| r.plane == Some(true)) {
                board.negative_planes.push(*layer);
            }
            let name = name.unwrap_or_else(|| format!("Layer {number}"));
            board.layers.push(LayerInfo::new(*layer, name));
        }
        board.layers.push(LayerInfo::new(self.of(0), "All layers"));
        if !board.negative_planes.is_empty() {
            notes.add(
                Diagnostic::warning(
                    "pads.pcb.plane",
                    "A plane layer that is drawn as a negative has no copper of its own in the file.",
                ),
                "",
            );
        }
        self.stackup(rows, board, notes);
    }

    /// Names the inner layers that can be planes whose copper is missing: the type of the layer is not read, and it
    /// has neither tracks nor filled copper.
    pub fn possible_planes(&self, rows: &[LayerRow], board: &Board, notes: &mut Notes) {
        // ASCII rows already identify their planes. On a binary board walk the
        // geometry just once, stopping as soon as every candidate has copper.
        let mut candidates: BTreeSet<_> = rows
            .iter()
            .filter(|r| r.plane.is_none() && (2..self.copper).contains(&r.number))
            .map(|r| self.copper_layer(r.number))
            .collect();
        if candidates.is_empty() {
            return;
        }
        let tracks = board.tracks.iter().map(|t| t.layer);
        let graphics = board.graphics.iter().map(|g| g.layer);
        let zones = board
            .zones
            .iter()
            .filter(|z| !z.fill.is_empty())
            .map(|z| z.layer);
        for layer in tracks.chain(graphics).chain(zones) {
            if candidates.remove(&layer) && candidates.is_empty() {
                return;
            }
        }
        let names: Vec<_> = candidates
            .into_iter()
            .map(|layer| board.layer_name(layer))
            .collect();
        let text = format!(
            "Planes are not read from a binary file. Copper can be missing on layers without tracks and filled \
                 areas: {}.",
            names.join(", ")
        );
        notes.add(Diagnostic::warning("pads.pcb.plane-unread", text), "");
    }

    fn stackup(&self, rows: &[LayerRow], board: &mut Board, notes: &mut Notes) {
        let row = |number: i32| rows.iter().find(|r| r.number == number);
        let mut stack = Vec::new();
        for (number, layer) in self.all_copper() {
            let Some(source) = row(number) else { continue };
            stack.push(entry(Some(layer), StackMaterial::Copper, source.copper));
            if number < self.copper {
                stack.push(StackEntry {
                    dielectric_constant: source.constant,
                    ..entry(None, StackMaterial::Dielectric, source.material)
                });
            }
        }
        let material = stack
            .iter()
            .filter(|e| e.material == StackMaterial::Dielectric);
        let material: Coord = material.map(|e| e.thickness).sum();
        if material == 0 {
            board.thickness = DEFAULT_BOARD_THICKNESS;
            notes.add(
                Diagnostic::info(
                    "pads.pcb.no-thickness",
                    "The file gives no thickness of the board, so it is 1.6 mm.",
                ),
                "",
            );
            return;
        }
        for entry in &mut stack {
            let name = entry.layer.and_then(|l| {
                let info = board.layers.iter().find(|i| i.layer == l)?;
                Some(info.name.clone())
            });
            entry.name = name.unwrap_or_default();
        }
        board.thickness = stack.iter().map(|e| e.thickness).sum();
        board.stackup = stack;
    }
}

fn entry(layer: Option<Layer>, material: StackMaterial, thickness: Coord) -> StackEntry {
    StackEntry {
        layer,
        material,
        thickness,
        ..StackEntry::default()
    }
}

/// A layer without a known use keeps its number.
fn mechanical(number: i32) -> Layer {
    Layer::Mechanical(u8::try_from(number).unwrap_or(u8::MAX))
}

fn layer_of(kind: LayerKind, side: Side) -> Option<Layer> {
    Some(match kind {
        LayerKind::Mask => Layer::SolderMask(side),
        LayerKind::Paste => Layer::SolderPaste(side),
        LayerKind::Silkscreen => Layer::Silkscreen(side),
        LayerKind::Assembly => Layer::Fabrication(side),
        LayerKind::Drill if side == Side::Top => Layer::Drill,
        LayerKind::Drill | LayerKind::Document | LayerKind::Copper | LayerKind::Unassigned => {
            return None;
        }
    })
}

/// The use of a layer: what the table says, or else what its name says.
fn kind_of(row: &LayerRow) -> LayerKind {
    if row.kind != LayerKind::Unassigned {
        return row.kind;
    }
    let name = row.name.to_ascii_lowercase();
    let uses = [
        ("paste", LayerKind::Paste),
        ("mask", LayerKind::Mask),
        ("silk", LayerKind::Silkscreen),
        ("assembly", LayerKind::Assembly),
    ];
    let found = uses.iter().find(|(word, _)| name.contains(word));
    found.map_or(LayerKind::Unassigned, |(_, kind)| *kind)
}

/// The side that the name of a layer says.
fn side_word(name: &str) -> Option<Side> {
    let name = name.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    match (
        has(&["top", "primary", "component side"]),
        has(&["bot", "secondary", "solder side"]),
    ) {
        (true, false) => Some(Side::Top),
        (false, true) => Some(Side::Bottom),
        _ => None,
    }
}

/// What the layers of a new board are.
fn usual(number: i32) -> Option<(LayerKind, Side)> {
    let number = if number > EXTENDED {
        number - EXTENDED
    } else {
        number
    };
    Some(match number {
        21 => (LayerKind::Mask, Side::Top),
        22 => (LayerKind::Paste, Side::Bottom),
        23 => (LayerKind::Paste, Side::Top),
        24 => (LayerKind::Drill, Side::Top),
        26 => (LayerKind::Silkscreen, Side::Top),
        27 => (LayerKind::Assembly, Side::Top),
        28 => (LayerKind::Mask, Side::Bottom),
        29 => (LayerKind::Silkscreen, Side::Bottom),
        30 => (LayerKind::Assembly, Side::Bottom),
        _ => return None,
    })
}
