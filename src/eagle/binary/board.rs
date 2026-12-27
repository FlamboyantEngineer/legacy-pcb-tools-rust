//! Boards: elements refer to libraries and packages by number, and signals to elements and pads.

use super::library::{board_library, package_names, pad_name};
use super::records::{Kind, Record};
use super::shapes::{
    at_position, drawing, is_smashed, item, millimetres, name_and_value, named, part_texts,
    rotation, unique_names,
};
use super::trailer::Trailer;
use crate::eagle::tree::Node;

/// A part of the board, as signals refer to it.
struct Element<'r> {
    name: &'r str,
    /// The names of the pads and SMDs of its package.
    pads: Vec<&'r str>,
}

struct Library<'r, 'a> {
    name: String,
    packages: Vec<&'r Record<'a>>,
    package_names: Vec<String>,
}

/// The element `board`.
pub(super) fn board(record: &Record<'_>, trailer: &Trailer<'_>) -> Node {
    let [libraries, plain, elements, signals] = [0, 1, 2, 3].map(|i| record.group(i));
    let names = unique_names(libraries.iter().map(|l| l.text(16)), "LIBRARY");
    let known: Vec<_> = libraries
        .iter()
        .zip(names)
        .map(|(library, name)| {
            let packages: Vec<_> = library.all(Kind::Package).collect();
            Library {
                name,
                package_names: package_names(&packages),
                packages,
            }
        })
        .collect();
    let placed: Vec<_> = elements.iter().map(|e| place(e, &known)).collect();
    let attributes = plain.iter().filter(|r| r.kind == Some(Kind::Attribute));
    let list = |name: &str, nodes: Vec<Node>| Node::new(name).with_children(nodes);
    let libraries = libraries.iter().zip(&known);
    // Signals that lost all their pads and wires stay in the list of the file.
    let used = signals.iter().filter(|s| !s.group(0).is_empty());
    Node::new("board")
        .with_child(list("plain", plain.iter().filter_map(drawing).collect()))
        .with_child(list(
            "libraries",
            libraries.map(|(l, k)| board_library(l, &k.name)).collect(),
        ))
        .with_child(list("attributes", attributes.map(attribute).collect()))
        .with_child(list("classes", trailer.classes.clone()))
        .with_children(trailer.rules.clone())
        .with_child(list(
            "elements",
            elements.iter().map(|e| element(e, &known)).collect(),
        ))
        .with_child(list("signals", used.map(|s| signal(s, &placed)).collect()))
}

/// An attribute of the whole drawing.
pub(super) fn attribute(record: &Record<'_>) -> Node {
    let (name, value) = name_and_value(record.text(7));
    Node::new("attribute")
        .with("name", name)
        .with("value", value)
}

fn package_of<'r, 'a>(
    element: &Record<'_>,
    libraries: &'r [Library<'r, 'a>],
) -> Option<(&'r Record<'a>, &'r str)> {
    let library = item(libraries, element.u16_at(12))?;
    let number = element.u16_at(14);
    let name = item(&library.package_names, number)?;
    Some((item(&library.packages, number)?, name))
}

fn name_and_part<'r>(element: &'r Record<'_>) -> (&'r str, &'r str) {
    let names = element.all(Kind::ElementName).next();
    names.map_or(("", ""), |n| (n.text(2), n.text(10)))
}

fn place<'r>(element: &'r Record<'_>, libraries: &'r [Library<'r, '_>]) -> Element<'r> {
    let package = package_of(element, libraries);
    let shapes = package.into_iter().flat_map(|(p, _)| p.group(0));
    let pads = shapes.filter(|r| matches!(r.kind, Some(Kind::Pad | Kind::Smd)));
    Element {
        name: name_and_part(element).0,
        pads: pads.map(pad_name).collect(),
    }
}

fn element(record: &Record<'_>, libraries: &[Library<'_, '_>]) -> Node {
    let (name, value) = name_and_part(record);
    let library = item(libraries, record.u16_at(12));
    let package = package_of(record, libraries);
    let node = Node::new("element")
        .with("name", name)
        .with("library", library.map_or("", |l| l.name.as_str()))
        .with("package", package.map_or("", |(_, name)| name))
        .with("value", value);
    at_position(node, record)
        .with_some("smashed", is_smashed(record).then_some("yes"))
        .with_some("rot", rotation(record.u16_at(16)))
        .with_children(part_texts(record))
}

fn signal(record: &Record<'_>, elements: &[Element<'_>]) -> Node {
    let class = record.byte(13) & 15;
    let hidden = record.byte(12) & 2 != 0;
    let inside = record.group(0).iter().filter_map(|r| match r.kind? {
        Kind::ContactRef => contact(r, elements),
        Kind::Via => Some(via(r)),
        _ => drawing(r),
    });
    Node::new("signal")
        .with("name", record.text(16))
        .with_some("class", (class != 0).then_some(class))
        .with_some("airwireshidden", hidden.then_some("yes"))
        .with_children(inside)
}

fn contact(record: &Record<'_>, elements: &[Element<'_>]) -> Option<Node> {
    let element = item(elements, record.u16_at(4))?;
    let pad = item(&element.pads, record.u16_at(6))?;
    let node = Node::new("contactref").with("element", element.name);
    Some(node.with("pad", pad))
}

/// A via. One byte has the first layer in its low half and the last one in its high half, counted from 0.
fn via(record: &Record<'_>) -> Node {
    let layers = record.byte(16);
    let diameter = record.doubled(14);
    let shapes = ["square", "round", "octagon"];
    at_position(Node::new("via"), record)
        .with(
            "extent",
            format!("{}-{}", (layers & 15) + 1, (layers >> 4) + 1),
        )
        .with("drill", millimetres(record.doubled(12)))
        .with_some("diameter", (diameter != 0).then(|| millimetres(diameter)))
        .with_some("shape", named(&shapes, record.byte(2), "round"))
        .with_some("alwaysstop", (record.byte(17) & 1 != 0).then_some("yes"))
}
