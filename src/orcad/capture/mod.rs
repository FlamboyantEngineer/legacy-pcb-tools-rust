//! Schematics and symbol libraries of Capture.
//!
//! [`file`] reads the streams of the compound file into records, the rest maps them into the model.

mod blocks;
mod border;
mod catalog;
mod design;
mod drawing;
mod file;
mod hierarchy;
mod lettering;
mod library;
mod nets;
mod page;
mod part;
mod picture;
mod place;
mod sheet;
mod stream;
mod symbols;
mod title;
mod wires;

use ecad_model::{Design, Diagnostic, SourceFormat};

use crate::Error;
use crate::compound::Compound;
use crate::notes::Notes;

/// Whether the bytes are a Capture design or library. When the container is damaged, its first bytes and the name of the
/// file say so.
pub(crate) fn is_design(file_name: &str, bytes: &[u8]) -> bool {
    let ending = file_name.rsplit_once('.').map_or("", |(_, ending)| ending);
    let is_named = ["dsn", "olb"]
        .iter()
        .any(|e| ending.eq_ignore_ascii_case(e));
    let stream = Compound::open(bytes).and_then(|file| file.stream("Library"));
    stream.map_or_else(
        || is_named && crate::compound::is_compound(bytes),
        |data| library::is_library(&data),
    )
}

/// Reads the file.
pub(crate) fn read(file_name: &str, bytes: &[u8]) -> Result<Design, Error> {
    let mut notes = Notes::default();
    let source = file::read(bytes, &mut notes)?;
    let mut design = Design::new(SourceFormat::OrCad, file_name);
    design.source.generator = Some("OrCAD Capture".to_owned());
    let (major, minor) = source.library.version;
    design.source.version = Some(format!("{major}.{minor}"));
    design.schematic = design::schematic(&source, &mut notes);
    if let Some(schematic) = &design.schematic {
        design::note_unused(&source, schematic, &mut notes);
    }
    if source.library.root.is_empty() {
        design.symbols = catalog::symbols(&source, &mut notes);
    }
    if source.cache.budget.is_spent() {
        let text = "The drawings of all parts together are too large. Some are left out.";
        notes.add(Diagnostic::warning("orcad.sch.too-much-drawn", text), "");
    }
    design.diagnostics = notes.finish();
    Ok(design)
}
