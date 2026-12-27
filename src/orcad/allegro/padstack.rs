//! Padstacks: the copper, the openings and the hole of a pad or a via.

use ecad_model::board::PadShape;
use ecad_model::geometry::{Contour, Polygon, Size};
use ecad_model::{Coord, Point};

use super::Reader;
use super::blocks::{Block, Database, PadstackLayout, kind};

/// The most points of an outline of a pad. Every pad has a copy.
const OUTLINE_LIMIT: usize = 20_000;

/// One shape of a padstack. Its frame is that of the padstack, with the pin in the origin.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Aperture {
    pub shape: PadShape,
    pub size: Size,
    pub offset: Point,
}

/// The hole of a padstack.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bore {
    pub diameter: Coord,
    /// Length and direction of a slot.
    pub slot: Option<(Coord, f64)>,
    pub plated: bool,
}

/// A padstack as a part on the top side has it.
#[derive(Debug, Clone, Default)]
pub(super) struct Padstack {
    /// The first copper layer it spans, counted from the top.
    pub first: usize,
    /// The copper on each layer it spans.
    pub copper: Vec<Option<Aperture>>,
    /// Openings of the solder mask, top and bottom.
    pub mask: [Option<Aperture>; 2],
    /// Openings of the paste stencil, top and bottom.
    pub paste: [Option<Aperture>; 2],
    pub bore: Option<Bore>,
}

impl Reader<'_> {
    pub(super) fn read_padstacks(&mut self) {
        let layer_count = usize::from(self.layers.copper_count());
        for block in self.blocks_of(kind::PADSTACK) {
            let name = self.db.string(block.word(3)).unwrap_or_default();
            let mut unknown = false;
            let stack = self.db.padstack(&block, layer_count, &mut unknown);
            if unknown {
                let text =
                    "A pad has a shape that the reader does not know. A rectangle shows its size.";
                self.warn("pad-shape", text, name);
            }
            self.padstacks.insert(block.key(), stack);
        }
    }
}

impl Database<'_> {
    /// The key of the padstack that this key stands for. A pad with changes of its own names a block between it and its
    /// padstack. What was changed is not known.
    pub fn padstack_key(&self, key: u32) -> u32 {
        self.get_kind(key, kind::PADSTACK_USE)
            .map_or(key, |between| between.word(2))
    }

    fn padstack(&self, block: &Block<'_>, layer_count: usize, unknown: &mut bool) -> Padstack {
        let layout = PadstackLayout::of(self.release);
        let wide = self.release >= 172;
        let count = block.half(if wide { 44 } else { 50 });
        let count = usize::from(count).min(layer_count);
        let mut at = |slot: usize| self.aperture(block, layout.first + slot * layout.each, unknown);
        let [mask, paste] = if wide {
            [[14, 15], [16, 17]]
        } else {
            [[1, 5], [6, 7]]
        };
        // The third shape of a layer is its pad, after the antipad and the thermal relief.
        let copper = (0..count).map(|i| layout.fixed + i * layout.per_layer + 2);
        Padstack {
            first: usize::from(block.byte(3)),
            copper: copper.map(&mut at).collect(),
            mask: mask.map(&mut at),
            paste: paste.map(&mut at),
            bore: self.bore(block),
        }
    }

    fn bore(&self, block: &Block<'_>) -> Option<Bore> {
        let wide = self.release >= 172;
        let (drill, slot, plated) = if wide {
            (16, 19, block.byte(30) & 0x20 != 0)
        } else {
            (4, 18, block.byte(41) & 1 != 0)
        };
        let [drill, x, y] = [drill, slot, slot + 1].map(|n| self.length(block.int(n)));
        let bore = |diameter, slot| {
            (diameter > 0).then_some(Bore {
                diameter,
                slot,
                plated,
            })
        };
        if x > 0 && y > 0 && x != y {
            let direction = if x > y { 0.0 } else { 90.0 };
            return bore(x.min(y), Some((x.max(y), direction)));
        }
        bore(drill, None)
    }

    /// The aperture whose words start at `w`.
    fn aperture(&self, block: &Block<'_>, w: usize, unknown: &mut bool) -> Option<Aperture> {
        let wide = self.wide();
        let kind = block.byte(w * 4);
        if kind == 0 {
            return None;
        }
        let first = w + 1 + wide;
        let [width, height] = [first, first + 1].map(|n| self.length(block.int(n)).max(0));
        let radius = if wide == 1 {
            self.length(block.int(w + 4))
        } else {
            0
        };
        let offset = self.point(block, if wide == 1 { w + 5 } else { w + 3 });
        // Before 17.2 the outline comes before the last word, from then on after it.
        let outline = block.word(if wide == 1 { w + 8 } else { w + 5 });
        let short = width.min(height);
        let polygon = |points: &[(f64, f64)]| {
            let corner = |(x, y): &(f64, f64)| {
                Point::from_f64(x * width as f64 / 2.0, y * height as f64 / 2.0)
            };
            let points: Vec<_> = points.iter().map(corner).collect();
            custom(Contour::from_points(&points))
        };
        let shape = match kind {
            0x02 => PadShape::Circle,
            0x03 => PadShape::Chamfered {
                // The corners of a regular octagon.
                chamfer: (short as f64 * (1.0 - std::f64::consts::FRAC_1_SQRT_2)).round() as Coord,
                corners: [true; 4],
                corner_radius: 0,
            },
            0x04 => custom(cross(width, height)),
            0x05 | 0x06 => PadShape::Rect,
            0x07 => polygon(&[(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)]),
            0x0B | 0x0C => PadShape::Oval,
            0x0F => polygon(&hexagon()),
            0x10 => polygon(&hexagon().map(|(x, y)| (y, x))),
            0x12 => polygon(&[(-1.0, -1.0), (1.0, -1.0), (0.0, 1.0)]),
            0x16 | 0x17 => self.outline(outline).map_or(PadShape::Circle, custom),
            0x1B => PadShape::RoundRect {
                corner_radius: radius.clamp(0, short / 2),
            },
            0x1C => PadShape::Chamfered {
                chamfer: radius.clamp(0, short / 2),
                // All corners, because no known file says which bit is which corner.
                corners: [true; 4],
                corner_radius: 0,
            },
            _ => {
                *unknown = true;
                PadShape::Rect
            }
        };
        let size = if matches!(shape, PadShape::Circle) {
            Size::new(width, width)
        } else {
            Size::new(width, height)
        };
        Some(Aperture {
            shape,
            size,
            offset,
        })
    }

    fn outline(&self, shape: u32) -> Option<Contour> {
        let shape = self.get_kind(shape, kind::SHAPE)?;
        let outline = self.contour(shape.word(8 + 2 * self.wide()), shape.key())?;
        (outline.segments.len() <= OUTLINE_LIMIT).then_some(outline)
    }
}

fn custom(outline: Contour) -> PadShape {
    PadShape::Custom {
        polygons: vec![Polygon {
            outline,
            holes: Vec::new(),
        }],
    }
}

/// A hexagon with corners at the ends of the X axis, in a box from -1 to 1.
fn hexagon() -> [(f64, f64); 6] {
    [
        (1.0, 0.0),
        (0.5, 1.0),
        (-0.5, 1.0),
        (-1.0, 0.0),
        (-0.5, -1.0),
        (0.5, -1.0),
    ]
}

/// A plus sign with arms of a third of its size.
fn cross(width: Coord, height: Coord) -> Contour {
    let ([x, y], [u, v]) = ([width / 2, height / 2], [width / 6, height / 6]);
    let ring = [
        (u, y),
        (-u, y),
        (-u, v),
        (-x, v),
        (-x, -v),
        (-u, -v),
        (-u, -y),
        (u, -y),
        (u, -v),
        (x, -v),
        (x, v),
        (u, v),
    ];
    Contour::from_points(&ring.map(|(x, y)| Point::new(x, y)))
}
