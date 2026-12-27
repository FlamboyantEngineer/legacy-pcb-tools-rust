//! Signals: the nets of a board with their wires, vias and pours.

use std::collections::{HashMap, HashSet};

use super::builder::{Builder, Owner};
use super::parts::PadIndex;
use super::turn::Frame;
use crate::eagle::tree::Node;

impl Builder<'_> {
    /// Adds the signals and joins the pads to them.
    pub fn signals(&mut self, board: &Node, pads: &PadIndex<'_>) {
        let names: HashSet<_> = board
            .list("signals")
            .filter_map(|s| s.attr("name"))
            .collect();
        let classes: HashMap<_, _> = board
            .list("classes")
            .filter_map(|c| Some((c.attr("number")?, c.attr("name")?)))
            .filter(|(_, name)| !name.is_empty())
            .collect();
        // Some old files have signals without a name. They get one as EAGLE gives them.
        let mut free = (1..).map(|n: u32| format!("N${n}"));
        let mut free_name = || free.find(|n| !names.contains(n.as_str()));
        for signal in board.list("signals").filter(|s| s.name == "signal") {
            let name = signal.attr("name").filter(|n| !n.is_empty());
            let name = name.map(str::to_owned).or_else(&mut free_name);
            let Some(net) = self.nets.intern(&mut self.board, &name.unwrap_or_default()) else {
                continue;
            };
            let class = classes.get(signal.attr("class").unwrap_or("0"));
            if let (Some(net), Some(class)) = (self.board.nets.get_mut(net), class) {
                net.class = Some((*class).to_owned());
                net.classes = vec![(*class).to_owned()];
            }
            let owner = Owner {
                frame: Frame::default(),
                component: None,
                net: Some(net),
            };
            for item in &signal.children {
                match item.name.as_str() {
                    "contactref" => self.contact(item, pads, &owner),
                    "via" => self.via(item, &owner),
                    _ => self.draw(item, &owner),
                }
            }
        }
    }

    fn contact(&mut self, node: &Node, pads: &PadIndex<'_>, owner: &Owner) {
        let element = node.attr("element").unwrap_or_default();
        let pad = node.attr("pad").unwrap_or_default();
        let Some(found) = pads.get(element).and_then(|p| p.get(pad)) else {
            self.warn(
                "pad-missing",
                "A signal refers to a pad that its part does not have.",
                format!("{element}.{pad}"),
            );
            return;
        };
        for index in found {
            if let Some(pad) = self.board.pads.get_mut(*index) {
                pad.net = owner.net;
            }
        }
    }
}
