//! The elements of an EAGLE file, whether it was XML or binary.

use crate::{Error, text};

/// One element.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Node {
    /// The name of the element, such as `wire`.
    pub name: String,
    /// The attributes in the order of the file.
    pub attrs: Vec<(String, String)>,
    /// The elements inside.
    pub children: Vec<Self>,
    /// The text inside, without that of the elements inside.
    pub text: String,
}

impl Node {
    /// An element without anything in it.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..Self::default()
        }
    }

    /// Adds an attribute.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "callers pass numbers and texts that they just made"
    )]
    pub fn with(mut self, name: &str, value: impl ToString) -> Self {
        self.attrs.push((name.to_owned(), value.to_string()));
        self
    }

    /// Adds an attribute, if it has a value.
    pub fn with_some(self, name: &str, value: Option<impl ToString>) -> Self {
        match value {
            Some(value) => self.with(name, value),
            None => self,
        }
    }

    /// Adds an element inside.
    pub fn with_child(mut self, child: Self) -> Self {
        self.children.push(child);
        self
    }

    /// Adds elements inside.
    pub fn with_children(mut self, children: impl IntoIterator<Item = Self>) -> Self {
        self.children.extend(children);
        self
    }

    /// Sets the text inside.
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    /// The value of an attribute.
    pub fn attr(&self, name: &str) -> Option<&str> {
        let found = self.attrs.iter().find(|(n, _)| n == name)?;
        Some(&found.1)
    }

    /// A finite number in an attribute.
    pub fn number(&self, name: &str) -> Option<f64> {
        let value: f64 = self.attr(name)?.trim().parse().ok()?;
        value.is_finite().then_some(value)
    }

    /// The first element inside with this name.
    pub fn child(&self, name: &str) -> Option<&Self> {
        self.children.iter().find(|c| c.name == name)
    }

    /// All elements inside with this name.
    pub fn all(&self, name: &str) -> impl Iterator<Item = &Self> {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// The elements of a list such as `<signals>`. None when the list is not there.
    pub fn list(&self, name: &str) -> impl Iterator<Item = &Self> {
        self.child(name).into_iter().flat_map(|c| c.children.iter())
    }
}

/// The document for identifying the kind or reading the drawing.
pub(super) fn document(source: &str) -> Result<roxmltree::Document<'_>, Error> {
    let options = roxmltree::ParsingOptions {
        // Every EAGLE file names its document type.
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    roxmltree::Document::parse_with_options(source, options)
        .map_err(|e| Error::damaged(format!("the XML of the EAGLE file, {e}")))
}

/// Reads the XML.
pub(super) fn parse(bytes: &[u8]) -> Result<Node, Error> {
    let source = text::borrow_or_decode(bytes);
    Ok(node(document(&source)?.root_element(), 0))
}

/// Elements deeper than this are left out. A file of EAGLE has 11 levels.
const DEEPEST: usize = 32;

fn node(element: roxmltree::Node<'_, '_>, depth: usize) -> Node {
    let attrs = element.attributes();
    let text = element.children().filter(roxmltree::Node::is_text);
    Node {
        name: element.tag_name().name().to_owned(),
        attrs: attrs
            .map(|a| (a.name().to_owned(), a.value().to_owned()))
            .collect(),
        text: text.filter_map(|t| t.text()).collect(),
        children: element
            .children()
            .filter(|c| c.is_element() && depth < DEEPEST)
            .map(|c| node(c, depth + 1))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn xml_becomes_a_tree() {
        // LG-EAGLE-1.1
        let xml = "<?xml version=\"1.0\"?><!DOCTYPE eagle SYSTEM \"eagle.dtd\">\
                   <eagle version=\"9\"><list><wire x1=\"1\"/><text>a &amp; b</text></list></eagle>";
        let root = parse(xml.as_bytes()).unwrap();
        assert_eq!(root.attr("version"), Some("9"));
        let list: Vec<_> = root.list("list").collect();
        assert_eq!(list[0].attr("x1"), Some("1"));
        assert_eq!(list[1].text, "a & b");
    }
}
