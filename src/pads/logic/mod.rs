//! Schematics, symbols and part types of PADS Logic.

mod ascii;
mod binary;
mod codepage;
mod data;
mod map;

use ecad_model::Design;

use crate::Error;
use crate::notes::Notes;
use ascii::TextKind;

/// Whether the bytes are a schematic or a library of symbols or part types.
pub(crate) fn is_logic(_file_name: &str, bytes: &[u8]) -> bool {
    ascii::kind(bytes).is_some() || binary::version(bytes).is_some()
}

/// Reads the file.
pub(crate) fn read(file_name: &str, bytes: &[u8]) -> Result<Design, Error> {
    let mut notes = Notes::default();
    let mut design = match ascii::kind(bytes) {
        Some(TextKind::Schematic) => {
            let text = codepage::decode(bytes, ascii::code_page(bytes), &mut notes);
            let source = ascii::read_schematic(&text, &mut notes);
            map::design(file_name, source, &mut notes)
        }
        Some(TextKind::Library) => {
            let text = codepage::decode(bytes, ascii::code_page(bytes), &mut notes);
            let (version, decals, types) = ascii::read_library(&text);
            map::library(file_name, version, &decals, &types, &mut notes)
        }
        None => {
            let source = binary::read(bytes, &mut notes)?;
            map::design(file_name, source, &mut notes)
        }
    };
    design.diagnostics = notes.finish();
    Ok(design)
}
