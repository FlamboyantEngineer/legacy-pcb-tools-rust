//! What comes after the records: the long texts, the design rules and the net classes.

use super::records::until_zero;
use super::shapes::millimetres;
use crate::eagle::tree::Node;

const TEXTS: [u8; 2] = [0x13, 0x12];
const RULES: [u8; 2] = [0x10, 0x04];
const CLASS: [u8; 2] = [0x25, 0x04];
/// Starts the numbers of the design rules, after their texts.
const RULES_START: [u8; 4] = [0x78, 0x56, 0x34, 0x12];
/// Starts the numbers of a net class.
const CLASS_START: [u8; 4] = [0x21, 0x43, 0x65, 0x87];
/// More net classes than EAGLE has in any version, as a limit for damaged files.
const MOST_CLASSES: usize = 64;

/// How a design rule is stored.
#[derive(Clone, Copy)]
enum Value {
    /// Tenths of a micrometre, in 4 bytes.
    Length,
    /// A whole number, in 4 bytes.
    Number,
    /// A floating point number, in 8 bytes.
    Ratio,
}

/// The design rules in the order of the file, which is that of the XML up to the shapes of pads.
const RULE_VALUES: [(&str, Value); 53] = [
    ("mdWireWire", Value::Length),
    ("mdWirePad", Value::Length),
    ("mdWireVia", Value::Length),
    ("mdPadPad", Value::Length),
    ("mdPadVia", Value::Length),
    ("mdViaVia", Value::Length),
    ("mdSmdPad", Value::Length),
    ("mdSmdVia", Value::Length),
    ("mdSmdSmd", Value::Length),
    ("mdViaViaSameLayer", Value::Length),
    ("mnLayersViaInSmd", Value::Number),
    ("mdCopperDimension", Value::Length),
    ("", Value::Length),
    ("mdDrill", Value::Length),
    ("", Value::Length),
    ("", Value::Length),
    ("msWidth", Value::Length),
    ("msDrill", Value::Length),
    ("msMicroVia", Value::Length),
    ("msBlindViaRatio", Value::Ratio),
    ("rvPadTop", Value::Ratio),
    ("rvPadInner", Value::Ratio),
    ("rvPadBottom", Value::Ratio),
    ("rvViaOuter", Value::Ratio),
    ("rvViaInner", Value::Ratio),
    ("rvMicroViaOuter", Value::Ratio),
    ("rvMicroViaInner", Value::Ratio),
    ("rlMinPadTop", Value::Length),
    ("rlMaxPadTop", Value::Length),
    ("rlMinPadInner", Value::Length),
    ("rlMaxPadInner", Value::Length),
    ("rlMinPadBottom", Value::Length),
    ("rlMaxPadBottom", Value::Length),
    ("rlMinViaOuter", Value::Length),
    ("rlMaxViaOuter", Value::Length),
    ("rlMinViaInner", Value::Length),
    ("rlMaxViaInner", Value::Length),
    ("rlMinMicroViaOuter", Value::Length),
    ("rlMaxMicroViaOuter", Value::Length),
    ("rlMinMicroViaInner", Value::Length),
    ("rlMaxMicroViaInner", Value::Length),
    ("psTop", Value::Number),
    ("psBottom", Value::Number),
    ("psFirst", Value::Number),
    ("mvStopFrame", Value::Ratio),
    ("mvCreamFrame", Value::Ratio),
    ("mlMinStopFrame", Value::Length),
    ("mlMaxStopFrame", Value::Length),
    ("mlMinCreamFrame", Value::Length),
    ("mlMaxCreamFrame", Value::Length),
    ("mlViaStopLimit", Value::Length),
    ("srRoundness", Value::Ratio),
    ("srMinRoundness", Value::Length),
];
/// Where the elongation of pads is, a byte for long and one for offset pads.
const ELONGATION: usize = 296;
/// Where the thicknesses of the copper layers are, and of what is between them.
const COPPER: usize = 298;
const COPPER_LAYERS: usize = 16;

/// What comes after the records.
#[derive(Debug, Default)]
pub(super) struct Trailer<'a> {
    /// The texts that are too long for their records, in the order of the records.
    pub texts: Vec<&'a [u8]>,
    /// The element `designrules`.
    pub rules: Option<Node>,
    /// The elements `class`.
    pub classes: Vec<Node>,
}

impl<'a> Trailer<'a> {
    pub fn read(bytes: Option<&'a [u8]>) -> Self {
        let mut trailer = Self::default();
        let mut rest = bytes.unwrap_or_default();
        while let Some((tag, content, after)) = block(rest) {
            match tag {
                TEXTS => trailer.texts = content.split(|b| *b == 0).collect(),
                RULES => trailer.rules = rules(content),
                CLASS if trailer.classes.len() < MOST_CLASSES => {
                    trailer.classes.extend(class(content));
                }
                _ => {}
            }
            rest = after;
        }
        trailer
    }
}

/// A block: its tag, what is in it, and what comes after its checksum.
fn block(bytes: &[u8]) -> Option<([u8; 2], &[u8], &[u8])> {
    let tag = *bytes.first_chunk()?;
    let len = u32::from_le_bytes(*bytes.get(4..)?.first_chunk()?) as usize;
    let end = len.checked_add(8)?;
    let after = bytes.get(end.checked_add(4)?..).unwrap_or_default();
    Some((tag, bytes.get(8..end)?, after))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let four = bytes.get(at..)?.first_chunk()?;
    Some(u32::from_le_bytes(*four))
}

fn after(bytes: &[u8], mark: [u8; 4]) -> Option<&[u8]> {
    let at = bytes.windows(4).position(|w| w == mark)?;
    bytes.get(at + 4..)
}

fn param(name: &str, value: impl ToString) -> Node {
    Node::new("param").with("name", name).with("value", value)
}

fn length(value: u32) -> String {
    format!("{}mm", millimetres(value.into()))
}

fn rules(content: &[u8]) -> Option<Node> {
    let values = after(content, RULES_START)?;
    let mut texts = content.split(|b| *b == 0);
    let name = texts.next().map(crate::text::decode).unwrap_or_default();
    let description = texts.next().map(crate::text::decode).unwrap_or_default();
    let layers = texts.next().map(crate::text::decode).unwrap_or_default();
    let mut found = Node::new("designrules")
        .with("name", name)
        .with_child(super::shapes::description(&description))
        .with_child(param("layerSetup", layers));
    let mut at = 0;
    for (name, value) in RULE_VALUES {
        let word = u32_at(values, at)?;
        let (text, width) = match value {
            Value::Length => (length(word), 4),
            Value::Number => (word.cast_signed().to_string(), 4),
            Value::Ratio => {
                let eight = values.get(at..)?.first_chunk()?;
                (f64::from_le_bytes(*eight).to_string(), 8)
            }
        };
        at += width;
        if !name.is_empty() {
            found.children.push(param(name, text));
        }
    }
    let elongation = values.get(ELONGATION..)?.first_chunk::<2>()?;
    found
        .children
        .push(param("srMaxRoundness", length(u32_at(values, at)?)));
    found
        .children
        .push(param("psElongationLong", elongation[0]));
    found
        .children
        .push(param("psElongationOffset", elongation[1]));
    let row = |from: usize, count: usize| {
        let items = (0..count).filter_map(|i| u32_at(values, from + 4 * i));
        items.map(length).collect::<Vec<_>>().join(" ")
    };
    let between = COPPER + 4 * COPPER_LAYERS;
    found
        .children
        .push(param("mtCopper", row(COPPER, COPPER_LAYERS)));
    found
        .children
        .push(param("mtIsolate", row(between, COPPER_LAYERS - 1)));
    Some(found)
}

/// A net class. One without a name is only a free place in the list.
fn class(content: &[u8]) -> Option<Node> {
    let name = crate::text::decode(until_zero(content));
    let name_end = content.iter().position(|b| *b == 0)?;
    let values = after(content, CLASS_START)?;
    let number = u32_at(content, name_end + 1)?;
    let (width, drill) = (u32_at(values, 0)?, u32_at(values, 4)?);
    if name.is_empty() {
        return None;
    }
    let mut class = Node::new("class")
        .with("number", number)
        .with("name", name)
        .with("width", millimetres(width.into()))
        .with("drill", millimetres(drill.into()));
    // The last 4 bytes mark the end.
    let last = values.len().checked_sub(4)?;
    let clearances = values.get(8..last)?.as_chunks::<4>().0;
    for (to, clearance) in clearances.iter().enumerate() {
        let clearance = u32::from_le_bytes(*clearance);
        if clearance > 0 {
            class.children.push(
                Node::new("clearance")
                    .with("class", to)
                    .with("value", millimetres(clearance.into())),
            );
        }
    }
    Some(class)
}
