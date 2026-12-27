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

#[derive(Debug, Clone)]
struct Entry {
    kind: u8,
    name: String,
    left: u32,
    right: u32,
    child: u32,
    start: u32,
    len: u64,
}

/// An open compound file.
#[derive(Debug)]
pub(crate) struct Compound<'a> {
    data: &'a [u8],
    sector: usize,
    small_sector: usize,
    /// Streams shorter than this are in the small sectors.
    cutoff: u64,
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

/// The sectors of a chain. Stops at a mark, at a sector that is not there and at a loop.
fn chain(fat: &[u32], start: u32) -> Vec<u32> {
    let mut seen = HashSet::new();
    let mut at = start;
    let mut sectors = Vec::new();
    while at < FIRST_MARK && seen.insert(at) {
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
        let read = |start: u32| gather(data, sector, sector, &chain(&fat, start));
        let directory: Vec<Entry> = read(u32_at(data, 48)?)
            .as_chunks::<ENTRY_LEN>()
            .0
            .iter()
            .filter_map(|bytes| entry(bytes))
            .collect();
        let root = directory.first().filter(|e| e.kind == ROOT)?;
        let small_fat = words(&read(u32_at(data, 60)?)).collect();
        let small = read(root.start);
        let mut entries = Vec::new();
        let mut seen = HashSet::new();
        let mut open = vec![(String::new(), root.child)];
        while let Some((folder, id)) = open.pop() {
            if id == NO_ENTRY || !seen.insert(id) {
                continue;
            }
            let Some(entry) = directory.get(id as usize) else {
                continue;
            };
            let path = format!("{folder}{}", entry.name);
            open.push((folder.clone(), entry.left));
            open.push((folder, entry.right));
            if entry.kind == STORAGE {
                open.push((format!("{path}/"), entry.child));
            }
            entries.push((path, entry.clone()));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        Some(Self {
            data,
            sector,
            small_sector,
            cutoff: u64::from(u32_at(data, 56)?),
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
        let mut content = if entry.len < self.cutoff {
            let sectors = chain(&self.small_fat, entry.start);
            gather(&self.small, self.small_sector, 0, &sectors)
        } else {
            let sectors = chain(&self.fat, entry.start);
            gather(self.data, self.sector, self.sector, &sectors)
        };
        content.truncate(usize::try_from(entry.len).unwrap_or(usize::MAX));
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
    })
}
