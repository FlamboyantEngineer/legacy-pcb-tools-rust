//! What is open: the files that came together, as one design, and what the lists of the lab need of it.

use std::collections::{BTreeMap, BTreeSet};

use ecad_draw::Owner;
use ecad_model::{Board, Design};
use ecad_project::connectivity::schematic_nets;

/// A file with its name, or why there is none.
pub type Arrived = (String, Result<Vec<u8>, String>);

/// What a user has picked, by the names that board and schematic share.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Picked {
    /// A net, in capitals.
    pub net: Option<String>,
    /// A part, by its designator.
    pub part: Option<String>,
}

/// The files that are open, as one design.
#[derive(Debug, Default)]
pub struct Opened {
    /// The board of one file and the schematic of another.
    pub design: Design,
    /// Files that could not be opened, and why.
    pub refused: Vec<String>,
    /// Names of nets as they are listed, by the name in capitals.
    pub nets: BTreeMap<String, String>,
    /// What each net has on a sheet instance.
    on_sheets: BTreeMap<String, BTreeMap<usize, BTreeSet<Owner>>>,
}

/// How a net is called in both the board and the schematic.
fn common_name(name: &str) -> String {
    name.trim_start_matches('/').to_uppercase()
}

impl Opened {
    /// Reads files that belong together.
    pub fn read(files: Vec<Arrived>) -> Self {
        let mut opened = Self::default();
        for (name, content) in files {
            let read = content.and_then(|bytes| {
                legacy_pcb_tools::read_any(&name, &bytes).map_err(|e| e.to_string())
            });
            match read {
                Ok(design) => opened.join(design),
                Err(why) => opened.refused.push(format!("{name}: {why}")),
            }
        }
        opened.find_nets();
        opened
    }

    fn join(&mut self, other: Design) {
        let design = &mut self.design;
        if design.source.file_name.is_empty() {
            design.source = other.source;
        }
        design.board = other.board.or(design.board.take());
        design.schematic = other.schematic.or(design.schematic.take());
        design.footprints.extend(other.footprints);
        design.symbols.extend(other.symbols);
        design.variants.extend(other.variants);
        design.diagnostics.extend(other.diagnostics);
    }

    fn find_nets(&mut self) {
        if let Some(board) = &self.design.board {
            let names = board.nets.iter().map(|n| n.name.as_str());
            let names = names.filter(|n| !n.is_empty());
            self.nets
                .extend(names.map(|n| (common_name(n), n.to_owned())));
        }
        for net in schematic_nets(&self.design) {
            let name = common_name(&net.name);
            let sheets = self.on_sheets.entry(name.clone()).or_default();
            let mut add = |instance: usize, owner: Owner| {
                sheets.entry(instance).or_default().insert(owner);
            };
            for (instance, wire) in &net.wires {
                add(*instance, Owner::Wire(*wire));
            }
            for (instance, label) in &net.labels {
                add(*instance, Owner::Label(*label));
            }
            for pin in &net.pins {
                let owner = Owner::Pin {
                    symbol: pin.symbol,
                    pin: pin.pin,
                };
                add(pin.instance, owner);
            }
            self.nets.entry(name).or_insert(net.name);
        }
    }

    /// The index of a net on the board.
    pub fn board_nets(&self, picked: &Picked) -> BTreeSet<usize> {
        let (Some(board), Some(net)) = (&self.design.board, &picked.net) else {
            return BTreeSet::new();
        };
        let nets = board.nets.iter().enumerate();
        nets.filter(|(_, n)| common_name(&n.name) == *net)
            .map(|(i, _)| i)
            .collect()
    }

    /// The parts of the board that are picked.
    pub fn board_parts(&self, picked: &Picked) -> BTreeSet<usize> {
        let (Some(board), Some(part)) = (&self.design.board, &picked.part) else {
            return BTreeSet::new();
        };
        let parts = board.components.iter().enumerate();
        parts
            .filter(|(_, c)| c.designator.eq_ignore_ascii_case(part))
            .map(|(i, _)| i)
            .collect()
    }

    /// What is picked on a sheet instance.
    pub fn on_sheet(&self, instance: usize, picked: &Picked) -> BTreeSet<Owner> {
        let net = picked.net.as_ref().and_then(|net| self.on_sheets.get(net));
        let mut owners = net
            .and_then(|sheets| sheets.get(&instance))
            .cloned()
            .unwrap_or_default();
        if let (Some(part), Some(schematic)) = (&picked.part, &self.design.schematic)
            && let Some(shown) = schematic.instances.get(instance)
            && let Some(sheet) = schematic.sheets.get(shown.sheet)
        {
            let symbols = sheet.symbols.iter().enumerate();
            let named =
                symbols.filter(|(_, s)| s.designator_in(&shown.path).eq_ignore_ascii_case(part));
            owners.extend(named.map(|(i, _)| Owner::Symbol(i)));
        }
        owners
    }

    /// The first sheet instance that has what is picked, unless this one has it.
    pub fn sheet_with(&self, picked: &Picked, shown: usize) -> usize {
        let count = self
            .design
            .schematic
            .as_ref()
            .map_or(0, |s| s.instances.len());
        let has = |instance: &usize| !self.on_sheet(*instance, picked).is_empty();
        if has(&shown) {
            return shown;
        }
        (0..count).find(has).unwrap_or(shown)
    }

    /// What a click on the board picks.
    pub fn pick_on_board(&self, clicked: &[Owner]) -> Picked {
        let mut picked = Picked::default();
        let Some(board) = &self.design.board else {
            return picked;
        };
        for owner in clicked {
            let net = net_of(board, *owner).and_then(|n| board.nets.get(n));
            if picked.net.is_none() {
                picked.net = net.map(|n| common_name(&n.name));
            }
            let part = match owner {
                Owner::Component(part) => Some(*part),
                Owner::Pad(pad) => board.pads.get(*pad).and_then(|p| p.component),
                _ => None,
            };
            if picked.part.is_none() {
                let part = part.and_then(|part| board.components.get(part));
                picked.part = part.map(|c| c.designator.clone());
            }
        }
        picked
    }

    /// What a click on a sheet instance picks.
    pub fn pick_on_sheet(&self, instance: usize, clicked: &[Owner]) -> Picked {
        let has = |owner: &Owner| {
            let mut nets = self.on_sheets.iter();
            nets.find(|(_, sheets)| sheets.get(&instance).is_some_and(|o| o.contains(owner)))
                .map(|(name, _)| name.clone())
        };
        let net = clicked.iter().find_map(has);
        let symbol = clicked.iter().find_map(|owner| match owner {
            Owner::Symbol(symbol) | Owner::Pin { symbol, .. } | Owner::Field { symbol, .. } => {
                Some(*symbol)
            }
            _ => None,
        });
        let part = symbol.and_then(|symbol| {
            let schematic = self.design.schematic.as_ref()?;
            let shown = schematic.instances.get(instance)?;
            let symbol = schematic.sheets.get(shown.sheet)?.symbols.get(symbol)?;
            (!symbol.power).then(|| symbol.designator_in(&shown.path).to_owned())
        });
        Picked { net, part }
    }
}

fn net_of(board: &Board, owner: Owner) -> Option<usize> {
    match owner {
        Owner::Pad(i) => board.pads.get(i)?.net,
        Owner::Track(i) => board.tracks.get(i)?.net,
        Owner::Via(i) => board.vias.get(i)?.net,
        Owner::Zone(i) => board.zones.get(i)?.net,
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Opened, Picked};

    const BLINKER: &[u8] = include_bytes!("../../tests/samples/pads-logic/blinker.txt");

    #[test]
    fn a_net_that_is_picked_is_found_on_its_sheet() {
        let opened = Opened::read(vec![("blinker.txt".to_owned(), Ok(BLINKER.to_vec()))]);
        assert!(opened.refused.is_empty(), "{:?}", opened.refused);
        let net = opened.nets.keys().next().unwrap().clone();
        let picked = Picked {
            net: Some(net.clone()),
            part: None,
        };
        let sheet = opened.sheet_with(&picked, 0);
        let owners: Vec<_> = opened.on_sheet(sheet, &picked).into_iter().collect();
        assert_ne!(owners, []);
        assert_eq!(opened.pick_on_sheet(sheet, &owners[..1]).net, Some(net));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_named() {
        let files = vec![
            ("a.txt".to_owned(), Ok(b"no design".to_vec())),
            ("b.brd".to_owned(), Err("no such file".to_owned())),
        ];
        let refused = Opened::read(files).refused;
        assert!(
            refused[0].starts_with("a.txt: The file is no"),
            "{refused:?}"
        );
        assert_eq!(refused[1], "b.brd: no such file");
    }
}
