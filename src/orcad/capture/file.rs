//! Opens the compound file and reads all of its streams.

use ecad_model::Diagnostic;

use super::hierarchy::{self, Scope};
use super::library::{Library, is_library};
use super::page::{Page, read_page};
use super::stream::{Dialect, Reader, Strings};
use super::symbols::{self, Cache, Package, Symbol};
use crate::Error;
use crate::compound::Compound;
use crate::notes::Notes;

/// The pages of one folder in their order.
#[derive(Debug, Default)]
pub(super) struct Folder {
    pub name: String,
    pub pages: Vec<Page>,
}

/// Everything that a file holds.
#[derive(Debug, Default)]
pub(super) struct Source {
    pub library: Library,
    pub cache: Cache,
    /// The packages that the file has on its own, as a library does, by the name of their stream.
    pub packages: Vec<Package>,
    /// Symbols of supplies, ports, connectors and title blocks that the file has on its own.
    pub symbols: Vec<Symbol>,
    /// The folder with the topmost pages first.
    pub folders: Vec<Folder>,
    pub occurrences: Option<Scope>,
}

impl Source {
    pub fn folder(&self, name: &str) -> Option<usize> {
        let mut folders = self.folders.iter();
        folders.position(|f| f.name.eq_ignore_ascii_case(name))
    }
}

/// Reads all streams of a file.
pub(super) fn read(bytes: &[u8], notes: &mut Notes) -> Result<Source, Error> {
    let file = Compound::open(bytes).ok_or_else(|| Error::damaged("the compound file"))?;
    let library = file.stream("Library");
    let library = library.filter(|data| is_library(data));
    let library = library.ok_or_else(|| Error::damaged("there is no Library stream"))?;
    let library = Library::read(&library).ok_or_else(|| Error::damaged("the Library stream"))?;
    let mut source = Source {
        library,
        ..Source::default()
    };
    let dialect = source.library.dialect();
    let strings = std::mem::take(&mut source.library.strings);
    if let Some(data) = file.stream("Cache") {
        let mut r = Reader::new(&data, &strings, dialect);
        if !symbols::read_cache(&mut r, &mut source.cache) || r.skipped > 0 {
            note_cache(notes, "Cache");
        }
    }
    let paths: Vec<String> = file.streams().map(str::to_owned).collect();
    for path in &paths {
        let Some(name) = child_of(path, "Packages") else {
            continue;
        };
        let data = file.stream(path).unwrap_or_default();
        // A new file can keep a package of an older one as it was.
        let old = dialect.is_framed() && !symbols::has_lengths(&data);
        let dialect = if old { Dialect::Old } else { dialect };
        let mut r = Reader::new(&data, &strings, dialect);
        match symbols::read_package(&mut r, &mut source.cache) {
            Some(package) => source.packages.push(package),
            None => r.skipped += 1,
        }
        if r.skipped > 0 {
            note_cache(notes, name);
        }
    }
    for path in &paths {
        // Names such as `$Types$` hold lists about the other streams.
        let Some(name) = child_of(path, "Symbols").filter(|n| !n.starts_with('$')) else {
            continue;
        };
        let data = file.stream(path).unwrap_or_default();
        let mut r = Reader::new(&data, &strings, dialect);
        let symbol = symbols::read_symbol(&mut r);
        if symbol.is_none() || r.skipped > 0 {
            note_cache(notes, name);
        }
        if let Some(symbol) = symbol {
            source.cache.add_symbol(symbol.clone());
            source.symbols.push(symbol);
        }
    }
    read_folders(&file, &paths, &strings, &mut source, notes);
    Ok(source)
}

fn note_cache(notes: &mut Notes, stream: &str) {
    let text = "A symbol or package of the file could not be read.";
    notes.add(Diagnostic::warning("orcad.lib.symbol", text), stream);
}

/// The name of a stream directly inside a folder of the compound file.
fn child_of<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let (first, name) = path.split_once('/')?;
    (first.eq_ignore_ascii_case(folder) && !name.contains('/')).then_some(name)
}

/// The folders with pages and the names of their page streams, as the streams of the file are sorted.
fn page_streams(paths: &[String]) -> Vec<(&str, Vec<&str>)> {
    let mut folders: Vec<(&str, Vec<&str>)> = Vec::new();
    for path in paths {
        let parts: Vec<&str> = path.split('/').collect();
        let [views, folder, pages, page] = parts[..] else {
            continue;
        };
        if !views.eq_ignore_ascii_case("Views") || !pages.eq_ignore_ascii_case("Pages") {
            continue;
        }
        match folders.last_mut().filter(|(name, _)| *name == folder) {
            Some((_, pages)) => pages.push(page),
            None => folders.push((folder, vec![page])),
        }
    }
    folders
}

fn read_folders(
    file: &Compound<'_>,
    paths: &[String],
    strings: &Strings,
    source: &mut Source,
    notes: &mut Notes,
) {
    let dialect = source.library.dialect();
    let listed = file.stream("Views Directory");
    let listed =
        listed.and_then(|data| hierarchy::read_folders(&mut Reader::new(&data, strings, dialect)));
    let listed = listed.unwrap_or_default();
    let mut folders = page_streams(paths);
    folders.sort_by_key(|(name, _)| {
        let is_root = name.eq_ignore_ascii_case(&source.library.root);
        let at = listed.iter().position(|l| l.eq_ignore_ascii_case(name));
        (!is_root, at.unwrap_or(usize::MAX))
    });
    for (name, streams) in folders {
        let pages = read_pages(file, (name, streams), strings, dialect, notes);
        source.folders.push(Folder {
            name: name.to_owned(),
            pages,
        });
    }
    let Some(root) = source.folders.first() else {
        return;
    };
    let tree = file.stream(&format!("Views/{}/Hierarchy/Hierarchy", root.name));
    let Some(tree) = tree.filter(|data| !data.is_empty()) else {
        return;
    };
    source.occurrences = hierarchy::read_occurrences(&mut Reader::new(&tree, strings, dialect));
    if source.occurrences.is_none() {
        let text = "The hierarchy of the design could not be read. Parts have the designators of their pages.";
        notes.add(Diagnostic::warning("orcad.sch.hierarchy", text), "");
    }
}

/// The pages of a folder in the order that the folder lists them.
fn read_pages(
    file: &Compound<'_>,
    (folder, streams): (&str, Vec<&str>),
    strings: &Strings,
    dialect: Dialect,
    notes: &mut Notes,
) -> Vec<Page> {
    let order = file.stream(&format!("Views/{folder}/Schematic"));
    let order = order
        .and_then(|data| hierarchy::read_page_order(&mut Reader::new(&data, strings, dialect)));
    let order = order.unwrap_or_default();
    let stream_count = streams.len();
    let mut pages = Vec::new();
    for name in streams {
        let data = file.stream(&format!("Views/{folder}/Pages/{name}"));
        let data = data.unwrap_or_default();
        let Some(mut page) = read_page(&mut Reader::new(&data, strings, dialect)) else {
            let text = "A page could not be read.";
            notes.add(Diagnostic::error("orcad.sch.page", text), name);
            continue;
        };
        if !page.is_whole {
            let text = "A page could only be read in part. What comes last in the file is missing.";
            notes.add(Diagnostic::error("orcad.sch.page-cut", text), name);
        }
        if page.skipped > 0 {
            let text = "Items of a page could not be read.";
            notes.add(Diagnostic::warning("orcad.sch.item", text), name);
        }
        if page.name.is_empty() {
            name.clone_into(&mut page.name);
        }
        pages.push(page);
    }
    // The names of streams are short and lack some letters, so only the pages themselves have the names of the list.
    let place = |page: &Page| {
        let place = order
            .iter()
            .position(|o| o.eq_ignore_ascii_case(&page.name));
        place.unwrap_or(usize::MAX)
    };
    pages.sort_by_key(place);
    if stream_count < order.len() {
        let has_page = |name: &&String| pages.iter().any(|p| p.name.eq_ignore_ascii_case(name));
        for name in order.iter().filter(|name| !has_page(name)) {
            let text = "The design lists a page that is not in the file.";
            notes.add(Diagnostic::warning("orcad.sch.page-missing", text), name);
        }
    }
    pages
}
