//! A small read-only reader for OLE compound files (MS-CFB), the container of Capture designs and of parts of PADS
//! files.

use std::collections::HashSet;

const SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
/// Sector numbers from here on are marks, such as the end of a chain.
const FIRST_MARK: u32 = 0xFFFF_FFFA;
const NO_ENTRY: u32 = 0xFFFF_FFFF;
const ENTRY_LEN: usize = 128;
const STORAGE: u8 = 1;
const STREAM: u8 = 2;
const ROOT: u8 = 5;
/// Most folders in each other. The programs use five.
const MAX_DEPTH: usize = 16;

#[derive(Debug, Clone)]
struct Entry {
    kind: u8,
    name: String,
    left: u32,
    right: u32,
    child: u32,
    start: u32,
    len: u64,
    /// Whether the content is in the small sectors.
    is_small: bool,
}

/// An open compound file.
#[derive(Debug)]
pub(crate) struct Compound<'a> {
    data: &'a [u8],
    sector: usize,
    small_sector: usize,
    fat: Vec<u32>,
    small_fat: Vec<u32>,
    small: Vec<u8>,
    /// Paths such as `Views/PAGE1/Pages`, with their entries.
    entries: Vec<(String, Entry)>,
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

fn words(data: &[u8]) -> impl Iterator<Item = u32> {
    data.as_chunks::<4>()
        .0
        .iter()
        .map(|w| u32::from_le_bytes(*w))
}

/// The sectors of a chain, of which `last` is the index of the last that is wanted. Stops at a mark, at a sector that
/// is not there and at a loop.
fn chain(fat: &[u32], start: u32, last: usize) -> Vec<u32> {
    let mut seen = HashSet::new();
    let mut at = start;
    let mut sectors = Vec::new();
    while at < FIRST_MARK && sectors.len() <= last && seen.insert(at) {
        sectors.push(at);
        match fat.get(at as usize) {
            Some(next) => at = *next,
            None => break,
        }
    }
    sectors
}

fn gather(data: &[u8], sector: usize, first: usize, sectors: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    for number in sectors {
        let start = first.saturating_add((*number as usize).saturating_mul(sector));
        let end = start.saturating_add(sector).min(data.len());
        out.extend_from_slice(data.get(start..end).unwrap_or_default());
    }
    out
}

/// Whether the bytes start as a compound file.
pub(crate) fn is_compound(data: &[u8]) -> bool {
    data.starts_with(&SIGNATURE)
}

impl<'a> Compound<'a> {
    /// Opens a compound file. `None` when it is none, or when its header or directory is damaged.
    pub fn open(data: &'a [u8]) -> Option<Self> {
        if !is_compound(data) {
            return None;
        }
        let sector = 1_usize.checked_shl(u32::from(u16_at(data, 30)?))?;
        let small_sector = 1_usize.checked_shl(u32::from(u16_at(data, 32)?))?;
        if !(512..=4096).contains(&sector) || !(16..=512).contains(&small_sector) {
            return None;
        }
        let mut fat_sectors: Vec<u32> = words(data.get(76..512)?).collect();
        let mut next = u32_at(data, 68)?;
        let mut seen = HashSet::new();
        while next < FIRST_MARK && seen.insert(next) {
            let mut more: Vec<u32> = words(&gather(data, sector, sector, &[next])).collect();
            let Some(link) = more.pop() else { break };
            fat_sectors.extend(more);
            next = link;
        }
        fat_sectors.retain(|s| *s < FIRST_MARK);
        // A file cannot have more of them than sectors.
        fat_sectors.truncate(data.len() / sector + 1);
        let fat: Vec<u32> = words(&gather(data, sector, sector, &fat_sectors)).collect();
        let read = |start: u32| gather(data, sector, sector, &chain(&fat, start, usize::MAX));
        let directory: Vec<Entry> = read(u32_at(data, 48)?)
            .as_chunks::<ENTRY_LEN>()
            .0
            .iter()
            .filter_map(|bytes| entry(bytes))
            .collect();
        let root = directory.first().filter(|e| e.kind == ROOT)?;
        let small_fat: Vec<u32> = words(&read(u32_at(data, 60)?)).collect();
        let small = read(root.start);
        let cutoff = u64::from(u32_at(data, 56)?);
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        // Streams of a sound file do not share sectors, so together they are not longer than the file. Damaged
        // ones could make each stream read all of it.
        let mut room = (data.len() as u64).saturating_mul(2);
        let mut open = vec![(String::new(), root.child, 0)];
        while let Some((folder, id, depth)) = open.pop() {
            if id == NO_ENTRY || !seen.insert(id) {
                continue;
            }
            let Some(mut entry) = directory.get(id as usize).cloned() else {
                continue;
            };
            let path = format!("{folder}{}", entry.name);
            open.push((folder.clone(), entry.left, depth));
            open.push((folder, entry.right, depth));
            if entry.kind == STORAGE && depth < MAX_DEPTH {
                open.push((format!("{path}/"), entry.child, depth + 1));
            }
            if entry.kind == STREAM {
                entry.is_small = entry.len < cutoff;
                // A damaged length counts only as far as there are sectors, and leaves room for the other streams.
                let (table, size) = if entry.is_small {
                    (&small_fat, small_sector)
                } else {
                    (&fat, sector)
                };
                let wanted = usize::try_from(entry.len.min(room)).unwrap_or(usize::MAX);
                let sectors = chain(table, entry.start, wanted / size).len();
                entry.len = entry.len.min(room).min((sectors * size) as u64);
                room -= entry.len;
            }
            entries.push((path, entry));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        Some(Self {
            data,
            sector,
            small_sector,
            fat,
            small_fat,
            small,
            entries,
        })
    }

    /// The paths of all streams, sorted. Folders are separated by `/`.
    pub fn streams(&self) -> impl Iterator<Item = &str> {
        let streams = self.entries.iter().filter(|(_, e)| e.kind == STREAM);
        streams.map(|(path, _)| path.as_str())
    }

    /// The content of a stream. The case of the path does not matter.
    pub fn stream(&self, path: &str) -> Option<Vec<u8>> {
        let mut found = self.entries.iter().filter(|(_, e)| e.kind == STREAM);
        let (_, entry) = found.find(|(p, _)| p.eq_ignore_ascii_case(path))?;
        let len = usize::try_from(entry.len).unwrap_or(usize::MAX);
        let mut content = if entry.is_small {
            let sectors = chain(&self.small_fat, entry.start, len / self.small_sector);
            gather(&self.small, self.small_sector, 0, &sectors)
        } else {
            let sectors = chain(&self.fat, entry.start, len / self.sector);
            gather(self.data, self.sector, self.sector, &sectors)
        };
        content.truncate(len);
        Some(content)
    }
}

fn entry(data: &[u8]) -> Option<Entry> {
    let name_len = usize::from(u16_at(data, 64)?).saturating_sub(2).min(62);
    let units: Vec<u16> = (0..name_len / 2)
        .filter_map(|i| u16_at(data, i * 2))
        .collect();
    Some(Entry {
        kind: *data.get(66)?,
        name: String::from_utf16_lossy(&units),
        left: u32_at(data, 68)?,
        right: u32_at(data, 72)?,
        child: u32_at(data, 76)?,
        start: u32_at(data, 116)?,
        // The high half may hold garbage in files with sectors of 512 bytes.
        len: u64::from(u32_at(data, 120)?),
        is_small: false,
    })
}

#[cfg(test)]
mod tests {
    use super::{Compound, NO_ENTRY, ROOT, SIGNATURE, STORAGE, STREAM, is_compound};

    const END: u32 = 0xFFFF_FFFE;
    const SECTOR: usize = 512;

    /// An entry: its name, its kind, the next beside it, the first in it, its first sector and its length.
    type Row = (&'static str, u8, u32, u32, u32, u32);

    fn directory(rows: &[Row]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, kind, next, child, start, len) in rows {
            let mut row = [0; 128];
            let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            row[..units.len()].copy_from_slice(&units);
            row[64] = u8::try_from(units.len() + 2).unwrap();
            row[66] = *kind;
            row[68..72].copy_from_slice(&NO_ENTRY.to_le_bytes());
            row[72..76].copy_from_slice(&next.to_le_bytes());
            row[76..80].copy_from_slice(&child.to_le_bytes());
            row[116..120].copy_from_slice(&start.to_le_bytes());
            row[120..124].copy_from_slice(&len.to_le_bytes());
            out.extend(row);
        }
        out.resize(out.len().next_multiple_of(SECTOR), 0);
        out
    }

    /// A file whose first sectors are the table of sectors, the table of small sectors and the directory.
    fn file(rows: &[Row], sectors: &[&[u8]], links: &[u32]) -> Vec<u8> {
        let directory = directory(rows);
        let of_directory = u32::try_from(directory.len() / SECTOR).unwrap();
        let mut header = SIGNATURE.to_vec();
        header.resize(SECTOR, 0xFF);
        header[30..34].copy_from_slice(&[9, 0, 6, 0]);
        header[48..52].copy_from_slice(&2_u32.to_le_bytes());
        header[56..60].copy_from_slice(&4096_u32.to_le_bytes());
        header[60..64].copy_from_slice(&1_u32.to_le_bytes());
        header[68..72].copy_from_slice(&END.to_le_bytes());
        header[76..80].copy_from_slice(&0_u32.to_le_bytes());
        let mut table = vec![END, END];
        table.extend((1..of_directory).map(|i| 2 + i));
        table.push(END);
        table.extend(links);
        let block = |words: &[u32]| {
            let mut bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
            bytes.resize(SECTOR, 0xFF);
            bytes
        };
        let mut out = header;
        out.extend(block(&table));
        out.extend(block(&[1, END]));
        out.extend(directory);
        for sector in sectors {
            let mut sector = sector.to_vec();
            sector.resize(SECTOR, 0);
            out.extend(sector);
        }
        out
    }

    /// The small sectors are sector 3, and a long stream is in the sectors 4 to 11 and 12.
    fn sample() -> Vec<u8> {
        let rows = [
            ("Root Entry", ROOT, NO_ENTRY, 1, 3, 128),
            ("Views", STORAGE, 2, 3, 0, 0),
            ("Library", STREAM, NO_ENTRY, NO_ENTRY, 4, 4100),
            ("Page 1", STREAM, NO_ENTRY, NO_ENTRY, 0, 70),
        ];
        let small: Vec<u8> = (0..128).collect();
        let mut sectors: Vec<&[u8]> = vec![&small];
        sectors.extend([[7; SECTOR].as_slice(); 9]);
        file(&rows, &sectors, &[END, 5, 6, 7, 8, 9, 10, 11, 12, END])
    }

    #[test]
    fn streams_have_paths_and_contents() {
        // LG-CAPTURE-1.1
        let data = sample();
        assert!(is_compound(&data));
        let file = Compound::open(&data).unwrap();
        assert_eq!(
            file.streams().collect::<Vec<_>>(),
            ["Library", "Views/Page 1"]
        );
        let page: Vec<u8> = (0..70).collect();
        assert_eq!(file.stream("views/page 1"), Some(page));
        assert_eq!(file.stream("Library"), Some(vec![7; 4100]));
        assert_eq!(file.stream("Views"), None);
    }

    #[test]
    fn a_loop_of_sectors_ends() {
        // LG-CAPTURE-1.2
        let mut data = sample();
        let link = SECTOR + 5 * 4;
        data[link..link + 4].copy_from_slice(&4_u32.to_le_bytes());
        let file = Compound::open(&data).unwrap();
        assert_eq!(file.stream("Library").map(|s| s.len()), Some(2 * SECTOR));
    }

    #[test]
    fn a_damaged_length_leaves_the_other_streams() {
        // LG-CAPTURE-1.2
        let rows = [
            ("Root Entry", ROOT, NO_ENTRY, 1, 3, 128),
            ("A", STREAM, 2, NO_ENTRY, 4, 0xFFFF_FFF0),
            ("B", STREAM, NO_ENTRY, NO_ENTRY, 5, 4096),
        ];
        let sectors = [[7; SECTOR].as_slice(); 10];
        let links = [END, END, 6, 7, 8, 9, 10, 11, 12, END];
        let data = file(&rows, &sectors, &links);
        let file = Compound::open(&data).unwrap();
        assert_eq!(file.stream("A").map(|s| s.len()), Some(SECTOR));
        assert_eq!(file.stream("B").map(|s| s.len()), Some(4096));
    }

    #[test]
    fn streams_that_share_their_sectors_are_not_all_read() {
        // LG-CAPTURE-1.2
        let mut rows = vec![("Root Entry", ROOT, NO_ENTRY, 1, END, 0)];
        rows.extend((2..=40).map(|next| ("A", STREAM, next, NO_ENTRY, 11, 100_000)));
        let data = file(&rows, &[[1; SECTOR].as_slice(); 200], &[END; 90]);
        let file = Compound::open(&data).unwrap();
        let lengths = file.entries.iter().map(|(_, e)| e.len);
        assert!(lengths.sum::<u64>() <= 2 * data.len() as u64);
    }
}
