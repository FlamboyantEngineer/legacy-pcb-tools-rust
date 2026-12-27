//! Nets and their pins.

use std::collections::HashSet;

use super::decals::Library;
use super::parts::{alternate, kind};
use super::sections::Sections;
use super::table;
use crate::pads::layout::model::{Net, Part};

/// The net that the program keeps for obstacles without one.
const NO_NET: &str = "___Unassigned_Obstacles_";

/// The nets, found by their places in the two lists that the file has.
#[derive(Debug, Default)]
pub(super) struct Nets {
    nets: Vec<Net>,
    /// The net of each record. The one for obstacles is none.
    by_record: Vec<Option<usize>>,
}

impl Nets {
    pub fn read(file: &Sections<'_>, library: &Library, parts: &[Part]) -> Self {
        let mut read = Self::default();
        for row in file.rows(table::NETS) {
            let name = row.text(32, 48);
            if name.is_empty() || name == NO_NET {
                read.by_record.push(None);
                continue;
            }
            let mut pins = Pins {
                file,
                library,
                parts,
                seen: HashSet::new(),
                found: Vec::new(),
            };
            pins.add(row.index(20), row.index(24));
            // The connections of a net follow each other by their links. The last one links below zero.
            let mut next = row.index(28);
            for _ in 0..row.index(16).unwrap_or(0) {
                let Some(at) = file.run(table::CONNECTIONS, next, Some(1)).next() else {
                    break;
                };
                let connection = file.row(table::CONNECTIONS, at);
                pins.add(connection.index(24), connection.index(32));
                pins.add(connection.index(28), connection.index(36));
                next = connection.index(48);
            }
            read.by_record.push(Some(read.nets.len()));
            read.nets.push(Net {
                name,
                pins: pins.found,
                ..Net::default()
            });
        }
        read
    }

    pub fn finish(self) -> Vec<Net> {
        self.nets
    }

    pub fn of_record(&self, record: usize) -> Option<usize> {
        self.by_record.get(record).copied().flatten()
    }

    /// How many nets the file has.
    pub fn len(&self) -> usize {
        self.by_record.iter().flatten().count()
    }

    /// The name of the net of a record.
    pub fn name(&self, record: usize) -> Option<&str> {
        let net = self.nets.get(self.of_record(record)?)?;
        Some(net.name.as_str())
    }

    pub fn get_mut(&mut self, net: usize) -> Option<&mut Net> {
        self.nets.get_mut(net)
    }

    /// Something that no net has. It gets a net without a name.
    pub fn without_name(&mut self) -> Option<&mut Net> {
        if self.nets.last().is_none_or(|n| !n.name.is_empty()) {
            self.nets.push(Net::default());
        }
        self.nets.last_mut()
    }
}

/// Collects the pins of one net.
struct Pins<'a> {
    file: &'a Sections<'a>,
    library: &'a Library,
    parts: &'a [Part],
    seen: HashSet<(usize, usize)>,
    found: Vec<(String, String)>,
}

impl Pins<'_> {
    /// Adds a pin by the place of its part and its number, from 1.
    fn add(&mut self, part: Option<usize>, pin: Option<usize>) {
        let (Some(part), Some(pin)) = (part, pin) else {
            return;
        };
        let row = self.file.row(table::PARTS, part);
        let name = self.library.pin(kind(row), alternate(row), pin);
        if let (Some(part_name), Some(name)) = (self.parts.get(part), name)
            && self.seen.insert((part, pin))
        {
            self.found.push((part_name.name.clone(), name.to_owned()));
        }
    }
}
