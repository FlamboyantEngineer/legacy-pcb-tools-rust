//! Collects what a reader left out, one note per code.

use std::collections::BTreeMap;

use ecad_model::Diagnostic;

/// How many items one note names.
const NAMED: usize = 20;

/// Notes by their code. A note that comes again is counted, not repeated.
#[derive(Debug, Default)]
pub(crate) struct Notes {
    by_code: BTreeMap<String, (Diagnostic, usize)>,
}

impl Notes {
    /// Adds a note, or counts it when one with this code is there. `item` says what it is about.
    pub fn add(&mut self, note: Diagnostic, item: impl Into<String>) {
        let item = item.into();
        let (kept, count) = self
            .by_code
            .entry(note.code.clone())
            .or_insert_with(|| (note, 0));
        *count += 1;
        if !item.is_empty() && kept.items.len() < NAMED && !kept.items.contains(&item) {
            kept.items.push(item);
        }
    }

    /// The notes. One that came more than once says how often.
    pub fn finish(self) -> Vec<Diagnostic> {
        let told = |(mut note, count): (Diagnostic, usize)| {
            if count > 1 {
                note.message = format!("{} ({count} times)", note.message);
            }
            note
        };
        self.by_code.into_values().map(told).collect()
    }
}

#[cfg(test)]
mod tests {
    use ecad_model::Diagnostic;

    use super::Notes;

    #[test]
    fn a_note_that_repeats_is_counted() {
        // LG-CORE-1.5
        let mut notes = Notes::default();
        for item in ["U1", "U2", "U1"] {
            notes.add(Diagnostic::warning("eagle.pcb.test", "Left out."), item);
        }
        let notes = notes.finish();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].message, "Left out. (3 times)");
        assert_eq!(notes[0].items, ["U1", "U2"]);
    }
}
