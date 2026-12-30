//! Which designs there are among many files, and opening one of them.

use std::collections::{HashMap, HashSet};

use ecad_model::files::{FoundDesign, FoundKind, Loaded, SourceFiles, Tracked};
use ecad_model::{Design, Diagnostic, SourceFormat};

use crate::{Error, FileKind, identify, read_any};

/// How many bytes of a file [`may_be_design`] looks at.
pub const DESIGN_START: usize = 4096;

/// What a file is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Board,
    Schematic,
    Library,
}

/// A file of one of the formats.
#[derive(Debug, Clone)]
struct File<'a> {
    path: &'a str,
    folder: &'a str,
    /// The name without the ending, in small letters.
    stem: String,
    kind: FileKind,
    role: Role,
}

impl FileKind {
    /// The program whose file it is.
    pub fn format(self) -> SourceFormat {
        match self {
            Self::AllegroDrawing | Self::CaptureDesign => SourceFormat::OrCad,
            Self::EagleBoard | Self::EagleSchematic | Self::EagleLibrary => SourceFormat::Eagle,
            Self::PadsLayout | Self::PadsLogic | Self::PadsLibrary => SourceFormat::Pads,
        }
    }

    /// A board, a schematic or a library. Those of OrCAD differ from its designs in the name only.
    fn role(self, path: &str) -> Role {
        match self {
            Self::AllegroDrawing if suffix(path).eq_ignore_ascii_case("dra") => Role::Library,
            Self::CaptureDesign if suffix(path).eq_ignore_ascii_case("olb") => Role::Library,
            Self::AllegroDrawing | Self::EagleBoard | Self::PadsLayout => Role::Board,
            Self::CaptureDesign | Self::EagleSchematic | Self::PadsLogic => Role::Schematic,
            Self::EagleLibrary | Self::PadsLibrary => Role::Library,
        }
    }
}

fn suffix(path: &str) -> &str {
    file_name(path)
        .rsplit_once('.')
        .map_or("", |(_, ending)| ending)
}

fn design_extension(path: &str) -> Option<&'static str> {
    let endings = [
        "brd", "dra", "dsn", "olb", "sch", "lbr", "pcb", "asc", "txt", "d", "c", "p",
    ];
    let ending = suffix(path);
    endings.into_iter().find(|e| ending.eq_ignore_ascii_case(e))
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn stem(path: &str) -> &str {
    let name = file_name(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// Whether the name of a file is one that the programs give to their designs and libraries.
///
/// Many of these endings belong to other programs too, such as `.txt` and `.c`. [`may_be_design`] tells more.
///
/// ```
/// use legacy_pcb_tools::has_design_name;
///
/// assert!(has_design_name("board/Amp.BRD"));
/// assert!(!has_design_name("Amp.kicad_pcb"));
/// ```
pub fn has_design_name(path: &str) -> bool {
    design_extension(path).is_some()
}

/// Whether a file can be a design or a library, by its name and its first [`DESIGN_START`] bytes, or all when it has fewer.
/// It spares a program from reading all of every text file in a folder. [`identify`] decides, with the whole file.
///
/// ```
/// use legacy_pcb_tools::may_be_design;
///
/// assert!(may_be_design("amp.asc", b"!PADS-POWERPCB-V9.5-MILS! DESIGN DATABASE ASCII FILE 1.0"));
/// assert!(!may_be_design("main.c", b"#include <stdio.h>"));
/// ```
pub fn may_be_design(path: &str, start: &[u8]) -> bool {
    let Some(ending) = design_extension(path) else {
        return false;
    };
    // Binary PADS Logic and Layout files can have the names of text exports.
    if matches!(start, [0, 0xFE | 0xFF, ..]) {
        return true;
    }
    let text = crate::text::start(start);
    match ending {
        // With much leading space, the header may straddle the end of the probe.
        "asc" | "txt" | "d" | "c" | "p" => [b"!PADS-", b"*PADS-"].iter().any(|prefix| {
            text.starts_with(*prefix) || (start.len() == DESIGN_START && prefix.starts_with(text))
        }),
        // The low byte of the Allegro release word can also be an opening parenthesis.
        _ => !text.starts_with(b"(") || crate::orcad::allegro::is_drawing(start),
    }
}

/// What a file that cannot be read is likely to be, by a name that only these programs use.
fn kind_by_name(path: &str) -> Option<FileKind> {
    Some(match design_extension(path)? {
        "brd" | "dra" => FileKind::AllegroDrawing,
        "dsn" | "olb" => FileKind::CaptureDesign,
        "lbr" => FileKind::EagleLibrary,
        _ => return None,
    })
}

/// Finds the designs and libraries of OrCAD, EAGLE and PADS in a folder, an archive or an upload. `paths` are all its
/// files, with `/` between folders; what is of another program is passed over, so other readers can look through the
/// same list. [`open_design`] opens what was found.
///
/// None of these programs keeps a file that says which board and which schematic belong together, so their names and
/// places tell:
///
/// - A board and a schematic in one folder with one name, but for the ending.
/// - The same, with the folder of one inside the folder of the other, when no third file has the name.
/// - The only board and the only schematic in a folder.
///
/// Such a pair is a [`FoundKind::WithoutProject`] that goes by the path of its board. Every other board or schematic is a
/// [`FoundKind::Document`], and a library stands for itself. Pairs come first, then the rest, each in the order of their
/// paths.
///
/// A damaged design is found too, and [`open_design`] says what is wrong with it. So is a file that cannot be read, when
/// its name is one that only these programs use.
///
/// `files` is asked for every file whose name [`has_design_name`] knows. [`find_designs_with`] leaves the reading to the
/// program.
///
/// ```
/// use std::collections::BTreeMap;
/// use ecad_model::files::FoundKind;
/// use legacy_pcb_tools::find_designs;
///
/// let board = "<eagle version=\"9.6\"><drawing><board/></drawing></eagle>";
/// let schematic = "<eagle version=\"9.6\"><drawing><schematic/></drawing></eagle>";
/// let mut upload = BTreeMap::from([("amp/amp.brd", board), ("amp/amp.sch", schematic)].map(|(path, text)| {
///     (path.to_owned(), text.as_bytes().to_vec())
/// }));
/// let paths: Vec<String> = upload.keys().cloned().collect();
/// let found = find_designs(&paths, &mut upload);
/// assert_eq!((found.len(), found[0].kind), (1, FoundKind::WithoutProject));
/// assert_eq!(found[0].files, ["amp/amp.brd", "amp/amp.sch"]);
/// ```
pub fn find_designs<P: AsRef<str>>(paths: &[P], files: &mut dyn SourceFiles) -> Vec<FoundDesign> {
    find_designs_with(paths, |path| {
        let bytes = match files.read(path) {
            Ok(bytes) => bytes?,
            Err(_) => return kind_by_name(path),
        };
        let start = bytes.get(..DESIGN_START).unwrap_or(&bytes);
        may_be_design(path, start)
            .then(|| identify(path, &bytes))
            .flatten()
    })
}

/// [`find_designs`] for a program that knows what each file is, for example because it keeps what [`identify`] said.
/// `kind_of` is asked for the files whose name [`has_design_name`] knows.
pub fn find_designs_with<P: AsRef<str>>(
    paths: &[P],
    mut kind_of: impl FnMut(&str) -> Option<FileKind>,
) -> Vec<FoundDesign> {
    let mut paths: Vec<&str> = paths
        .iter()
        .map(AsRef::as_ref)
        .filter(|path| has_design_name(path))
        .collect();
    paths.sort_unstable();
    paths.dedup();
    let files = paths.into_iter().filter_map(|path| {
        let kind = kind_of(path)?;
        let role = kind.role(path);
        Some(File {
            path,
            folder: folder(path),
            stem: stem(path).to_lowercase(),
            kind,
            role,
        })
    });
    let files: Vec<File<'_>> = files.collect();
    let paired = partners(&files);
    let all = files.iter().zip(&paired);
    let pairs = all.clone().filter_map(|(board, &partner)| {
        let schematic = partner.filter(|file| file.role == Role::Schematic)?;
        Some(FoundDesign {
            format: board.kind.format(),
            kind: FoundKind::WithoutProject,
            path: board.path.to_owned(),
            name: stem(board.path).to_owned(),
            files: vec![board.path.to_owned(), schematic.path.to_owned()],
        })
    });
    let alone = all.filter_map(|(file, partner)| partner.is_none().then_some(file));
    let alone = alone.map(|file| FoundDesign {
        format: file.kind.format(),
        kind: match file.role {
            Role::Library => FoundKind::Library,
            Role::Board | Role::Schematic => FoundKind::Document,
        },
        path: file.path.to_owned(),
        name: file_name(file.path).to_owned(),
        files: vec![file.path.to_owned()],
    });
    pairs.chain(alone).collect()
}

/// Look up a schematic only if exactly one board and one schematic have this folder or name.
fn unique<'f>(
    files: &'f [File<'_>],
    key: impl Fn(&'f File<'_>) -> &'f str,
) -> impl Fn(&str) -> Option<usize> {
    let mut counts = HashMap::new();
    for (i, file) in files.iter().enumerate() {
        if file.role == Role::Library {
            continue;
        }
        let (boards, schematics, at) = counts.entry(key(file)).or_insert((0_usize, 0_usize, 0));
        if file.role == Role::Board {
            *boards += 1;
        } else {
            *schematics += 1;
            *at = i;
        }
    }
    move |key| match counts.get(key) {
        Some(&(1, 1, at)) => Some(at),
        _ => None,
    }
}

/// Record both ends by file index so pairs and individual files keep path order across all three rules.
fn partners<'f, 'a>(files: &'f [File<'a>]) -> Vec<Option<&'f File<'a>>> {
    let mut paired = vec![None; files.len()];
    let mut boards: Vec<_> = files
        .iter()
        .enumerate()
        .filter(|(_, f)| f.role == Role::Board)
        .collect();
    if boards.is_empty() {
        return paired;
    }
    let is_inside = |inner: &str, outer: &str| {
        let rest = inner.strip_prefix(outer);
        outer.is_empty() || rest.is_some_and(|rest| rest.starts_with('/'))
    };
    // Boards of PADS often have a schematic of Capture. EAGLE only goes with EAGLE.
    let eagle = |f: &File<'_>| f.kind.format() == SourceFormat::Eagle;
    let key = |f: &'f File<'a>| (f.folder, f.stem.as_str(), eagle(f));
    let mut exact = HashMap::new();
    let mut schematics = 0_usize;
    // Pop the first matching schematic in path order, even with case variants.
    for (i, file) in files.iter().enumerate().rev() {
        if file.role == Role::Schematic {
            exact.entry(key(file)).or_insert_with(Vec::new).push(i);
            schematics += 1;
        }
    }
    let mut join = |candidate: &mut dyn FnMut(&'f File<'a>) -> Option<usize>| {
        boards.retain(|&(i, board)| {
            let Some(at) = candidate(board) else {
                return true;
            };
            if paired[at].is_some() || eagle(board) != eagle(&files[at]) {
                return true;
            }
            paired[at] = Some(board);
            paired[i] = Some(&files[at]);
            schematics -= 1;
            false
        });
        boards.is_empty() || schematics == 0
    };
    // Move each index into its search so it is freed before the next one is built.
    if exact.is_empty() || join(&mut move |board| exact.get_mut(&key(board))?.pop()) {
        return paired;
    }
    let by_name = unique(files, |f| &f.stem);
    let done = join(&mut move |board| {
        let at = by_name(&board.stem)?;
        let folder = files[at].folder;
        (is_inside(folder, board.folder) || is_inside(board.folder, folder)).then_some(at)
    });
    if !done {
        let by_folder = unique(files, |f| f.folder);
        join(&mut |board| by_folder(board.folder));
    }
    paired
}

/// What [`open_design`] reads.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DesignOptions {
    /// Whether to read the board of a pair, often the largest file by far. A board alone is always read.
    pub board: bool,
}

impl Default for DesignOptions {
    fn default() -> Self {
        Self { board: true }
    }
}

/// Opens a design or a library that [`find_designs`] found.
///
/// The board and the schematic of a pair come as one design. The source is that of the board, and
/// [`board_file`](ecad_model::SourceInfo::board_file) names it. A note names the file it is about.
///
/// ```
/// use ecad_model::files::Folder;
/// use legacy_pcb_tools::{DesignOptions, find_designs, open_design};
///
/// let mut folder = Folder::new("tests/samples/pads-logic");
/// for found in find_designs(&folder.paths()?, &mut folder) {
///     let loaded = open_design(&found, &mut folder, &DesignOptions::default())?;
///     assert_eq!(loaded.design.schematic.map(|s| s.sheets.len()), Some(2));
/// }
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// # Errors
///
/// When no file of the design can be opened. If one of a pair fails, the other one opens, with a note of the severity
/// error for the one that is missing.
pub fn open_design(
    found: &FoundDesign,
    files: &mut dyn SourceFiles,
    options: &DesignOptions,
) -> Result<Loaded, Error> {
    let mut files = Tracked::new(files);
    let mut design: Option<Design> = None;
    let mut failed = Vec::new();
    for (i, path) in found.files.iter().enumerate() {
        if i == 0 && found.files.len() > 1 && !options.board {
            continue;
        }
        match read_file(path, &mut files) {
            Ok(part) => match &mut design {
                Some(design) => join(design, part),
                None => design = Some(part),
            },
            Err(error) => failed.push((path, error)),
        }
    }
    let Some(mut design) = design else {
        let first = failed.into_iter().next().map(|(_, error)| error);
        return Err(first.unwrap_or(Error::UnknownFormat));
    };
    for (path, error) in failed {
        let mut note = Diagnostic::error("legacy.design.file", error.to_string());
        note.file = Some(path.clone());
        design.diagnostics.push(note);
    }
    Ok(files.loaded(design))
}

fn read_file(path: &str, files: &mut dyn SourceFiles) -> Result<Design, Error> {
    let unreadable = |why: String| Error::Unreadable(format!("{path}: {why}"));
    let bytes = files.read(path).map_err(|e| unreadable(e.to_string()))?;
    let bytes = bytes.ok_or_else(|| unreadable("there is no such file".to_owned()))?;
    let mut design = read_any(file_name(path), &bytes)?;
    if design.board.is_some() {
        design.source.board_file = Some(path.to_owned());
    }
    for note in &mut design.diagnostics {
        note.file = Some(path.to_owned());
    }
    Ok(design)
}

/// Adds the schematic of a pair to its board.
fn join(design: &mut Design, other: Design) {
    design.board = design.board.take().or(other.board);
    design.schematic = design.schematic.take().or(other.schematic);
    design.footprints.extend(other.footprints);
    design.symbols.extend(other.symbols);
    if !other.variants.is_empty() {
        // Match Design::variant without searching the growing list for each schematic variant.
        let mut names: HashSet<_> = design
            .variants
            .iter()
            .map(|v| v.name.to_ascii_lowercase())
            .collect();
        design.variants.extend(
            other
                .variants
                .into_iter()
                .filter(|v| names.insert(v.name.to_ascii_lowercase())),
        );
    }
    design.diagnostics.extend(other.diagnostics);
}
