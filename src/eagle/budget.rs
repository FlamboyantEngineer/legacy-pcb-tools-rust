//! Keeps a small file from asking for more than memory holds.

use std::cell::Cell;

use super::tree::Node;

/// Most elements that are drawn, counting those of a symbol for each time it is used.
const MOST_ELEMENTS: usize = 4_000_000;

/// How many elements may still be drawn. A symbol or a module is in the file once and on the sheets any number of times.
#[derive(Debug)]
pub(super) struct Budget {
    left: Cell<usize>,
    spent: Cell<bool>,
}

impl Default for Budget {
    fn default() -> Self {
        Self::of(MOST_ELEMENTS)
    }
}

impl Budget {
    pub fn of(elements: usize) -> Self {
        Self {
            left: Cell::new(elements),
            spent: Cell::new(false),
        }
    }

    /// Takes a number of elements. False when fewer are left, and then nothing is taken.
    pub fn take(&self, elements: usize) -> bool {
        let left = self.left.get().checked_sub(elements);
        self.left.set(left.unwrap_or(self.left.get()));
        self.spent.set(self.spent.get() || left.is_none());
        left.is_some()
    }

    /// Whether something did not fit.
    pub fn is_spent(&self) -> bool {
        self.spent.get()
    }
}

/// Use the same zone counts to measure a frame and to draw it.
pub(super) fn frame_zones(node: &Node) -> [i64; 2] {
    ["columns", "rows"].map(|side| node.number(side).unwrap_or(1.0).clamp(1.0, 200.0) as i64)
}

/// How many elements it takes to draw this one with all that is in it.
pub(super) fn size(node: &Node) -> usize {
    let own = match node.name.as_str() {
        // Two borders, and a line and a name for each zone on both sides.
        "frame" => {
            let [columns, rows] = frame_zones(node);
            8 + 4 * (columns + rows) as usize
        }
        // The lines, the arrows and the text.
        "dimension" => 8,
        _ => 1,
    };
    own + node.text.len() / 64 + node.children.iter().map(size).sum::<usize>()
}

#[cfg(test)]
mod tests {
    use super::{Budget, size};
    use crate::eagle::tree::parse;

    #[test]
    fn what_is_inside_counts_too() {
        // LG-ESCH-9.2
        let of = |xml: &str| size(&parse(xml.as_bytes()).unwrap());
        assert_eq!(of("<polygon><vertex/><vertex/><vertex/></polygon>"), 4);
        assert_eq!(of(r#"<frame columns="8" rows="5"/>"#), 60);
        assert_eq!(of(r#"<frame columns="2e2" rows="100.0"/>"#), 1_208);
        assert_eq!(of(r#"<frame columns="9999999" rows="-1"/>"#), 812);
        assert_eq!(of(&format!("<text>{}</text>", "a".repeat(640))), 11);
    }

    #[test]
    fn what_does_not_fit_is_refused_and_remembered() {
        // LG-ESCH-9.2
        let budget = Budget::of(10);
        assert!(budget.take(6));
        assert!(!budget.is_spent());
        assert!(!budget.take(5));
        assert!(budget.take(4));
        assert!(budget.is_spent());
    }
}
