//! The libraries inside a file, and what a part takes from them.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::eagle::budget::{Budget, size};
use crate::eagle::tree::Node;

/// One library: its symbols and its device sets by name.
#[derive(Debug)]
pub(super) struct Library<'a> {
    pub name: &'a str,
    /// With the number of elements that each takes to draw.
    symbols: HashMap<&'a str, (&'a Node, usize)>,
    pub device_sets: Vec<&'a Node>,
    by_name: HashMap<&'a str, &'a Node>,
}

/// The elements of a list by their name. Of two with one name the first counts.
fn named<'a>(library: &'a Node, list: &str) -> HashMap<&'a str, &'a Node> {
    let mut found = HashMap::new();
    for node in library.list(list) {
        found.entry(name(node)).or_insert(node);
    }
    found
}

pub(super) fn name(node: &Node) -> &str {
    node.attr("name").unwrap_or_default()
}

impl<'a> Library<'a> {
    pub fn of(node: &'a Node) -> Self {
        Self {
            name: name(node),
            symbols: named(node, "symbols")
                .into_iter()
                .map(|(name, symbol)| (name, (symbol, size(symbol))))
                .collect(),
            device_sets: node.list("devicesets").collect(),
            by_name: named(node, "devicesets"),
        }
    }

    pub fn symbol(&self, name: &str) -> Option<&'a Node> {
        self.symbols.get(name).map(|(node, _)| *node)
    }

    /// How many elements the symbol of a gate takes to draw.
    pub fn size(&self, gate: &Node) -> usize {
        let symbol = gate.attr("symbol").and_then(|s| self.symbols.get(s));
        symbol.map_or(0, |(_, size)| *size)
    }

    /// The symbols that no gate uses, by name.
    pub fn lone_symbols(&self) -> BTreeMap<&'a str, &'a Node> {
        let gates = self.device_sets.iter().flat_map(|d| d.list("gates"));
        let used: HashSet<&str> = gates.filter_map(|g| g.attr("symbol")).collect();
        let symbols = self
            .symbols
            .iter()
            .filter(|(name, _)| !used.contains(*name));
        symbols.map(|(name, (node, _))| (*name, *node)).collect()
    }
}

/// The libraries of a schematic. Managed ones can share a name and differ by their `urn`.
#[derive(Debug)]
pub(super) struct Libraries<'a> {
    list: Vec<Library<'a>>,
    by_key: HashMap<(&'a str, &'a str), usize>,
    by_name: HashMap<&'a str, usize>,
    budget: &'a Budget,
}

impl<'a> Libraries<'a> {
    pub fn of(schematic: &'a Node, budget: &'a Budget) -> Self {
        let mut found = Self {
            list: Vec::new(),
            by_key: HashMap::new(),
            by_name: HashMap::new(),
            budget,
        };
        for node in schematic.list("libraries") {
            let index = found.list.len();
            let library = Library::of(node);
            let urn = node.attr("urn").unwrap_or_default();
            found.by_key.entry((library.name, urn)).or_insert(index);
            found.by_name.entry(library.name).or_insert(index);
            found.list.push(library);
        }
        found
    }

    fn find(&self, part: &Node) -> Option<&Library<'a>> {
        let name = part.attr("library").unwrap_or_default();
        let urn = part.attr("library_urn").unwrap_or_default();
        let exact = self.by_key.get(&(name, urn));
        let index = exact.or_else(|| self.by_name.get(name))?;
        self.list.get(*index)
    }
}

/// A device set in one of its packages.
#[derive(Debug, Clone)]
pub(super) struct Device<'a> {
    pub set: &'a Node,
    pub node: &'a Node,
    /// The pads by gate and pin.
    pads: HashMap<&'a str, HashMap<&'a str, Vec<&'a str>>>,
}

impl<'a> Device<'a> {
    pub fn of(set: &'a Node, node: &'a Node) -> Self {
        let mut pads: HashMap<_, HashMap<_, Vec<&str>>> = HashMap::new();
        for connect in node.list("connects") {
            let of = |name| connect.attr(name).unwrap_or_default();
            let names = of("pad").split_whitespace();
            pads.entry(of("gate"))
                .or_default()
                .entry(of("pin"))
                .or_default()
                .extend(names);
        }
        Self { set, node, pads }
    }

    pub fn package(&self) -> Option<&'a str> {
        self.node.attr("package").filter(|p| !p.is_empty())
    }

    pub fn pads(&self, gate: &str, pin: &str) -> &[&'a str] {
        let pads = self.pads.get(gate).and_then(|pins| pins.get(pin));
        pads.map_or(&[], Vec::as_slice)
    }

    /// Whether every pin goes to the same pads as in another package.
    pub fn same_pads(&self, other: &Self) -> bool {
        self.pads == other.pads
    }

    pub fn gates(&self) -> impl Iterator<Item = &'a Node> + use<'a> {
        self.set.list("gates")
    }

    /// The attributes of a technology by their name in capitals.
    pub fn attributes(&self, technology: &str) -> BTreeMap<String, String> {
        let mut technologies = self.node.list("technologies");
        let found = technologies.find(|t| name(t) == technology);
        let list = found.into_iter().flat_map(|t| t.all("attribute"));
        attributes(list)
    }

    /// The name of the device: that of its set, with the technology for `*` and the package variant for `?`, which stand
    /// at the end when the name has none.
    pub fn full_name(&self, technology: &str) -> String {
        full_name(name(self.set), name(self.node), technology)
    }
}

/// See [`Device::full_name`].
pub(in crate::eagle) fn full_name(set: &str, device: &str, technology: &str) -> String {
    let mut full = set.to_owned();
    match (full.contains('*'), full.contains('?')) {
        (true, true) => {}
        (true, false) => full.push('?'),
        (false, true) => full.push('*'),
        (false, false) => full.push_str("*?"),
    }
    full.replace('*', technology).replace('?', device)
}

/// The values of attribute elements by their name in capitals, since EAGLE does not tell letter cases apart.
pub(super) fn attributes<'a>(list: impl Iterator<Item = &'a Node>) -> BTreeMap<String, String> {
    let entry = |a: &Node| Some((name(a).to_uppercase(), a.attr("value")?.to_owned()));
    list.filter_map(entry).collect()
}

/// A part of the part list with all that is known about it.
#[derive(Debug)]
pub(super) struct Part<'a> {
    pub library: &'a str,
    pub device: Device<'a>,
    /// The name of the device with its package variant and technology.
    pub full_name: String,
    /// The symbol of each gate, in the order of the device set. None when the library lacks it.
    pub symbols: Vec<Option<&'a Node>>,
    pub value: String,
    pub attributes: BTreeMap<String, String>,
    /// How many elements each gate has, in the order of the device set.
    sizes: Vec<usize>,
}

impl<'a> Part<'a> {
    /// Finds what the part is. None when its library does not have it, or the budget is spent.
    pub fn of(part: &'a Node, libraries: &Libraries<'a>) -> Option<Self> {
        let library = libraries.find(part)?;
        let set = *library.by_name.get(part.attr("deviceset")?)?;
        let variant = part.attr("device").unwrap_or_default();
        let node = set.list("devices").find(|d| name(d) == variant)?;
        let connects = node.list("connects").count();
        let gates = set.list("gates").count();
        if !libraries.budget.take(1 + connects + gates) {
            return None;
        }
        let device = Device::of(set, node);
        let technology = part.attr("technology").unwrap_or_default();
        let mut all = device.attributes(technology);
        all.extend(attributes(part.all("attribute")));
        let full_name = device.full_name(technology);
        let value = match part.attr("value") {
            Some(value) => value.to_owned(),
            // The user has not given the value that this device waits for.
            None if set.attr("uservalue") == Some("yes") => String::new(),
            None => full_name.clone(),
        };
        let symbol = |g: &Node| library.symbol(g.attr("symbol")?);
        let symbols: Vec<_> = device.gates().map(symbol).collect();
        Some(Self {
            library: library.name,
            sizes: device.gates().map(|g| library.size(g)).collect(),
            symbols,
            device,
            full_name,
            value,
            attributes: all,
        })
    }

    /// How many elements an instance of the gate makes. That on which the part is first shown has the pins of all gates.
    pub fn size(&self, gate: usize, is_host: bool) -> usize {
        let drawn = if is_host {
            self.sizes.iter().sum()
        } else {
            self.sizes.get(gate).copied().unwrap_or_default()
        };
        drawn + self.sizes.len() + self.attributes.len()
    }

    /// Whether the part only names a net: it has no package, and a pin that supplies one.
    pub fn is_supply(&self) -> bool {
        let pins = self.symbols.iter().flatten().flat_map(|s| s.all("pin"));
        self.device.package().is_none() && supplies(pins)
    }
}

/// Whether one of the pins supplies a net with its name.
pub(super) fn supplies<'a>(mut pins: impl Iterator<Item = &'a Node>) -> bool {
    pins.any(|p| p.attr("direction") == Some("sup"))
}

/// Most letters of a description that are kept.
const LONGEST_DESCRIPTION: usize = 1_000;

/// The first line of a description, without its HTML.
pub(super) fn description(node: &Node) -> Option<String> {
    let html = &node.child("description")?.text;
    let mut text = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                text.push(' ');
            }
            _ if in_tag => {}
            _ => text.push(c),
        }
    }
    let words = |line: &str| line.split_whitespace().collect::<Vec<_>>().join(" ");
    let first = text.lines().map(words).find(|line| !line.is_empty())?;
    Some(first.chars().take(LONGEST_DESCRIPTION).collect())
}

#[cfg(test)]
mod tests {
    use super::{Device, Node, description};
    use crate::eagle::tree::parse;

    fn full_name(set: &str, device: &str, technology: &str) -> String {
        let named = |name: &str| Node {
            attrs: vec![("name".to_owned(), name.to_owned())],
            ..Node::default()
        };
        let (set, device) = (named(set), named(device));
        Device::of(&set, &device).full_name(technology)
    }

    #[test]
    fn a_device_name_is_made_of_its_parts() {
        // LG-ESCH-2.4
        assert_eq!(full_name("74*00?", "D", "LS"), "74LS00D");
        assert_eq!(full_name("NE555", "-SO8", ""), "NE555-SO8");
        assert_eq!(full_name("CY7C1019CV33", "VC", "-12"), "CY7C1019CV33-12VC");
        assert_eq!(full_name("LM*", "T", "317"), "LM317T");
    }

    #[test]
    fn a_description_is_its_first_line_without_tags() {
        // LG-ESCH-2.5
        let xml = "<a><description>&lt;b&gt;Quad  NAND&lt;/b&gt;&lt;p&gt;\n more</description></a>";
        let node = parse(xml.as_bytes()).unwrap();
        assert_eq!(description(&node).as_deref(), Some("Quad NAND"));
    }
}
