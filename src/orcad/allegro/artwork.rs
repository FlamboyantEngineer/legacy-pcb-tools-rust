//! Artwork, texts, keep-out areas and the board edge.

use std::collections::HashMap;

use ecad_model::board::{BoardText, Graphic, KeepOut, TextRole, Zone};
use ecad_model::geometry::{Contour, HAlign, Polygon, Shape, Stroke, Text, TextStyle, VAlign};
use ecad_model::outline::{DEFAULT_TOLERANCE, Outlines, assemble};
use ecad_model::{Coord, Layer};

use super::blocks::{Block, LayerCode, kind};
use super::layers::{
    BOARD_GEOMETRY, BOUNDARY, COMPONENT_VALUE, CUTOUT, DESIGN_OUTLINE, DESIGNATOR, DRAWING_FORMAT,
    ETCH, OUTLINE, PACKAGE_GEOMETRY,
};
use super::paths::{shapes, stroke, turned_rect};
use super::{Owner, Reader, degrees};

/// The grids that help with placing parts, two layers of dots or lines all over the board.
const PLACE_GRIDS: [LayerCode; 2] = [
    LayerCode::new(BOARD_GEOMETRY, 0xF7),
    LayerCode::new(BOARD_GEOMETRY, 0xF8),
];

const PIN_NUMBERS: LayerCode = LayerCode::new(PACKAGE_GEOMETRY, 0xF9);

/// The widest gap in a board edge that is closed when it does not close otherwise: 0.1 mm.
const EDGE_GAP: Coord = 100_000;

/// The kinds of blocks that artwork is made of.
const FIGURES: [u8; 4] = [kind::FIGURE, kind::SHAPE, kind::RECT, kind::FRAME];

/// The closed lines of a board edge. Parts at the edge can draw a piece of it, which meets the rest by eye only.
fn closed(edges: &[Shape]) -> Outlines {
    let [close, wide] = [DEFAULT_TOLERANCE, EDGE_GAP].map(|gap| assemble(edges, gap));
    let area = |found: &Outlines| {
        let areas = found.outlines.iter().map(|o| o.signed_area().abs());
        areas.sum::<f64>()
    };
    if area(&wide) > 2.0 * area(&close) {
        wide
    } else {
        close
    }
}

/// The size of a character, by the number of a text block.
#[derive(Debug, Clone, Copy)]
struct Characters {
    height: Coord,
    width: Coord,
    stroke: Coord,
}

impl Reader<'_> {
    pub(super) fn read_artwork(&mut self) {
        for kind in FIGURES {
            for block in self.blocks_of(kind) {
                let owner = self.owner(block.word(3));
                if owner != Owner::Definition {
                    self.read_figure(&block, owner);
                }
            }
        }
        self.read_texts();
    }

    fn read_figure(&mut self, block: &Block<'_>, owner: Owner) {
        let code = block.layer();
        if self.is_sheet(code) {
            return;
        }
        let is_copper = code.class == ETCH && self.layers.copper_of(code).is_some();
        let is_area =
            block.kind == kind::RECT || (block.kind == kind::SHAPE && self.is_filled(block));
        if PLACE_GRIDS.contains(&code) || code.class == BOUNDARY || (is_copper && is_area) {
            return;
        }
        if let Some((layer, restricts)) = self.layers.keepout(code) {
            self.add_keepout(block, layer, restricts, owner);
            return;
        }
        let found = self.outlines_of(block);
        if found.is_empty() {
            return;
        }
        let Some(layer) = self.layers.artwork(code) else {
            let text =
                "The design has more drawing layers than the viewer can show. Some are left out.";
            self.warn("too-many-layers", text, "");
            return;
        };
        self.board
            .graphics
            .extend(found.into_iter().map(|(shape, stroke)| Graphic {
                component: owner.part(),
                filled: is_area,
                ..Graphic::new(layer, shape, stroke)
            }));
    }

    /// Whether this is the sheet around the drawing of a package symbol, which is no part of the footprint.
    fn is_sheet(&self, code: LayerCode) -> bool {
        self.is_symbol && code.class == DRAWING_FORMAT
    }

    /// What a figure draws. Areas have no stroke.
    fn outlines_of(&self, block: &Block<'_>) -> Vec<(Shape, Stroke)> {
        if block.kind == kind::FIGURE {
            let head = block.word(5 + self.db.wide());
            return shapes(self.db.segments(head, block.key()));
        }
        let area = self.area_of(block).map(Shape::Polygon);
        let width =
            if block.kind == kind::RECT || (block.kind == kind::SHAPE && self.is_filled(block)) {
                -1
            } else {
                0
            };
        let stroke = Stroke { width, ..stroke(0) };
        area.map(|area| (area, stroke)).into_iter().collect()
    }

    /// The area of a shape or a rectangle.
    fn area_of(&self, block: &Block<'_>) -> Option<Polygon> {
        match block.kind {
            kind::SHAPE => self.db.polygon(block),
            kind::RECT | kind::FRAME => {
                let (corners, angle) = self.db.rectangle(block);
                Some(Polygon {
                    outline: turned_rect(corners, angle),
                    holes: Vec::new(),
                })
            }
            _ => None,
        }
    }

    fn add_keepout(&mut self, block: &Block<'_>, layer: Layer, restricts: KeepOut, owner: Owner) {
        let Some(area) = self.area_of(block) else {
            return;
        };
        self.board.zones.push(Zone {
            holes: area.holes,
            keepout: Some(restricts),
            component: owner.part(),
            ..Zone::new(layer, area.outline)
        });
    }

    fn read_texts(&mut self) {
        let sizes = self.text_sizes();
        let mut owners = HashMap::new();
        for block in self.blocks_of(kind::TEXT) {
            let owner = self.text_owner(&block, &mut owners);
            let code = block.layer();
            // The pads have their numbers already.
            let is_number = matches!(owner, Owner::Pad(_)) && code == PIN_NUMBERS;
            if owner == Owner::Definition || is_number || self.is_sheet(code) {
                continue;
            }
            let Some(text) = self.text(&block, &sizes) else {
                continue;
            };
            let Some(layer) = self.layers.artwork(code) else {
                continue;
            };
            let part = owner.part();
            let role = match (code.class, part) {
                (DESIGNATOR, Some(_)) => TextRole::Designator,
                (COMPONENT_VALUE, Some(_)) => TextRole::Value,
                _ => TextRole::Plain,
            };
            // The value in a package symbol is a placeholder.
            if role == TextRole::Value
                && !self.is_symbol
                && let Some(part) = part.and_then(|part| self.board.components.get_mut(part))
                && part.value.is_empty()
            {
                part.value.clone_from(&text.text);
            }
            self.board.texts.push(BoardText {
                role,
                component: part,
                ..BoardText::new(layer, text)
            });
        }
    }

    /// What a text belongs to. Texts and properties of one owner form a chain, and only its end names the owner.
    fn text_owner(&self, text: &Block<'_>, known: &mut HashMap<u32, Owner>) -> Owner {
        let mut passed = Vec::new();
        let mut owner = self.drawing();
        for link in self.db.chain(text.key(), 0) {
            if let Some(found) = known.get(&link.key()) {
                owner = *found;
                break;
            }
            if !matches!(link.kind, kind::TEXT | kind::FIELD) {
                owner = self.owner(link.key());
                break;
            }
            passed.push(link.key());
        }
        known.extend(passed.into_iter().map(|key| (key, owner)));
        owner
    }

    fn text(&self, block: &Block<'_>, sizes: &[Characters]) -> Option<Text> {
        let g = self.db.wide();
        let h = self.db.wider();
        let (place, angle) = if g == 1 { (10 + h, 13 + h) } else { (6, 9) };
        let text = self
            .db
            .string_of(block)?
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        if text.trim().is_empty() {
            return None;
        }
        let [size, _, align, mirrored] = block.word(5).to_le_bytes();
        let size = sizes.get(usize::from(size).wrapping_sub(1)).copied();
        let size = size.unwrap_or(Characters {
            height: 1_000_000,
            width: 750_000,
            stroke: 0,
        });
        Some(Text {
            text,
            position: self.db.point(block, place),
            rotation: degrees(block.int(angle)),
            style: TextStyle {
                height: size.height,
                width: size.width,
                thickness: size.stroke,
                h_align: match align {
                    2 => HAlign::Right,
                    3 => HAlign::Center,
                    _ => HAlign::Left,
                },
                v_align: VAlign::Bottom,
                mirrored: mirrored & 1 != 0,
                ..TextStyle::default()
            },
            visible: true,
        })
    }

    fn text_sizes(&self) -> Vec<Characters> {
        /// The code of the table of text sizes.
        const TEXT_SIZES: u16 = 8;
        let tables = self
            .db
            .blocks()
            .filter(|b| b.kind == kind::DEFINITIONS && b.half(2) == TEXT_SIZES);
        let mut sizes = Vec::new();
        for table in tables {
            let (g, h) = (self.db.wide(), self.db.wider());
            let each = super::blocks::definition_words(usize::from(TEXT_SIZES), self.db.release)
                .unwrap_or(1);
            let more = usize::from((174..190).contains(&self.db.release));
            for at in (7 + g + h..table.len_words()).step_by(each) {
                let length = |n: usize| self.db.length(table.int(at + n)).max(0);
                sizes.push(Characters {
                    height: length(2),
                    width: length(3),
                    stroke: length(7 + more),
                });
            }
        }
        sizes
    }

    /// The board edge. Designs draw it on one of three layers, and some only in the definition of a footprint.
    pub(super) fn read_outline(&mut self) {
        let board = |subclass| LayerCode::new(BOARD_GEOMETRY, subclass);
        let layers = [
            board(OUTLINE),
            board(DESIGN_OUTLINE),
            LayerCode::new(DRAWING_FORMAT, DESIGN_OUTLINE),
        ];
        for in_definitions in [false, true] {
            for code in layers {
                let mut edges = self.edges(code, in_definitions);
                // A cut-out alone is no board.
                if closed(&edges).outlines.is_empty() {
                    continue;
                }
                edges.extend(self.edges(board(CUTOUT), false));
                if in_definitions {
                    edges.extend(self.edges(board(CUTOUT), true));
                }
                self.set_outline(closed(&edges));
                return;
            }
        }
        self.warn("no-outline", "The board has no closed outline.", "");
    }

    fn set_outline(&mut self, found: Outlines) {
        if found.open_segments > 0 {
            let text = format!(
                "{} lines of the board edge do not close.",
                found.open_segments
            );
            self.warn("open-outline", &text, "");
        }
        self.board.outlines = found.outlines;
        self.board.cutouts = found.cutouts;
    }

    fn edges(&self, code: LayerCode, in_definitions: bool) -> Vec<Shape> {
        let blocks = self
            .db
            .blocks()
            .filter(|b| FIGURES.contains(&b.kind) && b.layer() == code);
        let blocks =
            blocks.filter(|b| (self.owner(b.word(3)) == Owner::Definition) == in_definitions);
        let mut edges = Vec::new();
        for block in blocks {
            if block.kind == kind::FIGURE {
                edges.extend(self.outlines_of(&block).into_iter().map(|(shape, _)| shape));
                continue;
            }
            let Some(area) = self.area_of(&block) else {
                continue;
            };
            let plain = |outline: Contour| {
                Shape::Polygon(Polygon {
                    outline,
                    holes: Vec::new(),
                })
            };
            edges.push(plain(area.outline));
            edges.extend(area.holes.into_iter().map(plain));
        }
        edges
    }
}
