//! What a schematic and each of its modules hold, and how the names inside a module read from outside.

use std::collections::{HashMap, HashSet};

use super::library::{Libraries, Part, name};
use super::values::untagged;
use crate::eagle::budget::size;
use crate::eagle::tree::Node;

/// The schematic or a module: its parts and what its sheets say about them.
#[derive(Debug)]
pub(super) struct Definition<'a> {
    pub node: &'a Node,
    /// By name in capitals. None when the library lacks the part.
    parts: HashMap<String, Option<Part<'a>>>,
    /// The first instance of each part on the sheets, as the index of its sheet and its place in the list there.
    hosts: HashMap<String, (usize, usize)>,
    /// The gates on the sheets, by part and gate.
    placed: HashSet<(String, &'a str)>,
    /// The pins that a net lists, by part, gate and pin.
    wired: HashSet<(String, &'a str, &'a str)>,
    /// The nets at the ports of module instances, by instance and port.
    port_nets: HashMap<(&'a str, &'a str), &'a str>,
    /// The names of its own ports.
    ports: HashSet<&'a str>,
    /// How many elements the sheets have.
    pub size: usize,
}

fn attr<'a>(node: &'a Node, name: &str) -> &'a str {
    node.attr(name).unwrap_or_default()
}

/// The name that a part is found by. EAGLE does not tell letter cases apart.
pub(super) fn part_key(node: &Node, attribute: &str) -> String {
    attr(node, attribute).to_uppercase()
}

impl<'a> Definition<'a> {
    pub fn of(node: &'a Node, libraries: &Libraries<'a>) -> Self {
        let parts = node.list("parts");
        let mut found = Self {
            node,
            parts: parts
                .map(|p| (part_key(p, "name"), Part::of(p, libraries)))
                .collect(),
            hosts: HashMap::new(),
            placed: HashSet::new(),
            wired: HashSet::new(),
            port_nets: HashMap::new(),
            ports: node.list("ports").map(name).collect(),
            size: node.child("sheets").map_or(0, size),
        };
        for (s, sheet) in node.list("sheets").enumerate() {
            for (i, instance) in sheet.list("instances").enumerate() {
                let part = part_key(instance, "part");
                found.hosts.entry(part.clone()).or_insert((s, i));
                found.placed.insert((part, attr(instance, "gate")));
            }
            for net in sheet.list("nets") {
                found.add_net(net);
            }
        }
        found
    }

    fn add_net(&mut self, net: &'a Node) {
        for node in net.children.iter().flat_map(|segment| &segment.children) {
            match node.name.as_str() {
                "pinref" => {
                    let pin = (
                        part_key(node, "part"),
                        attr(node, "gate"),
                        attr(node, "pin"),
                    );
                    self.wired.insert(pin);
                }
                "portref" => {
                    let port = (attr(node, "moduleinst"), attr(node, "port"));
                    self.port_nets.entry(port).or_insert(name(net));
                }
                _ => {}
            }
        }
    }

    /// A part by its name in capitals.
    pub fn part(&self, key: &str) -> Option<&Part<'a>> {
        self.parts.get(key)?.as_ref()
    }

    /// Whether the part is first shown by this instance.
    pub fn is_host(&self, key: &str, sheet: usize, instance: usize) -> bool {
        self.hosts.get(key) == Some(&(sheet, instance))
    }

    pub fn is_placed(&self, key: &str, gate: &'a str) -> bool {
        self.placed.contains(&(key.to_owned(), gate))
    }

    /// The net that a power pin is on although no net lists it: the one with its name.
    pub fn implied_net<'n>(&self, key: &str, gate: &'n str, pin: &'n Node) -> Option<&'n str> {
        let listed = |full: &'n str| self.wired.contains(&(key.to_owned(), gate, full));
        let full = name(pin);
        (pin.attr("direction") == Some("pwr") && !listed(full)).then(|| untagged(full))
    }

    pub fn has_port(&self, net: &str) -> bool {
        self.ports.contains(net)
    }
}

/// Where a use of a module is, and with that how its names read in the whole design.
#[derive(Debug, Clone, Default)]
pub(super) struct Scope {
    /// The instances from the outside in, each followed by a colon. Empty for the schematic itself.
    pub path: String,
    /// In front of the names of parts.
    parts_path: String,
    /// Added to the numbers of the parts when it is not zero. The path of the instance is not in their names then.
    offset: u32,
    /// The names of the nets at the ports, from outside.
    ports: HashMap<String, String>,
}

impl Scope {
    pub fn is_module(&self) -> bool {
        !self.path.is_empty()
    }

    /// The name of a net in the whole design.
    pub fn net(&self, name: &str) -> String {
        let port = self.ports.get(name).cloned();
        port.unwrap_or_else(|| format!("{}{name}", self.path))
    }

    /// The name of a part in the whole design.
    pub fn part(&self, name: &str) -> String {
        if self.offset > 0 {
            let letters = name.trim_end_matches(|c: char| c.is_ascii_digit());
            let number: Option<u32> = name.get(letters.len()..).and_then(|n| n.parse().ok());
            if let Some(number) = number.and_then(|n| n.checked_add(self.offset)) {
                return format!("{}{letters}{number}", self.parts_path);
            }
            // Without a number only the path tells it from the same part in another instance.
            return format!("{}{name}", self.path);
        }
        format!("{}{name}", self.parts_path)
    }

    /// The scope of a module instance inside this one.
    pub fn inside(&self, outer: &Definition<'_>, instance: &Node, module: &Node) -> Self {
        let own = name(instance);
        let path = format!("{}{own}:", self.path);
        let port = |p: &Node| {
            let port = name(p);
            let net = outer.port_nets.get(&(own, port)).map(|net| self.net(net));
            let inner = net.unwrap_or_else(|| format!("{path}{port}"));
            (port.to_owned(), inner)
        };
        let offset: u32 = attr(instance, "offset").parse().unwrap_or_default();
        Self {
            ports: module.list("ports").map(port).collect(),
            parts_path: if offset > 0 {
                self.parts_path.clone()
            } else {
                // The whole path, since the names in an outer instance with an offset do not say which one it is.
                path.clone()
            },
            offset: if offset > 0 {
                offset.saturating_add(self.offset)
            } else {
                0
            },
            path,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Scope;

    #[test]
    fn names_in_a_module_read_from_outside() {
        // LG-ESCH-7.3
        let scope = Scope {
            path: "TOP:LEFT:".to_owned(),
            parts_path: "TOP:LEFT:".to_owned(),
            offset: 0,
            ports: [("VCC".to_owned(), "+5V".to_owned())].into(),
        };
        assert_eq!(scope.net("VCC"), "+5V");
        assert_eq!(scope.net("N$1"), "TOP:LEFT:N$1");
        assert_eq!(scope.part("R1"), "TOP:LEFT:R1");
        let numbered = Scope {
            offset: 300,
            parts_path: String::new(),
            ..scope
        };
        assert_eq!(numbered.part("U1"), "U301");
        assert_eq!(numbered.part("LOGO"), "TOP:LEFT:LOGO");
        assert_eq!(numbered.net("N$1"), "TOP:LEFT:N$1");
    }
}
