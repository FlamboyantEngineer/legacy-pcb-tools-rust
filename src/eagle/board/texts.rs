//! Texts, with what their placeholders stand for.

use std::collections::BTreeMap;

use ecad_model::board::{BoardText, TextRole};
use ecad_model::geometry::{HAlign, Text, TextMetrics, TextStyle, VAlign, normalize_degrees};
use ecad_model::layer::Layer;

use super::builder::{Builder, Owner};
use super::layers::Place;
use super::turn::Turn;
use super::values::{coordinate, length, number, point};
use crate::eagle::tree::Node;

/// The width of the lines of a text without the attribute `ratio`, in percent of its size.
const USUAL_RATIO: f64 = 8.0;
/// The distance between lines without the attribute `distance`, in percent of the size.
const USUAL_DISTANCE: f64 = 50.0;
/// The distance from one line of text to the next in the model, as a part of the height.
const MODEL_LINE_PITCH: f64 = 1.61;

/// What placeholders in texts can stand for, by their names without the `>`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Drawing<'a> {
    /// The name of the file without its extension.
    pub name: &'a str,
    /// The attributes of the whole drawing.
    pub attributes: &'a BTreeMap<String, String>,
    /// All texts have the font of lines.
    pub only_vector_font: bool,
}

impl<'a> Drawing<'a> {
    /// What the drawing says of a name in capitals.
    pub fn value_of(&self, name: &str) -> Option<&'a str> {
        let own = (name == "DRAWING_NAME").then_some(self.name);
        attribute(self.attributes, name).or(own)
    }
}

/// The attributes in a list of elements `attribute`.
pub(super) fn attributes<'n>(nodes: impl Iterator<Item = &'n Node>) -> BTreeMap<String, String> {
    let pair = |a: &Node| {
        let value = a.attr("value").unwrap_or_default();
        Some((a.attr("name")?.to_owned(), value.to_owned()))
    };
    nodes.filter_map(pair).collect()
}

/// A placeholder uses capitals. Keep the original spelling in component properties.
fn attribute<'a>(all: &'a BTreeMap<String, String>, name: &str) -> Option<&'a str> {
    let found = all.get(name).or_else(|| {
        let mut items = all.iter();
        let (_, value) = items.find(|(key, _)| key.eq_ignore_ascii_case(name))?;
        Some(value)
    });
    found.map(String::as_str)
}

/// The names that the texts of a part can refer to.
#[derive(Debug, Clone, Copy)]
pub(super) struct Part<'a> {
    pub name: &'a str,
    pub value: &'a str,
    pub attributes: &'a BTreeMap<String, String>,
}

impl Part<'_> {
    pub fn value_of(&self, name: &str) -> Option<(&str, TextRole)> {
        match name {
            "NAME" => Some((self.name, TextRole::Designator)),
            "VALUE" => Some((self.value, TextRole::Value)),
            _ => {
                let value = attribute(self.attributes, name)?;
                Some((value, TextRole::Plain))
            }
        }
    }
}

/// The name that a text consists of, if it is a placeholder such as `>NAME`.
pub(super) fn placeholder(text: &str) -> Option<String> {
    let name = text.trim().strip_prefix('>')?;
    let is_name = !name.is_empty() && !name.contains(char::is_whitespace);
    is_name.then(|| name.to_uppercase())
}

impl Builder<'_> {
    /// A text of the board or of a part. A placeholder shows what it stands for.
    pub fn text(&mut self, node: &Node, part: Option<&Part<'_>>, owner: &Owner) {
        let Some(name) = placeholder(&node.text) else {
            self.write(node, &node.text, TextRole::Plain, owner);
            return;
        };
        let of_part = part.and_then(|p| p.value_of(&name));
        if let Some((value, role)) = of_part {
            self.write(node, value, role, owner);
        } else if let Some(value) = self.drawing.value_of(&name) {
            self.write(node, value, TextRole::Plain, owner);
        } else {
            self.inform(
                "text-without-value",
                "A text that stands for a value was left out, because the file does not have the value.",
                format!(">{name}"),
            );
        }
    }

    /// Writes `content` where `node` says, in its font.
    pub fn write(&mut self, node: &Node, content: &str, role: TextRole, owner: &Owner) {
        let content = content.trim_end();
        if content.is_empty() {
            return;
        }
        let layer = match self.place(node, owner) {
            Some(Place::Copper(layer) | Place::Drawing(layer)) => layer,
            Some(Place::Edge) => Layer::BoardOutline,
            Some(Place::Restrict(..)) => Layer::KeepOut,
            Some(Place::Airwire | Place::Missing) | None => return,
        };
        let turn = Turn::of(node.attr("rot")).inside(owner.frame.turn);
        let (rotation, style) = style(node, turn, self.drawing.only_vector_font);
        self.board.texts.push(BoardText {
            layer,
            text: Text {
                text: content.to_owned(),
                position: owner.frame.point(point(node, "x", "y")),
                rotation,
                style,
                visible: true,
            },
            role,
            component: owner.component,
            knockout: false,
            frame: None,
            id: None,
        });
    }
}

/// The angle and the look of a text. One that would be upside down is turned about its own middle.
fn style(node: &Node, turn: Turn, only_vector_font: bool) -> (f64, TextStyle) {
    let size = length(node, "size").unwrap_or_default().max(0);
    let ratio = number(node, "ratio").unwrap_or(USUAL_RATIO);
    let font = match node.attr("font") {
        _ if only_vector_font => None,
        Some("vector") => None,
        Some("fixed") => Some("Courier New"),
        _ => Some("Arial"),
    };
    let is_vector = font.is_none();
    let thickness = if is_vector {
        coordinate(size as f64 * ratio.clamp(0.0, 100.0) / 100.0)
    } else {
        0
    };
    // The size of a text of lines is from the outside of the lowest line to that of the highest.
    let height = size - thickness;
    let distance = number(node, "distance").unwrap_or(USUAL_DISTANCE);
    let pitch = size as f64 * (100.0 + distance.clamp(0.0, 1000.0)) / 100.0;
    let (h_align, v_align) = alignment(node.attr("align"));
    let flipped = turn.is_upside_down();
    let style = TextStyle {
        height,
        thickness,
        font: font.map(str::to_owned),
        h_align: if flipped { across(h_align) } else { h_align },
        v_align: if flipped { over(v_align) } else { v_align },
        mirrored: turn.mirrored,
        metrics: TextMetrics::Altium,
        line_spacing: if height > 0 {
            pitch / (height as f64 * MODEL_LINE_PITCH)
        } else {
            1.0
        },
        ..TextStyle::default()
    };
    let half = if flipped { 180.0 } else { 0.0 };
    (normalize_degrees(turn.degrees + half), style)
}

/// An alignment such as `center-left`. A text without one starts at its lower left corner.
fn alignment(align: Option<&str>) -> (HAlign, VAlign) {
    let align = align.unwrap_or("bottom-left");
    let h_align = if align.contains("left") {
        HAlign::Left
    } else if align.contains("right") {
        HAlign::Right
    } else {
        HAlign::Center
    };
    let v_align = if align.contains("bottom") {
        VAlign::Bottom
    } else if align.contains("top") {
        VAlign::Top
    } else {
        VAlign::Middle
    };
    (h_align, v_align)
}

fn across(align: HAlign) -> HAlign {
    match align {
        HAlign::Left => HAlign::Right,
        HAlign::Center => HAlign::Center,
        HAlign::Right => HAlign::Left,
    }
}

fn over(align: VAlign) -> VAlign {
    match align {
        VAlign::Top => VAlign::Bottom,
        VAlign::Middle => VAlign::Middle,
        VAlign::Bottom => VAlign::Top,
    }
}
