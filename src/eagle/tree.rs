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
    /// The value of an attribute.
    pub fn attr(&self, name: &str) -> Option<&str> {
        let found = self.attrs.iter().find(|(n, _)| n == name)?;
        Some(&found.1)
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

/// Reads the XML.
pub(super) fn parse(bytes: &[u8]) -> Result<Node, Error> {
    let source = text::decode(bytes);
    let options = roxmltree::ParsingOptions {
        // Every EAGLE file names its document type.
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    let document = roxmltree::Document::parse_with_options(&source, options)
        .map_err(|e| Error::damaged(format!("the XML of the EAGLE file, {e}")))?;
    Ok(node(document.root_element()))
}

fn node(element: roxmltree::Node<'_, '_>) -> Node {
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
            .filter(roxmltree::Node::is_element)
            .map(node)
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
