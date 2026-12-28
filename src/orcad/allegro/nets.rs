//! Nets, their classes, and differential pairs.

use std::collections::HashMap;

use ecad_model::board::{DiffPair, NetId, ValueSource};

use super::Reader;
use super::blocks::{Block, Database, kind};

/// Codes of the properties that the reader uses.
pub(super) mod field {
    pub const VALUE: u16 = 0x02;
    pub const ROOM: u16 = 0x1A;
    pub const LOGICAL_PATH: u16 = 0x37;
    pub const LIBRARY_FILE: u16 = 0x4D;
    pub const PART_NAME: u16 = 0xC4;
    pub const HEIGHT: u16 = 0x110;
    pub const PHYSICAL_RULES: u16 = 0x1A0;
    pub const MODEL_FILE: u16 = 0x345;
    pub const MODEL_PLACEMENT: u16 = 0x346;
}

/// The type of a field that holds a text.
const TEXT_FIELD: u8 = 0x68;
/// The kind of table that lists the two nets of a differential pair.
const PAIR_TABLE: u8 = 0x03;

/// The value of a property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Value {
    Text(String),
    Number(u32),
}

impl Value {
    pub fn text(self) -> Option<String> {
        match self {
            Value::Text(text) => Some(text),
            Value::Number(_) => None,
        }
    }
}

impl<'a> Database<'a> {
    /// The properties of a chain, by their code.
    pub fn fields(&self, head: u32, owner: u32) -> impl Iterator<Item = (u16, Value)> {
        let g = self.wide();
        // The texts of the owner can be in the same chain.
        let chain = self.chain(head, owner).filter(|b| b.kind == kind::FIELD);
        chain.map(move |b| {
            let value = if b.byte((3 + g) * 4) == TEXT_FIELD {
                let len = usize::from(b.half((3 + g) * 4 + 2));
                Value::Text(
                    super::blocks::decode(b.text(4 + 2 * g, len))
                        .trim()
                        .to_owned(),
                )
            } else {
                Value::Number(b.word(4 + 2 * g))
            };
            (b.half(2), value)
        })
    }

    pub fn text_field(&self, head: u32, owner: u32, code: u16) -> Option<String> {
        let field = self.fields(head, owner).find(|(c, _)| *c == code);
        field.and_then(|(_, value)| value.text())
    }

    /// The table that a pointer leads to, directly or through a group.
    pub fn table(&self, pointer: u32) -> Option<Block<'a>> {
        let mut block = self.get(pointer)?;
        for _ in 0..4 {
            if block.kind == kind::TABLE {
                return Some(block);
            }
            if block.kind != kind::GROUP {
                return None;
            }
            // A zone in a module has the table as the member of its group, a fill has it as the group.
            let ends = [block.word(3 + self.wide()), block.word(2)];
            let next = ends.into_iter().filter_map(|key| self.get(key));
            block = next.min_by_key(|b| {
                u8::from(b.kind != kind::TABLE) + u8::from(b.kind != kind::GROUP)
            })?;
        }
        None
    }

    /// What a table lists.
    pub fn listed(&self, table: &Block<'_>) -> Vec<Block<'a>> {
        let Some(list) = self.get(table.word(5 + 2 * self.wide())) else {
            return Vec::new();
        };
        let (count_at, first) = match list.kind {
            kind::POINTERS => (5, 7 + self.wider()),
            kind::KEYS => (2 + self.wider(), 3 + self.wider()),
            _ => return Vec::new(),
        };
        let count = (list.word(count_at) as usize).min(list.len_words());
        if !self.spend(count) {
            return Vec::new();
        }
        (first..first + count)
            .filter_map(|n| self.get(list.word(n)))
            .collect()
    }
}

impl Reader<'_> {
    pub(super) fn read_nets(&mut self) {
        let names = self.rule_names();
        for block in self.blocks_of(kind::NET) {
            let name = self.db.string(block.word(3)).unwrap_or_default();
            let Some(net) = self.nets.intern(&mut self.board, name.trim()) else {
                continue;
            };
            let class = self.rules_of(&block, &names);
            if let Some(net) = self.board.nets.get_mut(net) {
                net.class = class;
            }
        }
        self.read_pairs();
    }

    /// The names of the sets of physical rules, by the number that a net names them with.
    fn rule_names(&self) -> HashMap<u32, String> {
        let sets = self.db.blocks().filter(|b| b.kind == kind::RULES);
        let named = sets.filter_map(|set| {
            let number = set.word(3);
            let name = self.db.string(number).or_else(|| {
                // Older designs name the set by its path in the schematic, such as `@lib.board(sch_1):\POWER\`.
                let path = self
                    .db
                    .text_field(set.word(4), set.key(), field::LOGICAL_PATH)?;
                Some(path.trim_end_matches('\\').rsplit('\\').next()?.to_owned())
            })?;
            Some((number, name))
        });
        named.collect()
    }

    fn rules_of(&self, net: &Block<'_>, names: &HashMap<u32, String>) -> Option<String> {
        let mut fields = self.db.fields(net.word(8 + self.db.wide()), net.key());
        match fields.find(|(code, _)| *code == field::PHYSICAL_RULES)?.1 {
            Value::Text(name) => Some(name),
            Value::Number(number) => names.get(&number).cloned(),
        }
        .filter(|name| !name.is_empty())
    }

    fn read_pairs(&mut self) {
        for table in self.blocks_of(kind::TABLE) {
            if table.byte(2) != PAIR_TABLE {
                continue;
            }
            let nets = self.db.listed(&table);
            let nets: Vec<_> = nets
                .iter()
                .filter_map(|b| self.net_named_by(b.key()))
                .collect();
            let [a, b] = nets[..] else {
                continue;
            };
            let [positive, negative] = self.by_polarity(a, b);
            let name = self
                .db
                .string(table.word(3 + 3 * self.db.wide()))
                .unwrap_or_default();
            self.board.diff_pairs.push(DiffPair {
                name,
                positive,
                negative,
                classes: Vec::new(),
                source: ValueSource::File,
            });
        }
    }

    /// The two nets of a pair, the positive one first. The file does not say which one that is, the names do.
    fn by_polarity(&self, a: NetId, b: NetId) -> [NetId; 2] {
        let name = |net: NetId| self.board.nets.get(net).map_or("", |n| n.name.as_str());
        let is_negative = |c: char| matches!(c, 'N' | 'n' | '-' | 'C' | 'c' | 'M' | 'm');
        let is_positive = |c: char| matches!(c, 'P' | 'p' | '+' | 'T' | 't');
        let swapped = match differing(name(a), name(b)) {
            (Some(x), Some(y)) => is_negative(x) && is_positive(y),
            // `CLK_N` and `CLK`: the one without a sign is the other one.
            (Some(x), None) => is_negative(x),
            (None, Some(y)) => is_positive(y),
            (None, None) => false,
        };
        if swapped { [b, a] } else { [a, b] }
    }
}

/// The last characters in which two names differ. `None` for a name that has nothing where the other has a sign.
fn differing(a: &str, b: &str) -> (Option<char>, Option<char>) {
    let sign = |long: &str, short: &str| {
        let ends = long.chars().zip(short.chars());
        let same: usize = ends
            .take_while(|(x, y)| x == y)
            .map(|(x, _)| x.len_utf8())
            .sum();
        let (rest, after) = (long.get(same..)?, short.get(same..)?);
        let more = rest.strip_suffix(after)?.trim_matches('_');
        let mut signs = more.chars();
        signs.next_back().filter(|_| signs.all(|c| c == '-'))
    };
    if let Some(sign) = sign(a, b).filter(|_| a.len() > b.len()) {
        return (Some(sign), None);
    }
    if let Some(sign) = sign(b, a).filter(|_| b.len() > a.len()) {
        return (None, Some(sign));
    }
    let ends = a.chars().rev().zip(b.chars().rev());
    let last = ends.into_iter().find(|(x, y)| x != y);
    (last.map(|(x, _)| x), last.map(|(_, y)| y))
}
