//! Keeps a small file from asking for more than memory holds.

use std::cell::Cell;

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
    fn of(elements: usize) -> Self {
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

#[cfg(test)]
mod tests {
    use super::Budget;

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
