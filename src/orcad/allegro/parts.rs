//! Placed parts and their pads.

use std::collections::HashMap;

use ecad_model::board::{Component, Drill, Model3d, Pad, PadCopper, PadKind, PadShape};
use ecad_model::geometry::{Point3, Size, mm};
use ecad_model::layer::{LayerSpan, Side};
use ecad_model::{Coord, Layer, Point};

use super::blocks::{Block, Database, LayerCode, kind};
use super::layers::{Layers, PACKAGE_GEOMETRY};
use super::nets::{Value, field};
use super::padstack::{Aperture, Bore, Padstack};
use super::unused::no_copper;
use super::{Owner, Reader, degrees, normalized};

/// What a footprint definition gives each of its placements.
#[derive(Debug, Default)]
struct Definition {
    name: String,
    library_file: Option<String>,
    models: Vec<Model3d>,
}

impl<'a> Reader<'a> {
    pub(super) fn read_parts(&mut self) {
        let definitions = self.definitions();
        let devices = self.devices();
        for block in self.blocks_of(kind::FOOTPRINT_USE) {
            let mut part = self.placement(&block);
            if let Some(definition) = definitions.get(&block.key()) {
                part.footprint.clone_from(&definition.name);
                part.models.clone_from(&definition.models);
                if let Some(file) = &definition.library_file {
                    part.properties
                        .insert("Footprint file".to_owned(), file.clone());
                }
            }
            let g = self.db.wide();
            let place = self.db.get_kind(block.word(3 + 7 * g), kind::PART_USE);
            if let Some(place) = place {
                self.describe(&mut part, &place, devices.get(&place.key()));
            } else {
                // Without a part of the netlist it is a mechanical symbol, such as a hole, or a frame around the sheet.
                part.board_only = true;
                part.exclude_from_bom = true;
                part.exclude_from_position = true;
            }
            self.parts.insert(block.key(), self.board.components.len());
            self.board.components.push(part);
        }
        self.read_heights();
    }

    fn placement(&self, block: &Block<'_>) -> Component {
        let g = self.db.wide();
        let turned = degrees(block.int(6 + g));
        let (side, rotation) = if block.byte(2) & 1 == 0 {
            (Side::Top, turned)
        } else {
            // The program mirrors a part from left to right, the model from top to bottom.
            (Side::Bottom, normalized(turned + 180.0))
        };
        Component {
            position: self.db.point(block, 7 + g),
            rotation,
            side,
            ..Component::default()
        }
    }

    /// Fills in the designator, the value and the properties from the netlist.
    fn describe(&self, part: &mut Component, place: &Block<'_>, device: Option<&Block<'_>>) {
        let g = self.db.wide();
        part.designator = self.db.string(place.word(5 + 2 * g)).unwrap_or_default();
        let mut set = |name: &str, value: Option<String>| {
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                part.properties.insert(name.to_owned(), value);
            }
        };
        set(
            "Room",
            self.db
                .text_field(place.word(7 + 2 * g), place.key(), field::ROOM),
        );
        let Some(device) = device else {
            return;
        };
        set("Device type", self.db.string(device.word(3)));
        for (code, value) in self.db.fields(device.word(8), device.key()) {
            match (code, value) {
                (field::VALUE, Value::Text(text)) => part.value = text,
                (field::PART_NAME, value) => set("Part name", value.text()),
                _ => {}
            }
        }
    }

    /// The device of each part of the netlist, by the key of the part.
    fn devices(&self) -> HashMap<u32, Block<'a>> {
        let mut found = HashMap::new();
        for device in self.db.blocks().filter(|b| b.kind == kind::PART) {
            let places = self.db.chain(device.word(5), device.key());
            found.extend(places.map(|place| (place.key(), device)));
        }
        found
    }

    /// The definition of each placed footprint, by the key of the placement.
    fn definitions(&self) -> HashMap<u32, std::rc::Rc<Definition>> {
        let mut found = HashMap::new();
        for block in self.db.blocks().filter(|b| b.kind == kind::FOOTPRINT) {
            let fields = block.word(13);
            let definition = std::rc::Rc::new(Definition {
                name: self.db.string(block.word(2)).unwrap_or_default(),
                library_file: self.db.text_field(fields, block.key(), field::LIBRARY_FILE),
                models: self.db.models(fields, block.key()),
            });
            let places = self.db.chain(block.word(9), block.key());
            found.extend(places.map(|place| (place.key(), definition.clone())));
        }
        found
    }

    /// The height of a part is a property of the area that it takes up.
    fn read_heights(&mut self) {
        let g = self.db.wide();
        for kind in [kind::SHAPE, kind::RECT] {
            for block in self.blocks_of(kind) {
                let LayerCode { class, subclass } = block.layer();
                if class != PACKAGE_GEOMETRY || !(0xFA..=0xFB).contains(&subclass) {
                    continue;
                }
                let Owner::Part(part) = self.owner(block.word(3)) else {
                    continue;
                };
                let head = if kind == kind::RECT {
                    11 + 2 * g
                } else {
                    11 + g
                };
                let mut fields = self.db.fields(block.word(head), block.key());
                let height = fields.find_map(|(code, value)| match value {
                    Value::Number(units) if code == field::HEIGHT => {
                        Some(self.db.length(units.cast_signed()))
                    }
                    Value::Number(_) | Value::Text(_) => None,
                });
                drop(fields);
                if let Some(part) = self.board.components.get_mut(part)
                    && let Some(height) = height.filter(|h| *h > 0)
                {
                    part.height = part.height.max(Some(height));
                }
            }
        }
    }

    pub(super) fn read_pads(&mut self) {
        self.read_padstacks();
        let g = self.db.wide();
        let h = self.db.wider();
        for block in self.blocks_of(kind::PAD) {
            let Owner::Part(part) = self.owner(block.word(6 + g)) else {
                continue;
            };
            let Some(pin) = self.db.get_kind(block.word(8 + g), kind::PIN) else {
                self.warn(
                    "pad-without-pin",
                    "A pad without a pin in its footprint is left out.",
                    "",
                );
                continue;
            };
            let place = PinPlace {
                position: self.db.point(&pin, 4 + h),
                rotation: degrees(pin.int(9 + g + h)),
                padstack: pin.word(6 + h),
            };
            let number = self.db.string(pin.word(2)).unwrap_or_default();
            let net = self.net_of(block.word(3));
            let function = self
                .pin_name(block.word(11 + g))
                .filter(|name| *name != number);
            self.add_pad(part, &place, |pad| Pad {
                number,
                net,
                function,
                ..pad
            });
        }
        // The pads of one part together, in the order of the file.
        self.board.pads.sort_by_key(|pad| pad.component);
    }

    fn pin_name(&self, number: u32) -> Option<String> {
        let number = self.db.get_kind(number, kind::PIN_NUMBER)?;
        let name = self
            .db
            .get_kind(number.word(4 + self.db.wide()), kind::PIN_NAME)?;
        self.db.string(name.word(2)).filter(|name| !name.is_empty())
    }

    /// Adds the pad of a pin of a part. `fill` adds what the pin itself says.
    pub(super) fn add_pad(&mut self, part: usize, place: &PinPlace, fill: impl FnOnce(Pad) -> Pad) {
        let Some(owner) = self.board.components.get(part) else {
            return;
        };
        let Some(stack) = self.padstacks.get(&self.db.padstack_key(place.padstack)) else {
            let name = owner.designator.clone();
            self.warn(
                "pad-without-padstack",
                "A pad without a padstack is left out.",
                name,
            );
            return;
        };
        // Every pad has a copy of the outlines.
        let outlines = stack.copper.iter().flatten().map(Aperture::points).sum();
        if self.db.spend(outlines)
            && let Some(pad) = pad(stack, owner, place, &self.layers)
        {
            self.board.pads.push(fill(Pad {
                component: Some(part),
                ..pad
            }));
        }
    }
}

/// Where a pin is in the frame of its footprint, and what copper it has.
#[derive(Debug)]
pub(super) struct PinPlace {
    pub position: Point,
    pub rotation: f64,
    pub padstack: u32,
}

/// The pad of a part, or `None` for a padstack without anything on it.
fn pad(stack: &Padstack, part: &Component, place: &PinPlace, layers: &Layers) -> Option<Pad> {
    let turned = part.side == Side::Bottom;
    let copper: Vec<_> = stack
        .copper
        .iter()
        .map(|a| a.as_ref().map(|a| a.seen(turned)))
        .collect();
    let openings = stack.mask.iter().chain(&stack.paste).flatten();
    let land = copper.iter().flatten().next().cloned();
    let base = land.clone().or_else(|| stack.bore.map(Aperture::of_bore));
    let base = base.or_else(|| openings.map(|a| a.seen(turned)).next())?;
    let offset = Point::ZERO - base.offset;
    let sides = |open: &[Option<Aperture>; 2]| {
        let [top, bottom] = [open[0].is_some(), open[1].is_some()];
        if turned { [bottom, top] } else { [top, bottom] }
    };
    let layer = |i: usize| {
        let index = stack.first + i;
        let last = usize::from(layers.copper_count()) - 1;
        layers.copper(if turned {
            last.checked_sub(index)?
        } else {
            index
        })
    };
    let through = stack.bore.is_some() && copper.len() <= 1;
    let last = copper.len().saturating_sub(1);
    let ends = layer(0).zip(layer(last)).map(|(a, b)| LayerSpan {
        from: a.min(b),
        to: a.max(b),
    });
    let span = if through {
        Some(LayerSpan::THROUGH)
    } else {
        ends.filter(|_| land.is_some())
    };
    let others = copper
        .iter()
        .enumerate()
        .filter(|(_, a)| a.as_ref() != land.as_ref());
    let overrides =
        others.filter_map(|(i, a)| Some((layer(i)?, override_of(a.as_ref(), base.offset))));
    let local = if turned {
        Point::new(base.offset.x, -base.offset.y)
    } else {
        base.offset
    };
    let position = part.local_to_board(place.position + local.rotated(Point::ZERO, place.rotation));
    let rotation = if turned {
        -place.rotation
    } else {
        place.rotation
    };
    // Around the hole, or what else the pad is, where there is no land.
    let around = base.clone();
    let expansion = |open: &[Option<Aperture>; 2]| {
        let open = open.iter().flatten().next()?;
        Some(around.margin_to(open))
    };
    Some(Pad {
        kind: match stack.bore {
            None => PadKind::Smd,
            Some(bore) if bore.plated && land.is_some() => PadKind::ThroughHole,
            Some(_) => PadKind::NonPlated,
        },
        position,
        rotation: normalized(part.rotation + rotation),
        shape: base.shape,
        size: base.size,
        layer_overrides: if land.is_some() {
            overrides.collect()
        } else {
            Vec::new()
        },
        copper: span,
        mask: sides(&stack.mask),
        paste: sides(&stack.paste),
        mask_margin: expansion(&stack.mask),
        paste_margin: expansion(&stack.paste),
        drill: stack.bore.map(|bore| Drill {
            diameter: bore.diameter,
            slot_length: bore.slot.map(|(length, _)| length),
            slot_rotation: bore.slot.map_or(0.0, |(_, direction)| direction),
            offset,
            plated: bore.plated,
        }),
        ..Pad::default()
    })
}

/// What a layer has instead of the usual copper. `None` is a layer without copper.
fn override_of(aperture: Option<&Aperture>, base: Point) -> PadCopper {
    let Some(aperture) = aperture else {
        return no_copper();
    };
    PadCopper {
        shape: aperture.shape.clone(),
        size: aperture.size,
        offset: aperture.offset - base,
    }
}

impl Aperture {
    fn of_bore(bore: Bore) -> Self {
        let (shape, size) = match bore.slot {
            None => (PadShape::Circle, Size::new(bore.diameter, bore.diameter)),
            Some((length, 0.0)) => (PadShape::Oval, Size::new(length, bore.diameter)),
            Some((length, _)) => (PadShape::Oval, Size::new(bore.diameter, length)),
        };
        Self {
            shape,
            size,
            offset: Point::ZERO,
        }
    }

    /// The aperture in the frame of its pad on the board, which is mirrored for a part on the bottom.
    fn seen(&self, mirrored: bool) -> Self {
        if !mirrored {
            return self.clone();
        }
        let flip = |p: Point| Point::new(p.x, -p.y);
        let mut aperture = self.clone();
        aperture.offset = flip(self.offset);
        if let PadShape::Custom { polygons } = &mut aperture.shape {
            for polygon in polygons {
                polygon.outline = polygon.outline.mapped(flip, true);
            }
        }
        aperture
    }

    /// How far an opening reaches beyond this copper on each side.
    fn margin_to(&self, opening: &Aperture) -> Coord {
        let more = |a: Coord, b: Coord| (a - b) / 2;
        let [x, y] = [
            more(opening.size.width, self.size.width),
            more(opening.size.height, self.size.height),
        ];
        // The model has one number. Where the sides differ, the opening is as wide as the narrower one.
        x.min(y)
    }

    fn points(&self) -> usize {
        match &self.shape {
            PadShape::Custom { polygons } => {
                polygons.iter().map(|p| p.outline.segments.len()).sum()
            }
            _ => 0,
        }
    }
}

impl Database<'_> {
    /// The 3D model that a chain of properties names. One property has the file, the other its place.
    pub fn models(&self, head: u32, owner: u32) -> Vec<Model3d> {
        let Some(file) = self.text_field(head, owner, field::MODEL_FILE) else {
            return Vec::new();
        };
        let name = file.split(',').next().unwrap_or_default().trim();
        if name.is_empty() {
            return Vec::new();
        }
        let mut model = Model3d::from_path(name);
        if let Some(place) = self.text_field(head, owner, field::MODEL_PLACEMENT) {
            place_model(&mut model, &place);
        }
        vec![model]
    }
}

/// Reads `<unit>, <x>, <y>, <z>, <turn x>, <turn y>, <turn z>`.
fn place_model(model: &mut Model3d, place: &str) {
    let mut parts = place.split(',').map(str::trim);
    let unit = match parts.next().unwrap_or_default() {
        "MILS" => 0.0254,
        "INCH" => 25.4,
        "CM" => 10.0,
        "MICRONS" => 0.001,
        _ => 1.0,
    };
    let numbers: Vec<f64> = parts
        .map(|n| {
            n.parse()
                .ok()
                .filter(|n: &f64| n.is_finite())
                .unwrap_or(0.0)
        })
        .collect();
    let number = |i: usize| numbers.get(i).copied().unwrap_or(0.0);
    let [x, y, z] = [0, 1, 2].map(|i| mm(number(i) * unit));
    model.offset = Point3 { x, y, z };
    model.rotation = [3, 4, 5].map(number);
}

/// The via of a padstack spans these layers. One layer or all of them is a hole through the board.
pub(super) fn via_span(stack: &Padstack, layers: &Layers) -> LayerSpan {
    let count = stack.copper.len();
    if count <= 1 || count >= usize::from(layers.copper_count()) {
        return LayerSpan::THROUGH;
    }
    let end = |index| layers.copper(index).unwrap_or(Layer::BOTTOM_COPPER);
    LayerSpan {
        from: end(stack.first),
        to: end(stack.first + count - 1),
    }
}
