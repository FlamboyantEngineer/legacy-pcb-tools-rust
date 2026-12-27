//! Texts of the board and labels of its parts.

use ecad_model::Layer;
use ecad_model::board::{BoardText, ComponentId, TextRole};
use ecad_model::geometry::normalize_degrees;
use ecad_model::geometry::{HAlign, VAlign};

use super::Builder;
use super::pads::Frame;
use crate::pads::layout::ascii::{Named, label_of};
use crate::pads::layout::model::{Decal, Label, Part, PartType, Text};

/// What the labels of a part can show.
pub(super) struct Shown<'a> {
    pub part: &'a Part,
    pub decal: Option<&'a Decal>,
    pub kind: Option<&'a PartType>,
}

impl<'a> Shown<'a> {
    /// The value of an attribute: that of the part, or else of its type or decal.
    pub fn attribute(&self, name: &str) -> Option<&'a str> {
        let of_kind = || self.kind.and_then(|k| k.attributes.get(name));
        let of_decal = || self.decal.and_then(|d| d.attributes.get(name));
        let found = self.part.attributes.get(name);
        found.or_else(of_kind).or_else(of_decal).map(String::as_str)
    }
}

impl Builder {
    /// A text of the board.
    pub fn text(&mut self, text: &Text) {
        let layer = self.layers.of(text.level);
        self.board.texts.push(BoardText::new(
            layer,
            ecad_model::geometry::Text {
                text: text.content.clone(),
                position: text.at,
                rotation: normalize_degrees(text.rotation),
                style: text.style(false),
                visible: true,
            },
        ));
    }

    /// A text of a decal.
    pub fn decal_text(&mut self, text: &Text, frame: Frame, component: ComponentId) {
        let placed = placed(text, frame, text.content.clone());
        let layer = self.layers.of_part(text.level, frame.bottom);
        self.board.texts.push(BoardText {
            component: Some(component),
            ..BoardText::new(layer, placed)
        });
    }

    /// The labels of a part: those of its own, or of its decal when it has none.
    pub fn labels(&mut self, shown: &Shown<'_>, frame: Frame, component: ComponentId) {
        for label in &shown.part.labels {
            let (role, value, name) = match label_of(label) {
                Named::Reference => (
                    TextRole::Designator,
                    Some(shown.part.name.as_str()),
                    "Ref.Des.",
                ),
                Named::Type => (TextRole::Value, Some(shown.part.kind.as_str()), "Part Type"),
                Named::Attribute(name) => {
                    let role = if name.eq_ignore_ascii_case("value") {
                        TextRole::Value
                    } else {
                        TextRole::Plain
                    };
                    (role, shown.attribute(name), name)
                }
            };
            let content = match (label.value, label.name) {
                (true, true) => format!("{name} = {}", value.unwrap_or_default()),
                (false, true) => name.to_owned(),
                (_, false) => value.unwrap_or_default().to_owned(),
            };
            // A decal of a library has no part to take the text from, so its labels show what they are for.
            let content = if content.is_empty() && shown.part.name.is_empty() {
                label.text.content.clone()
            } else {
                content
            };
            if content.is_empty() {
                continue;
            }
            let (layer, text) = self.label(label, frame, content);
            self.board.texts.push(BoardText {
                role,
                component: Some(component),
                ..BoardText::new(layer, text)
            });
        }
    }

    fn label(
        &self,
        label: &Label,
        frame: Frame,
        content: String,
    ) -> (Layer, ecad_model::geometry::Text) {
        let mut placed = placed(&label.text, frame, content);
        placed.visible = label.value || label.name;
        // A label of a part on the bottom that is mirrored itself names the layer that it is on.
        let as_seen = frame.bottom && label.text.mirrored;
        if as_seen {
            placed.style.mirrored = true;
        }
        let reference = label_of(label) == Named::Reference;
        let bottom = frame.bottom && !as_seen;
        let layer = self.layers.of_label(label.text.level, bottom, reference);
        if label.upright {
            turn_upright(&mut placed);
        }
        (layer, placed)
    }
}

/// A text of a decal at its place on the board.
fn placed(text: &Text, frame: Frame, content: String) -> ecad_model::geometry::Text {
    let turned = frame.rotation + text.rotation;
    ecad_model::geometry::Text {
        text: content,
        position: frame.point(text.at),
        rotation: normalize_degrees(if frame.bottom { -turned } else { turned }),
        style: text.style(frame.bottom),
        visible: true,
    }
}

/// Turns a text that would be read upside down.
fn turn_upright(text: &mut ecad_model::geometry::Text) {
    let seen = if text.style.mirrored {
        -text.rotation
    } else {
        text.rotation
    };
    let seen = normalize_degrees(seen);
    if seen > 90.01 && seen < 270.01 {
        text.rotation = normalize_degrees(text.rotation + 180.0);
        text.style.h_align = match text.style.h_align {
            HAlign::Left => HAlign::Right,
            HAlign::Center => HAlign::Center,
            HAlign::Right => HAlign::Left,
        };
        text.style.v_align = match text.style.v_align {
            VAlign::Top => VAlign::Bottom,
            VAlign::Middle => VAlign::Middle,
            VAlign::Bottom => VAlign::Top,
        };
    }
}
