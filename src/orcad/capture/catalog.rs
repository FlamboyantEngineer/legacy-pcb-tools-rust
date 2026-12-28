//! The parts and symbols of a library.

use ecad_model::Diagnostic;
use ecad_model::schematic::{FieldRole, SchSymbol, UnitBody};

use super::drawing::Spot;
use super::file::Source;
use super::part::{self, Context, shown_texts};
use super::place::{Paper, Placement};
use super::symbols::{Device, Package, Symbol};
use crate::notes::Notes;

/// The record of a supply symbol.
const SUPPLY: u8 = 33;
/// The end of the name of a second drawing of a part.
const CONVERTED: &str = ".Convert";

/// All parts of a library with their units, then its supplies, ports, connectors and title blocks.
pub(super) fn symbols(source: &Source, notes: &mut Notes) -> Vec<SchSymbol> {
    let context = Context {
        library: &source.library,
        cache: &source.cache,
        paper: Paper::default(),
    };
    let mut all: Vec<SchSymbol> = Vec::new();
    for package in &source.packages {
        let symbol = part(context, package);
        if symbol.is_none() {
            let text = "A part of the library has no symbol and is left out.";
            let note = Diagnostic::warning("orcad.lib.no-symbol", text);
            notes.add(note, &package.name);
        }
        all.extend(symbol);
        let views = package.cells.iter().flat_map(|c| &c.views);
        if views.clone().any(|v| v.ends_with(CONVERTED)) {
            let text = "Parts have a second drawing, which is left out.";
            notes.add(Diagnostic::info("orcad.lib.convert", text), &package.name);
        }
    }
    all.extend(source.symbols.iter().map(|s| single(context, s)));
    all
}

/// The drawing of a unit of a package.
fn view<'a>(context: Context<'a>, package: &'a Package, device: &Device) -> Option<&'a Symbol> {
    let cell = package.cells.iter().find(|c| c.name == device.cell)?;
    let view = cell.views.iter().find(|v| !v.ends_with(CONVERTED))?;
    let symbols = context.cache.symbols(view).iter();
    // Several packages can have a cell of this name, and the pins tell them apart.
    symbols.min_by_key(|s| s.pins.len().abs_diff(device.numbers.len()))
}

fn part(context: Context<'_>, package: &Package) -> Option<SchSymbol> {
    let place = Placement::at(Spot::default());
    let mut units = package
        .devices
        .iter()
        .enumerate()
        .filter_map(|(index, device)| {
            let symbol = view(context, package, device)?;
            let body = part::body(context, &place, symbol, Some(device), symbol.color).symbol;
            Some((u32::try_from(index).unwrap_or(0) + 1, symbol, body))
        });
    let (unit, symbol, mut first) = units.next()?;
    first.unit = unit;
    first.other_units = units
        .map(|(unit, _, body)| UnitBody {
            unit,
            graphics: body.graphics,
            pins: body.pins,
        })
        .collect();
    first.unit_count = u32::try_from(package.devices.len()).unwrap_or(0);
    first.designator = format!("{}?", package.prefix);
    first.value.clone_from(&package.name);
    first.lib_id.clone_from(&package.name);
    first.footprint = Some(package.footprint.clone()).filter(|f| !f.trim().is_empty());
    let properties = symbol.properties.iter().chain(&package.properties);
    first.properties = properties.cloned().collect();
    fields(context, symbol, &mut first);
    Some(first)
}

/// A symbol that is no part: a supply, a port, a connector or a title block.
fn single(context: Context<'_>, symbol: &Symbol) -> SchSymbol {
    let place = Placement::at(Spot::default());
    let mut single = part::body(context, &place, symbol, None, symbol.color).symbol;
    single.lib_id.clone_from(&symbol.name);
    single.value.clone_from(&symbol.name);
    single.power = symbol.kind == SUPPLY;
    single.unit_count = 1;
    single.properties = symbol.properties.iter().cloned().collect();
    fields(context, symbol, &mut single);
    single
}

/// The texts beside a symbol.
fn fields(context: Context<'_>, source: &Symbol, symbol: &mut SchSymbol) {
    let values = |name: &str| match part::role(name) {
        FieldRole::Reference => Some(symbol.designator.clone()),
        FieldRole::Value => Some(symbol.value.clone()),
        _ if name.eq_ignore_ascii_case("Name") => Some(symbol.value.clone()),
        _ => part::property(&symbol.properties, name).cloned(),
    };
    let fields = shown_texts(context, Spot::default(), &source.shown, &values);
    let fields = part::with_kept(fields, symbol);
    symbol.fields.extend(fields);
}
