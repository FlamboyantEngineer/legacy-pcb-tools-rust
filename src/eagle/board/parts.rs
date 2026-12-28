//! The parts of a board: elements that place packages of its libraries.

use std::collections::{BTreeMap, HashMap};

use ecad_model::Variant;
use ecad_model::board::{Component, TextRole};
use ecad_model::layer::Side;

use super::builder::{Builder, Owner};
use super::texts::{Part, attributes, placeholder};
use super::turn::{Frame, Turn};
use super::values::{point, yes};
use crate::eagle::budget::size;
use crate::eagle::tree::Node;

/// The pads of the parts, by the names of the part and of the pad. A package can have several pads with one name.
pub(super) type PadIndex<'n> = HashMap<&'n str, HashMap<String, Vec<usize>>>;

/// A package, with the number of elements that it takes to draw.
type Package<'n> = (&'n Node, usize);

/// The packages of all libraries of a board.
#[derive(Debug, Default)]
pub(super) struct Packages<'n> {
    /// By the name of the library, its address when it is a managed one, and the name of the package.
    by_name: HashMap<(&'n str, &'n str, &'n str), Package<'n>>,
    /// By library and package when the requested address is not in the file.
    fallback: HashMap<(&'n str, &'n str), Package<'n>>,
    /// The names of 3D packages by their addresses.
    models: HashMap<&'n str, &'n str>,
}

impl<'n> Packages<'n> {
    pub fn new(board: &'n Node) -> Self {
        let mut packages = Self::default();
        for library in board.list("libraries") {
            let name = library.attr("name").unwrap_or_default();
            let address = library.attr("urn").unwrap_or_default();
            for package in library.list("packages") {
                let key = package.attr("name").unwrap_or_default();
                let package = (package, size(package));
                packages
                    .by_name
                    .entry((name, address, key))
                    .or_insert(package);
                packages.fallback.entry((name, key)).or_insert(package);
            }
            for model in library.list("packages3d") {
                if let (Some(address), Some(name)) = (model.attr("urn"), model.attr("name")) {
                    packages.models.insert(address, name);
                }
            }
        }
        packages
    }

    fn of(&self, element: &Node) -> Option<Package<'n>> {
        let part = |name| element.attr(name).unwrap_or_default();
        let (library, package) = (part("library"), part("package"));
        let managed = self.by_name.get(&(library, part("library_urn"), package));
        managed
            .or_else(|| self.fallback.get(&(library, package)))
            .copied()
    }
}

impl Builder<'_> {
    /// Places the parts.
    pub fn parts<'n>(&mut self, board: &'n Node) -> PadIndex<'n> {
        let packages = Packages::new(board);
        let mut index = PadIndex::new();
        for element in board.list("elements").filter(|e| e.name == "element") {
            let first = self.board.pads.len();
            self.part(element, &packages);
            let pads = self.board.pads.iter().enumerate().skip(first);
            let of_part = index
                .entry(element.attr("name").unwrap_or_default())
                .or_default();
            for (at, pad) in pads {
                of_part.entry(pad.number.clone()).or_default().push(at);
            }
        }
        index
    }

    fn part(&mut self, element: &Node, packages: &Packages<'_>) {
        let text = |name: &str| element.attr(name).unwrap_or_default();
        let own = attributes(element.all("attribute"));
        let part = Part {
            name: text("name"),
            value: text("value"),
            attributes: &own,
        };
        let frame = Frame {
            position: point(element, "x", "y"),
            turn: Turn::of(element.attr("rot")),
        };
        let known = packages.of(element);
        let package = known.filter(|(_, size)| self.budget.take(*size));
        let package = package.map(|(node, _)| node);
        let mut component = component(&part, &frame, package);
        text("package").clone_into(&mut component.footprint);
        component.library = Some(text("library").to_owned()).filter(|l| !l.is_empty());
        component.do_not_populate = !yes(element, "populate", true);
        let model = packages.models.get(text("package3d_urn"));
        let sources = [
            ("3D package", model.copied()),
            ("3D package address", element.attr("package3d_urn")),
            ("Library address", element.attr("library_urn")),
        ];
        for (name, value) in sources {
            if let Some(value) = value {
                component
                    .properties
                    .insert(name.to_owned(), value.to_owned());
            }
        }
        let owner = Owner {
            frame,
            component: Some(self.board.components.len()),
            net: None,
        };
        self.board.components.push(component);
        let is_smashed = yes(element, "smashed", false);
        match package {
            Some(package) => self.package(package, &part, is_smashed, &owner),
            // The note about the limit comes at the end.
            None if known.is_some() => {}
            None => self.warn(
                "package-missing",
                "A part has no pads, because its package is not in the file.",
                text("name"),
            ),
        }
        if is_smashed {
            let on_board = Owner {
                frame: Frame::default(),
                ..owner
            };
            for attribute in element.all("attribute") {
                self.moved_text(attribute, &part, &on_board);
            }
        }
    }

    /// Draws what is in a package. The texts of a smashed part that stand for something are not where the package has
    /// them.
    pub fn package(&mut self, package: &Node, part: &Part<'_>, is_smashed: bool, owner: &Owner) {
        for item in &package.children {
            match item.name.as_str() {
                "pad" => self.pad(item, owner),
                "smd" => self.smd(item, owner),
                "text" if is_smashed && self.is_moved(&item.text, part) => {}
                "dimension" => self.dimension(item, owner),
                "text" => self.text(item, Some(part), owner),
                _ => self.draw(item, owner),
            }
        }
    }

    /// Whether a smashed part has the text where its attributes say. What the drawing gives stays in its place.
    fn is_moved(&self, text: &str, part: &Part<'_>) -> bool {
        placeholder(text).is_some_and(|name| {
            part.value_of(&name).is_some() || self.drawing.value_of(&name).is_none()
        })
    }

    /// A text of a smashed part, with its place on the board.
    fn moved_text(&mut self, attribute: &Node, part: &Part<'_>, owner: &Owner) {
        let name = attribute.attr("name").unwrap_or_default();
        // An attribute without a place only has a value.
        let key = name.to_ascii_uppercase();
        let (Some((value, role)), Some(_)) = (part.value_of(&key), attribute.attr("layer")) else {
            return;
        };
        match attribute.attr("display") {
            Some("off") => {}
            Some("name") => self.write(attribute, name, TextRole::Plain, owner),
            Some("both") => self.write(attribute, &format!("{name} = {value}"), role, owner),
            _ => self.write(attribute, value, role, owner),
        }
    }
}

/// A part without what only a board says about it.
pub(super) fn component(part: &Part<'_>, frame: &Frame, package: Option<&Node>) -> Component {
    let mut properties: BTreeMap<_, _> = part.attributes.clone();
    // These two only have the place of the text.
    properties
        .retain(|key, _| !key.eq_ignore_ascii_case("NAME") && !key.eq_ignore_ascii_case("VALUE"));
    let description = package.and_then(|p| p.child("description"));
    if let Some(text) = description.map(|d| without_tags(&d.text))
        && !text.is_empty()
    {
        properties.insert("description".to_owned(), text);
    }
    Component {
        designator: part.name.to_owned(),
        value: part.value.to_owned(),
        position: frame.position,
        rotation: frame.turn.on_its_side(),
        side: if frame.turn.mirrored {
            Side::Bottom
        } else {
            Side::Top
        },
        properties,
        ..Component::default()
    }
}

/// The text of a description, which is HTML.
fn without_tags(html: &str) -> String {
    let mut text = String::new();
    for (index, piece) in html.split('<').enumerate() {
        let shown = match piece.split_once('>') {
            Some((_, after)) if index > 0 => after,
            _ if index > 0 => continue,
            _ => piece,
        };
        text.push_str(shown);
        text.push(' ');
    }
    let words: Vec<_> = text.split_whitespace().collect();
    words.join(" ")
}

/// The assembly variants of a board or a schematic, whose parts are in the list `parts`.
pub(in crate::eagle) fn variants(document: &Node, parts: &str) -> Vec<Variant> {
    let names = document.list("variantdefs").filter_map(|v| v.attr("name"));
    let mut variants: Vec<_> = names.map(Variant::new).collect();
    for part in document.list(parts) {
        let name = part.attr("name").unwrap_or_default();
        for change in part.all("variant") {
            let wanted = change.attr("name").unwrap_or_default();
            let Some(variant) = variants.iter_mut().find(|v| v.name == wanted) else {
                continue;
            };
            let changed = variant.part_mut(name);
            if !yes(change, "populate", true) {
                changed.dnp = Some(true);
            }
            if let Some(value) = change.attr("value") {
                changed.fields.insert("Value".to_owned(), value.to_owned());
            }
        }
    }
    variants
}
