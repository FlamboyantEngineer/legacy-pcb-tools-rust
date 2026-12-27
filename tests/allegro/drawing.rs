//! Writes small Allegro drawings, block by block. One unit is a mil.

/// Class and subclass.
pub type Code = (u8, u8);
pub type Key = i32;

pub const BOARD: i32 = 1;
pub const SYMBOL: i32 = 2;
pub const NM_PER_MIL: i64 = 25_400;

const STRINGS_AT: usize = 0x1200;

#[derive(Debug, Clone, Copy)]
pub struct Shape {
    pub kind: i32,
    pub size: [i32; 2],
}

pub const RECT: i32 = 6;
pub const CIRCLE: i32 = 2;

#[derive(Debug)]
pub struct Drawing {
    pub release: u16,
    role: i32,
    strings: Vec<u8>,
    string_count: i32,
    blocks: Vec<Vec<i32>>,
    /// Bytes after the last block.
    pub tail: Vec<u8>,
    layer_lists: [Key; 28],
}

impl Drawing {
    pub fn new(release: u16, role: i32) -> Self {
        Self {
            release,
            role,
            strings: Vec::new(),
            string_count: 0,
            blocks: Vec::new(),
            tail: Vec::new(),
            layer_lists: [0; 28],
        }
    }

    pub fn since(&self, release: u16) -> usize {
        usize::from(self.release >= release)
    }

    /// The word more that most blocks have since 17.2.
    pub fn g(&self) -> usize {
        self.since(172)
    }

    /// The word more that some blocks have since 17.4.
    pub fn h(&self) -> usize {
        self.since(174)
    }

    pub fn string(&mut self, text: &str) -> i32 {
        self.string_count += 1;
        let id = 0x70_0000 + self.string_count;
        self.strings.extend(id.to_le_bytes());
        self.strings.extend(text.bytes());
        self.strings.push(0);
        let len = self.strings.len().next_multiple_of(4);
        self.strings.resize(len, 0);
        id
    }

    /// Adds a block of `len` words with some of them set, and gives its key.
    pub fn add(&mut self, kind: u8, rest: [u8; 3], len: usize, words: &[(usize, i32)]) -> Key {
        let key = 0x1000 + 0x10 * i32::try_from(self.blocks.len()).unwrap();
        let mut block = vec![0; len];
        block[0] = i32::from_le_bytes([kind, rest[0], rest[1], rest[2]]);
        // The key of a list of layers is at its end.
        let key_at = if kind == 0x2A { len - 1 } else { 1 };
        block[key_at] = key;
        for (at, word) in words {
            block[*at] = *word;
        }
        self.blocks.push(block);
        key
    }

    pub fn set(&mut self, key: Key, at: usize, word: i32) {
        let index = usize::try_from((key - 0x1000) / 0x10).unwrap();
        self.blocks[index][at] = word;
    }

    /// The copper layers, with the flags of each.
    pub fn copper(&mut self, layers: &[(&str, i32)]) {
        let (h, each) = (self.h(), if self.release < 165 { 9 } else { 3 });
        let mut words = Vec::new();
        for (i, (name, flags)) in layers.iter().enumerate() {
            let at = 1 + h + i * each;
            if self.release < 165 {
                words.extend(
                    packed(name)
                        .into_iter()
                        .enumerate()
                        .map(|(n, w)| (at + n, w)),
                );
            } else {
                words.extend([(at, self.string(name)), (at + 1, *flags)]);
            }
        }
        let count = u8::try_from(layers.len()).unwrap();
        let len = 2 + h + layers.len() * each;
        self.layer_lists[6] = self.add(0x2A, [0, count, 0], len, &words);
    }

    pub fn net(&mut self, name: &str) -> (Key, Key) {
        let (g, h) = (self.g(), self.h());
        let name = self.string(name);
        let net = self.add(0x1B, [0; 3], 14 + g, &[(3, name)]);
        (net, self.add(0x04, [0; 3], 5 + h, &[(3, net)]))
    }

    /// Lines through the points, which end at their owner.
    pub fn path(&mut self, owner: Key, points: &[[i32; 2]], width: i32) -> Key {
        let g = self.g();
        let mut keys = Vec::new();
        for ends in points.windows(2) {
            let [[a, b], [c, d]] = [ends[0], ends[1]];
            let words = [
                (5 + g, width),
                (6 + g, a),
                (7 + g, b),
                (8 + g, c),
                (9 + g, d),
            ];
            keys.push(self.add(0x16, [0; 3], 10 + g, &words));
        }
        self.chain(&keys, owner)
    }

    /// Puts blocks in a chain back to their owner, and gives the first one.
    pub fn chain(&mut self, keys: &[Key], owner: Key) -> Key {
        for (i, key) in keys.iter().enumerate() {
            let next = keys.get(i + 1).copied().unwrap_or(owner);
            self.set(*key, 2, next);
        }
        keys.first().copied().unwrap_or(0)
    }

    /// A quarter of a circle counter-clockwise around `center`, from its right end to its top.
    pub fn quarter(&mut self, owner: Key, center: [i32; 2], radius: i32, width: i32) -> Key {
        let g = self.g();
        let [x, y] = center;
        let mut words = vec![(2, owner), (5 + g, width)];
        let ends = [x + radius, y, x, y + radius];
        words.extend(ends.into_iter().enumerate().map(|(i, v)| (6 + g + i, v)));
        for (i, v) in center.into_iter().enumerate() {
            words.extend(float(10 + g + 2 * i, f64::from(v)));
        }
        self.add(0x01, [0; 3], 20 + g, &words)
    }

    pub fn track(
        &mut self,
        (class, subclass): Code,
        parent: Key,
        points: &[[i32; 2]],
        width: i32,
    ) -> Key {
        let g = self.g();
        let track = self.add(0x05, [0, class, subclass], 15 + 2 * g, &[(3, parent)]);
        let head = self.path(track, points, width);
        self.set(track, 12 + 2 * g, head);
        track
    }

    /// Lines that are not copper.
    pub fn figure(
        &mut self,
        (class, subclass): Code,
        parent: Key,
        points: &[[i32; 2]],
        width: i32,
    ) {
        let g = self.g();
        let figure = self.add(0x14, [0, class, subclass], 8 + g, &[(3, parent)]);
        let head = self.path(figure, points, width);
        self.set(figure, 5 + g, head);
    }

    /// An area with voids.
    pub fn shape(
        &mut self,
        (class, subclass): Code,
        parent: Key,
        filled: bool,
        ring: &[[i32; 2]],
        voids: &[&[[i32; 2]]],
    ) -> Key {
        let g = self.g();
        let fill_at = if g == 1 { 5 } else { 10 };
        let words = [(3, parent), (fill_at, i32::from(filled))];
        let shape = self.add(0x28, [0, class, subclass], 17 + 2 * g, &words);
        let head = self.path(shape, ring, 0);
        self.set(shape, 8 + 2 * g, head);
        let mut holes = Vec::new();
        for ring in voids {
            let hole = self.add(0x34, [0; 3], 8 + g, &[]);
            let head = self.path(hole, ring, 0);
            self.set(hole, 5 + g, head);
            holes.push(hole);
        }
        let head = self.chain(&holes, shape);
        self.set(shape, 7 + 2 * g, head);
        shape
    }

    /// A table with a list of blocks. A differential pair, which is kind 3, has the short form of list.
    pub fn table(&mut self, table_kind: u8, name: &str, listed: &[Key]) -> Key {
        let (g, h) = (self.g(), self.h());
        let is_short = table_kind == 3;
        let (kind, counts, first) = if is_short {
            (0x3C, 2 + h..3 + h, 3 + h)
        } else {
            (0x37, 4..6, 7 + h)
        };
        let count = i32::try_from(listed.len()).unwrap();
        let mut words: Vec<_> = counts.map(|at| (at, count)).collect();
        words.extend(listed.iter().enumerate().map(|(i, key)| (first + i, *key)));
        let list = self.add(kind, [0; 3], first + listed.len(), &words);
        let name = self.string(name);
        let words = [(3 + 3 * g, name), (5 + 2 * g, list)];
        self.add(0x2C, [0, table_kind, 0], 9 + 2 * g, &words)
    }

    /// A padstack with the same land on `layers` layers from the top. `None` is a layer without a land.
    pub fn padstack(
        &mut self,
        name: &str,
        hole: i32,
        layers: &[Option<Shape>],
        mask: Option<Shape>,
    ) -> Key {
        let new = self.g() == 1;
        let more = self.since(165);
        let (first, each, fixed, per_layer) = if new {
            (48 + 8 * self.since(180), 9, 21, 4)
        } else {
            (21 + more, 7, 10 + more, 3)
        };
        let count = i32::try_from(layers.len()).unwrap();
        let mut words = vec![(3, self.string(name))];
        words.extend(if new {
            [(11, count), (16, hole), (7, 0x20_0000)]
        } else {
            [(12, count << 16), (4, hole), (10, 0x100)]
        });
        let mut put = |slot: usize, shape: Shape| {
            let (at, size_at) = (first + slot * each, 1 + usize::from(new));
            let [width, height] = shape.size;
            words.extend([
                (at, shape.kind),
                (at + size_at, width),
                (at + size_at + 1, height),
            ]);
        };
        if let Some(mask) = mask {
            put(if new { 14 } else { 1 }, mask);
        }
        for (i, land) in layers.iter().enumerate() {
            if let Some(land) = land {
                put(fixed + i * per_layer + 2, *land);
            }
        }
        let len = first + (fixed + layers.len() * per_layer) * each - usize::from(!new);
        self.add(0x1C, [0; 3], len, &words)
    }

    pub fn via(&mut self, parent: Key, at: [i32; 2], padstack: Key) -> Key {
        let g = self.g();
        let words = [
            (3, parent),
            (6 + 2 * g, at[0]),
            (7 + 2 * g, at[1]),
            (9 + 2 * g, padstack),
        ];
        self.add(0x33, [0; 3], 18 + 2 * g, &words)
    }

    /// A property with a text.
    pub fn field(&mut self, code: u16, text: &str) -> Key {
        let g = self.g();
        let [low, high] = code.to_le_bytes();
        let len = i32::try_from(text.len()).unwrap();
        let mut words = vec![(3 + g, 0x68 | len << 16)];
        words.extend(
            packed(text)
                .into_iter()
                .enumerate()
                .map(|(i, w)| (4 + 2 * g + i, w)),
        );
        self.add(
            0x03,
            [0, low, high],
            4 + 2 * g + text.len().div_ceil(4),
            &words,
        )
    }

    /// The sizes of the characters: height, width and stroke.
    pub fn text_sizes(&mut self, sizes: &[[i32; 3]]) {
        let (g, h) = (self.g(), self.h());
        let more = usize::from((174..190).contains(&self.release));
        let each = 8 + more + 8 * g;
        let mut words = vec![(3 + g, i32::try_from(sizes.len()).unwrap())];
        for (i, [height, width, stroke]) in sizes.iter().enumerate() {
            let at = 7 + g + h + i * each;
            words.extend([
                (at + 2, *height),
                (at + 3, *width),
                (at + 7 + more, *stroke),
            ]);
        }
        self.add(0x36, [0, 8, 0], 7 + g + h + sizes.len() * each, &words);
    }

    /// A text of the first size. `align` is 1 for left, 2 for right and 3 for centre.
    pub fn text(
        &mut self,
        (class, subclass): Code,
        owner: Key,
        at: [i32; 2],
        align: i32,
        text: &str,
    ) -> Key {
        let (g, h) = (self.g(), self.h());
        let len = i32::try_from(text.len()).unwrap();
        let mut words = vec![(5, len << 16)];
        words.extend(
            packed(text)
                .into_iter()
                .enumerate()
                .map(|(i, w)| (6 + h + i, w)),
        );
        let string = self.add(0x31, [0; 3], 6 + h + text.len().div_ceil(4), &words);
        let (string_at, place, angle, len) = if g == 1 {
            (7 + h, 10 + h, 13 + h, 14 + h + self.since(181))
        } else {
            (3, 6, 9, 11)
        };
        let words = [
            (2, owner),
            (string_at, string),
            (5, 1 | align << 16),
            (place, at[0]),
            (place + 1, at[1]),
            (angle, 90_000),
        ];
        self.add(0x30, [0, class, subclass], len, &words)
    }

    /// A film with these classes and subclasses.
    pub fn film(&mut self, codes: &[Code]) {
        let h = self.h();
        let mut nodes = Vec::new();
        for (class, subclass) in codes {
            nodes.push(self.add(0x3A, [0, *class, *subclass], 4 + h, &[]));
        }
        let film = self.add(0x39, [0; 3], 15, &[]);
        let head = self.chain(&nodes, film);
        self.set(film, 3, head);
    }

    /// The bytes of the file.
    pub fn bytes(&self) -> Vec<u8> {
        let magic = match self.release {
            162 => 0x0013_0400,
            166 => 0x0013_1500,
            172 => 0x0014_0400,
            174 => 0x0014_0900,
            181 => 0x0015_0200,
            _ => 0x0016_0100,
        };
        let modern = self.release >= 180;
        let units_at = if modern { 0x1AC } else { 0x180 };
        let divisor_at = units_at + if modern { 224 } else { 236 };
        let map_at = divisor_at + 4 + if modern { 408 } else { 440 };
        let mut file = vec![0; STRINGS_AT];
        let mut put = |at: usize, word: i32| file[at..at + 4].copy_from_slice(&word.to_le_bytes());
        put(0, magic);
        put(8, self.role);
        put(units_at, 1);
        put(divisor_at, 1);
        put(if modern { 0x34 } else { units_at + 20 }, self.string_count);
        for (i, key) in self.layer_lists.iter().enumerate() {
            put(map_at + i * 8 + 4, *key);
        }
        file.extend(&self.strings);
        file.extend(
            self.blocks
                .iter()
                .flatten()
                .flat_map(|word| word.to_le_bytes()),
        );
        file.extend(&self.tail);
        file
    }
}

/// The bytes of a text as words.
fn packed(text: &str) -> Vec<i32> {
    let words = text.as_bytes().chunks(4);
    let word = |bytes: &[u8]| {
        let mut word = [0; 4];
        word[..bytes.len()].copy_from_slice(bytes);
        i32::from_le_bytes(word)
    };
    words.map(word).collect()
}

/// A floating point number from word `at` on, its high half first.
pub fn float(at: usize, value: f64) -> [(usize, i32); 2] {
    let [a, b, c, d, e, f, g, h] = value.to_be_bytes();
    let halves = [[a, b, c, d], [e, f, g, h]].map(i32::from_be_bytes);
    [(at, halves[0]), (at + 1, halves[1])]
}
