//! Nested blocks in braces, which hold the layer table, the net classes and the attributes.

use ecad_model::Coord;

use super::lines::{Lines, Unit, integer, number, words};
use crate::pads::layout::model::{Label, LayerKind, LayerRow, Layout};

/// Blocks deeper than this are read as if they were at this depth.
const DEEPEST: usize = 16;

/// One line and the block that follows it.
#[derive(Debug, Default)]
struct Block<'a> {
    line: &'a str,
    inside: Vec<Block<'a>>,
}

impl<'a> Block<'a> {
    /// The rest of the first line in the block that starts with a word.
    fn value(&self, key: &str) -> Option<&'a str> {
        self.inside.iter().find_map(|b| after(b.line, key))
    }
}

/// What follows a word at the start of a line.
fn after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.trim_start().strip_prefix(key)?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

/// Reads everything that is left as blocks.
fn blocks<'a>(lines: &mut Lines<'a>) -> Vec<Block<'a>> {
    let mut open = vec![Block::default()];
    // Braces that were opened below the deepest level.
    let mut deeper = 0_usize;
    while let Some(line) = lines.take() {
        match line.trim() {
            "{" if open.len() >= DEEPEST => deeper += 1,
            "{" => {
                let head = open.last_mut().and_then(|b| b.inside.pop());
                open.push(head.unwrap_or_default());
            }
            "}" if deeper > 0 => deeper -= 1,
            "}" if open.len() > 1 => close(&mut open),
            "}" => {}
            line => {
                if let Some(block) = open.last_mut() {
                    block.inside.push(Block {
                        line,
                        inside: Vec::new(),
                    });
                }
            }
        }
    }
    while open.len() > 1 {
        close(&mut open);
    }
    open.pop().unwrap_or_default().inside
}

fn close(open: &mut Vec<Block<'_>>) {
    if let Some(done) = open.pop()
        && let Some(outer) = open.last_mut()
    {
        outer.inside.push(done);
    }
}

/// Takes a block that starts at the next line.
pub(super) fn skip(lines: &mut Lines<'_>) {
    let mut depth = 0_usize;
    while let Some(line) = lines.take_if(|l| depth > 0 || l.trim() == "{") {
        match line.trim() {
            "{" => depth += 1,
            "}" => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            break;
        }
    }
}

/// Reads one section of miscellaneous parameters.
pub(super) fn misc(lines: &mut Lines<'_>, unit: Unit, layout: &mut Layout) {
    let blocks = blocks(lines);
    section(&blocks, unit, layout);
}

fn section(blocks: &[Block<'_>], unit: Unit, layout: &mut Layout) {
    for block in blocks {
        // The table of the layers is `LAYER DATA`, or `LAYER` with the unit of its lengths.
        let table = after(block.line, "LAYER");
        let own = table.and_then(Unit::named);
        if table == Some("DATA") || own.is_some() {
            let unit = own.unwrap_or(unit);
            for layer in &block.inside {
                layout.layers.extend(layer_row(layer, unit));
            }
            associate(&block.inside, &mut layout.layers);
        } else if after(block.line, "NET_CLASS DATA").is_some() {
            layout.classes.extend(block.inside.iter().filter_map(class));
        } else if after(block.line, "ATTRIBUTE VALUES").is_some() {
            for item in &block.inside {
                attributes(item, layout);
            }
        } else if after(block.line, "RULES_SECTION").is_some() {
            section(&block.inside, unit, layout);
        }
    }
}

fn layer_row(block: &Block<'_>, unit: Unit) -> Option<LayerRow> {
    let number_text = after(block.line, "LAYER")?;
    let length = |key: &str| -> Coord { unit.read(block.value(key).as_ref()).max(0) };
    let plane = block.value("PLANE").unwrap_or("NONE");
    Some(LayerRow {
        number: number_text.parse().ok()?,
        name: block.value("LAYER_NAME").unwrap_or_default().to_owned(),
        kind: match block.value("LAYER_TYPE").unwrap_or_default() {
            "ROUTING" | "PLANE" | "MIXED" | "CAM_PLANE" => LayerKind::Copper,
            "SOLDER_MASK" => LayerKind::Mask,
            "PASTE_MASK" => LayerKind::Paste,
            "SILK_SCREEN" => LayerKind::Silkscreen,
            "ASSEMBLY" => LayerKind::Assembly,
            "DRILL" => LayerKind::Drill,
            "DOCUMENTATION" => LayerKind::Document,
            _ => LayerKind::Unassigned,
        },
        of: None,
        plane: Some(plane == "CAM"),
        copper: length("COPPER_THICKNESS"),
        material: length("LAYER_THICKNESS"),
        constant: number(block.value("DIELECTRIC").as_ref()).filter(|v| *v > 0.0),
    })
}

/// The outer copper layers name their silkscreen, mask, paste and assembly layers.
fn associate(blocks: &[Block<'_>], layers: &mut [LayerRow]) {
    for block in blocks {
        let copper = after(block.line, "LAYER").and_then(|n| integer(Some(&n)));
        for key in ["SILK_SCREEN", "PASTE_MASK", "SOLDER_MASK", "ASSEMBLY"] {
            let Some(name) = block.value(&format!("ASSOCIATED_{key}")) else {
                continue;
            };
            if let Some(row) = layers
                .iter_mut()
                .find(|l| !name.is_empty() && l.name == name)
            {
                row.of = row.of.or(copper);
            }
        }
    }
}

fn class(block: &Block<'_>) -> Option<(String, Vec<String>)> {
    let name = after(block.line, "NET_CLASS")?;
    let nets = block.inside.iter();
    let nets = nets.filter_map(|n| after(n.line, "NET").map(str::to_owned));
    Some((name.to_owned(), nets.collect()))
}

/// The attributes of one part, decal or part type.
fn attributes(block: &Block<'_>, layout: &mut Layout) {
    let into = if let Some(name) = after(block.line, "PART") {
        let part = layout.parts.iter_mut().find(|p| p.name == name);
        part.map(|p| &mut p.attributes)
    } else if let Some(name) = after(block.line, "DECAL") {
        layout.decals.get_mut(name).map(|d| &mut d.attributes)
    } else if let Some(name) = after(block.line, "PARTTYPE") {
        layout.types.get_mut(name).map(|t| &mut t.attributes)
    } else {
        None
    };
    let Some(into) = into else { return };
    for item in &block.inside {
        let line = item.line.trim();
        // A name with spaces is in quotation marks.
        let quoted = line.strip_prefix('"').and_then(|l| l.split_once('"'));
        let pair = quoted.or_else(|| line.split_once(char::is_whitespace));
        let (key, value) = pair.unwrap_or((line, ""));
        into.insert(key.to_owned(), value.trim().to_owned());
    }
}

/// The value of a length attribute: `12mil`, `1.5mm`, `900000dbunit` or `2"`.
pub(in super::super) fn measure(value: &str, unit: Unit) -> Option<Coord> {
    let value = value.trim();
    let split = value.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')));
    let (figures, name) = match split {
        Some(at) => (value.get(..at)?, value.get(at..)?),
        None => (value, ""),
    };
    let unit = match name.trim().to_ascii_lowercase().as_str() {
        "dbunit" => Unit::BASIC,
        "mil" | "mils" => Unit::MIL,
        "mm" => Unit::MM,
        "cm" => Unit(1e7),
        "in" | "inch" | "\"" => Unit::INCH,
        _ => unit,
    };
    number(Some(&figures)).map(|v| unit.length(v))
}

/// Whether a label names the reference or the part type of its part.
pub(in super::super) fn label_of(label: &Label) -> Named<'_> {
    match label.text.content.trim() {
        "Ref.Des." | "REF-DES" | "Ref. Des." => Named::Reference,
        "Part Type" | "PARTTYPE" => Named::Type,
        name => Named::Attribute(name),
    }
}

/// What a label shows.
#[derive(Debug, PartialEq, Eq)]
pub(in super::super) enum Named<'a> {
    Reference,
    Type,
    Attribute(&'a str),
}

/// The major and minor number of a version.
pub(super) fn version_numbers(version: &str) -> (u32, u32) {
    let digits = version.trim_start_matches(['V', 'v']);
    let mut fields = digits.split('.');
    let mut next = || fields.next().and_then(|f| words(f).first()?.parse().ok());
    (next().unwrap_or(0), next().unwrap_or(0))
}
