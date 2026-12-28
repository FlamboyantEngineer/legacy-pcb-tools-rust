//! Puts the folders of pages together to a schematic: the sheets, the blocks between them, and the designators that
//! parts have in each use of their page.

use std::collections::{BTreeSet, HashMap, HashSet};

use ecad_model::geometry::{Point, Size, Text};
use ecad_model::schematic::{
    FieldRole, LabelKind, NetLabel, NetRules, SchSymbol, Schematic, Sheet, SheetSymbol, UnitBody,
    Wire,
};
use ecad_model::{Diagnostic, SourceFormat};

use super::blocks;
use super::file::{Folder, Source};
use super::hierarchy::{Occurrence, Scope};
use super::nets::{Reach, Spelling, hidden_label, members, with_range};
use super::page::{Block, Page, Part};
use super::part::{self, Context};
use super::sheet::{self, Position, file_name, paper};
use super::stream::find;
use crate::notes::Notes;

/// Most uses of pages that get designators of their own.
const MAX_USES: usize = 20_000;
/// Size and distance of the boxes on a made sheet, nanometres.
const BOX: i64 = 25_400_000;
const PIN_STEP: i64 = 2_540_000;
const STUB: i64 = 15_240_000;

/// A schematic with all pages that the topmost folder reaches.
pub(super) fn schematic(source: &Source, notes: &mut Notes) -> Option<Schematic> {
    source.folders.first()?;
    let mut spelling = Spelling::default();
    for page in source.folders.iter().flat_map(|f| &f.pages) {
        spelling.learn(page);
    }
    // The names on the pages go before those of pins that nobody sees.
    for part in source
        .folders
        .iter()
        .flat_map(|f| &f.pages)
        .flat_map(|p| &p.parts)
    {
        for name in part::hidden_supplies(&source.cache, part) {
            spelling.add(name);
        }
    }
    for name in spelling.varied() {
        let text = "Names that differ only in upper and lower case are one net. They are written in one way here.";
        notes.add(Diagnostic::info("orcad.sch.letter-case", text), name);
    }
    let links = links(source, notes);
    let used = used_folders(source, &links);
    let scopes = first_scopes(source, &links);
    let turned = turned_ports(source, &links, &spelling);
    let pages: usize = used.iter().map(|f| page_count(source, *f)).sum();
    let mut sheets = Vec::new();
    // What each sheet is of: a folder and a page of it, or a folder that got a sheet for all its pages.
    let mut origins = Vec::new();
    let mut number = 0;
    for &index in &used {
        let Some(folder) = source.folders.get(index) else {
            continue;
        };
        let reach = reach(folder, index == 0);
        if reach.is_split {
            sheets.push(overview(folder, &spelling, turned.get(&index)));
            origins.push((index, None));
        }
        for (at, page) in folder.pages.iter().enumerate() {
            number += 1;
            let position = Position {
                folder: &folder.name,
                reach: &reach,
                spelling: &spelling,
                scope: scopes.get(&index).copied(),
                turned_ports: turned.get(&index).filter(|_| !reach.is_split),
                number: (number, pages),
            };
            let context = context(source, page);
            let mut sheet = sheet::sheet(context, page, &position, notes);
            for (symbol, block) in sheet.sheet_symbols.iter_mut().zip(&page.blocks) {
                let child = links.get(&block.id).and_then(|f| source.folders.get(*f));
                if let Some(child) = child {
                    symbol.file_name = entry_file(child);
                }
            }
            sheets.push(sheet);
            origins.push((index, Some(at)));
        }
    }
    let mut schematic = Schematic {
        sheets,
        net_rules: Some(NetRules {
            ports_ignore_case: true,
            ..NetRules::of(SourceFormat::OrCad)
        }),
        ..Schematic::default()
    };
    if let Err(error) = schematic.try_build_instances() {
        let note = Diagnostic::error("orcad.sch.too-many-uses", error.to_string());
        notes.add(note, "");
        return Some(schematic);
    }
    let uses = Uses {
        source,
        scopes: &scopes,
        spelling: &spelling,
    };
    uses.annotate(&mut schematic, &origins, notes);
    Some(schematic)
}

/// The ports of each folder that a bus above it counts through in the other direction.
fn turned_ports(
    source: &Source,
    links: &HashMap<u32, usize>,
    spelling: &Spelling,
) -> HashMap<usize, BTreeSet<String>> {
    let mut all: HashMap<usize, BTreeSet<String>> = HashMap::new();
    for page in source.folders.iter().flat_map(|f| &f.pages) {
        for block in &page.blocks {
            if let Some(&folder) = links.get(&block.id) {
                let ports = blocks::turned_ports(page, spelling, block);
                all.entry(folder).or_default().extend(ports);
            }
        }
    }
    all
}

fn page_count(source: &Source, folder: usize) -> usize {
    source.folders.get(folder).map_or(0, |f| f.pages.len())
}

fn context<'a>(source: &'a Source, page: &Page) -> Context<'a> {
    Context {
        library: &source.library,
        cache: &source.cache,
        paper: paper(page),
    }
}

/// The file name of the sheet that stands for a folder.
fn entry_file(folder: &Folder) -> String {
    match &folder.pages[..] {
        [page] => file_name(&folder.name, &page.name),
        _ => folder.name.clone(),
    }
}

fn reach(folder: &Folder, is_root: bool) -> Reach {
    let ports = folder.pages.iter().flat_map(|p| &p.ports);
    Reach {
        is_root,
        is_split: !is_root && folder.pages.len() > 1,
        ports: ports.map(|p| with_range(&p.name).to_uppercase()).collect(),
    }
}

/// The folder behind each block, by the number of the block.
fn links(source: &Source, notes: &mut Notes) -> HashMap<u32, usize> {
    let mut links = HashMap::new();
    let mut open: Vec<&Scope> = source.occurrences.iter().collect();
    while let Some(scope) = open.pop() {
        for (id, item) in &scope.items {
            if let Some(folder) = source.folder(&item.folder) {
                links.insert(*id, folder);
            }
            open.push(&item.inner);
        }
    }
    for (own, folder) in source.folders.iter().enumerate() {
        for block in folder.pages.iter().flat_map(|p| &p.blocks) {
            // A block of a design in another file has the name of the folder that it is in.
            if links.get(&block.id).is_some_and(|to| *to != own) {
                continue;
            }
            links.remove(&block.id);
            let folder = source.folder(implementation(block));
            if let Some(folder) = folder.filter(|to| *to != own) {
                links.insert(block.id, folder);
            } else {
                let text = "The pages behind a block are not in this file.";
                let note = Diagnostic::warning("orcad.sch.block-missing", text);
                notes.add(note, &block.reference);
            }
        }
    }
    links
}

/// The name of the folder that a block says it stands for.
fn implementation(block: &Block) -> &str {
    let own = find(&block.properties, "Implementation").filter(|v| !v.is_empty());
    own.or_else(|| find(&block.symbol.properties, "Implementation"))
        .unwrap_or_default()
}

/// The folders that the topmost one reaches through blocks, in the order of the file. Those that it does not reach are
/// no part of the design for the program.
fn used_folders(source: &Source, links: &HashMap<u32, usize>) -> Vec<usize> {
    let mut used = HashSet::from([0]);
    let mut open = vec![0];
    while let Some(folder) = open.pop().and_then(|f| source.folders.get(f)) {
        for block in folder.pages.iter().flat_map(|p| &p.blocks) {
            if let Some(&child) = links.get(&block.id)
                && used.insert(child)
            {
                open.push(child);
            }
        }
    }
    (0..source.folders.len())
        .filter(|f| used.contains(f))
        .collect()
}

/// Notes the folders that no block of the design leads to.
pub(super) fn note_unused(source: &Source, schematic: &Schematic, notes: &mut Notes) {
    for folder in source.folders.iter().filter(|f| !f.pages.is_empty()) {
        let start = format!("{}/", folder.name);
        if !schematic
            .sheets
            .iter()
            .any(|s| s.file_name.starts_with(&start))
        {
            let text = "Pages that no block of the design leads to are left out.";
            notes.add(
                Diagnostic::info("orcad.sch.unused-pages", text),
                &folder.name,
            );
        }
    }
}

/// The parts of each folder where it is used first.
fn first_scopes<'a>(source: &'a Source, links: &HashMap<u32, usize>) -> HashMap<usize, &'a Scope> {
    let mut scopes = HashMap::new();
    let Some(root) = &source.occurrences else {
        return scopes;
    };
    let mut open = std::collections::VecDeque::from([(0, root)]);
    while let Some((folder, scope)) = open.pop_front() {
        scopes.entry(folder).or_insert(scope);
        let pages = source.folders.get(folder).map_or(&[][..], |f| &f.pages);
        for block in pages.iter().flat_map(|p| &p.blocks) {
            if let (Some(&child), Some(item)) = (links.get(&block.id), scope.items.get(&block.id)) {
                open.push_back((child, &item.inner));
            }
        }
    }
    scopes
}

/// A sheet that stands for a folder behind a block when it has several pages: a box for each page, with the names that
/// join the pages.
fn overview(folder: &Folder, spelling: &Spelling, turned: Option<&BTreeSet<String>>) -> Sheet {
    let mut sheet = Sheet {
        name: folder.name.clone(),
        file_name: folder.name.clone(),
        ..Sheet::default()
    };
    let mut left = 0;
    for page in &folder.pages {
        let mut names: Vec<(String, bool)> = Vec::new();
        let ports = page.ports.iter().map(|p| (&p.name, true));
        for (name, is_port) in ports.chain(page.connectors.iter().map(|c| (&c.name, false))) {
            let name = spelling.of(name);
            match names.iter_mut().find(|(n, _)| *n == name) {
                Some(known) => known.1 |= is_port,
                None => names.push((name, is_port)),
            }
        }
        let mut pins = Vec::new();
        for (index, (name, is_port)) in names.into_iter().enumerate() {
            let y = PIN_STEP * -(i64::try_from(index).unwrap_or(0) + 1);
            let at = Point::new(left, y);
            let pin = hidden_label(LabelKind::SheetPin, name.clone(), at);
            let mut text = pin.text.clone();
            text.visible = true;
            pins.push(NetLabel { text, ..pin });
            let stub = Wire {
                points: vec![Point::new(left - STUB, y), at],
                ..Wire::default()
            };
            if name.contains("..") {
                sheet.buses.push(stub);
            } else {
                sheet.wires.push(stub);
            }
            let kind = if is_port {
                LabelKind::Hierarchical
            } else {
                LabelKind::Local
            };
            let end = Point::new(left - STUB, y);
            let mut text = Text::new(name, end);
            // The wire goes to the right, so the name goes to the left.
            text.rotation = 180.0;
            sheet.labels.push(NetLabel::new(kind, text));
        }
        let steps = i64::try_from(pins.len()).unwrap_or(0) + 1;
        sheet.sheet_symbols.push(SheetSymbol {
            position: Point::new(left, 0),
            size: Size {
                width: BOX,
                height: PIN_STEP * steps,
            },
            name: page.name.clone(),
            file_name: file_name(&folder.name, &page.name),
            uid: Some(page.name.clone()),
            pins,
            ..SheetSymbol::default()
        });
        left += 3 * BOX;
    }
    for (index, line) in turned
        .into_iter()
        .flatten()
        .flat_map(|p| members(p))
        .enumerate()
    {
        // Beside the grid, where only the name joins the label.
        let place = i64::try_from(index).unwrap_or(0) + 1;
        let at = Point::new(place, place);
        sheet
            .labels
            .push(hidden_label(LabelKind::Hierarchical, line, at));
    }
    sheet
}

/// What the uses of pages are read with.
struct Uses<'a> {
    source: &'a Source,
    /// The first use of each folder.
    scopes: &'a HashMap<usize, &'a Scope>,
    spelling: &'a Spelling,
}

impl Uses<'_> {
    /// Gives the parts of pages that are used several times the designator and the unit of each use.
    fn annotate(
        &self,
        schematic: &mut Schematic,
        origins: &[(usize, Option<usize>)],
        notes: &mut Notes,
    ) {
        let source = self.source;
        let Some(root) = &source.occurrences else {
            return;
        };
        let mut uses = vec![0_usize; schematic.sheets.len()];
        for instance in &schematic.instances {
            if let Some(count) = uses.get_mut(instance.sheet) {
                *count += 1;
            }
        }
        let mut scopes: Vec<Option<&Scope>> = Vec::new();
        let mut found = Vec::new();
        for instance in &schematic.instances {
            let above = instance.parent.and_then(|p| schematic.instances.get(p));
            let scope = match (above, instance.parent.and_then(|p| scopes.get(p))) {
                (Some(above), Some(scope)) => {
                    let is_block = origins
                        .get(above.sheet)
                        .is_some_and(|(_, page)| page.is_some());
                    let boxes = schematic.sheets.get(above.sheet).map(|s| &s.sheet_symbols);
                    let placed = boxes.and_then(|b| b.get(instance.symbol?));
                    let id = placed.and_then(|s| s.uid.as_ref()?.parse::<u32>().ok());
                    match (is_block, scope, id) {
                        (true, Some(scope), Some(id)) => scope.items.get(&id).map(|i| &i.inner),
                        (true, _, _) => None,
                        (false, scope, _) => *scope,
                    }
                }
                _ => Some(root),
            };
            scopes.push(scope);
            let is_repeated = uses.get(instance.sheet).is_some_and(|u| *u > 1);
            if let Some(scope) = scope.filter(|_| is_repeated && found.len() < MAX_USES) {
                found.push((instance.sheet, instance.path.clone(), scope));
            }
        }
        for (index, path, scope) in found {
            let origin = origins.get(index);
            let first = origin.and_then(|(folder, _)| self.scopes.get(folder));
            let page =
                origin.and_then(|(folder, page)| source.folders.get(*folder)?.pages.get((*page)?));
            let (Some(page), Some(sheet)) = (page, schematic.sheets.get_mut(index)) else {
                continue;
            };
            let mut symbols = sheet.symbols.iter_mut();
            for part in &page.parts {
                let id = part.id.to_string();
                let symbol = symbols.find(|s| s.uid.as_deref() == Some(&id));
                if let (Some(symbol), Some(item)) = (symbol, scope.items.get(&part.id)) {
                    let context = context(source, page);
                    use_part((context, self.spelling), part, item, &path, symbol);
                    if differs(
                        part,
                        item,
                        first.and_then(|scope| scope.items.get(&part.id)),
                    ) {
                        let text = "Parts have other values or properties where their page is used again. Those of the first \
                                use are shown.";
                        let note = Diagnostic::info("orcad.sch.use-values", text);
                        notes.add(note, &item.reference);
                    }
                }
            }
        }
    }
}

/// Whether a part has another value or property in this use than in the first one, besides its designator.
fn differs(part: &Part, item: &Occurrence, first: Option<&Occurrence>) -> bool {
    let of_first = first.map_or(&[][..], |first| &first.properties);
    let own = |name: &str| {
        if name.eq_ignore_ascii_case("Value") {
            return Some(part.value.as_str());
        }
        find(&part.properties, name)
    };
    let mut names = item.properties.iter().chain(of_first).map(|(name, _)| name);
    names.any(|name| {
        let is_designator = part::role(name) == FieldRole::Reference;
        let [here, there] = [&item.properties[..], of_first]
            .map(|all| find(all, name).or_else(|| own(name)).unwrap_or_default());
        !is_designator && !name.eq_ignore_ascii_case("Designator") && here != there
    })
}

fn use_part(
    (context, spelling): (Context<'_>, &Spelling),
    part: &Part,
    item: &Occurrence,
    path: &str,
    symbol: &mut SchSymbol,
) {
    if !item.reference.is_empty() && item.reference != symbol.designator {
        let designators = &mut symbol.instance_designators;
        designators.insert(path.to_owned(), item.reference.clone());
    }
    let Some(unit) = part::unit_of(context.cache, part, &item.unit) else {
        return;
    };
    let number = u32::try_from(unit).unwrap_or(0).saturating_add(1);
    if number == symbol.unit {
        return;
    }
    symbol.instance_units.insert(path.to_owned(), number);
    if symbol.other_units.iter().all(|u| u.unit != number) {
        let mut other = part.clone();
        other.unit = unit;
        let body = part::placed(context, &other, spelling).symbol;
        symbol.other_units.push(UnitBody {
            unit: number,
            graphics: body.graphics,
            pins: body.pins,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use ecad_model::schematic::{LabelKind, Sheet};

    use super::super::drawing::{Extent, Spot};
    use super::super::file::{Folder, Source};
    use super::super::hierarchy::{Occurrence, Scope};
    use super::super::page::{Alias, Block, Page, Part, Placed, PlacedPin, Wire};
    use super::super::symbols::{Symbol, SymbolPin};
    use super::schematic;
    use crate::notes::Notes;

    /// A block with the number `id` for the folder `CHILD`, with a pin on its left side.
    fn block(id: u32, pin: &str, corner: Spot) -> Block {
        let size = Spot::new(100, 100);
        let at = Spot::new(0, 50);
        Block {
            id,
            name: format!("B{id}"),
            corner,
            properties: vec![("Implementation".to_owned(), "CHILD".to_owned())],
            symbol: Symbol {
                extent: Extent::of(Spot::default(), size),
                pins: vec![SymbolPin {
                    name: pin.to_owned(),
                    outer: at,
                    inner: at,
                    ..SymbolPin::default()
                }],
                ..Symbol::default()
            },
            pins: vec![PlacedPin {
                slot: Some(0),
                at: corner.plus(at),
                ..PlacedPin::default()
            }],
            ..Block::default()
        }
    }

    fn placed(name: &str) -> Placed {
        Placed {
            name: name.to_owned(),
            ..Placed::default()
        }
    }

    fn page(name: &str) -> Page {
        Page {
            name: name.to_owned(),
            is_whole: true,
            ..Page::default()
        }
    }

    fn design(top: Page, child: Vec<Page>) -> Source {
        let folder = |name: &str, pages| Folder {
            name: name.to_owned(),
            pages,
        };
        Source {
            folders: vec![folder("TOP", vec![top]), folder("CHILD", child)],
            ..Source::default()
        }
    }

    fn labels(sheet: &Sheet, kind: LabelKind) -> Vec<&str> {
        let labels = sheet.labels.iter().filter(|l| l.kind == kind);
        labels.map(|l| l.text.text.as_str()).collect()
    }

    #[test]
    fn a_block_leads_to_the_page_of_its_folder() {
        // LG-CAPTURE-4.8
        let top = Page {
            blocks: vec![block(5, "EN", Spot::default())],
            ..page("P1")
        };
        let child = Page {
            ports: vec![placed("EN")],
            supplies: vec![placed("VCC")],
            ..page("P2")
        };
        let mut notes = Notes::default();
        let schematic = schematic(&design(top, vec![child]), &mut notes).unwrap();
        let [top, child] = schematic.sheets.as_slice() else {
            panic!("{} sheets", schematic.sheets.len());
        };
        assert_eq!(top.sheet_symbols[0].file_name, child.file_name);
        assert_eq!(top.sheet_symbols[0].name, "B5");
        assert_eq!(top.sheet_symbols[0].pins[0].text.text, "EN");
        assert_eq!(labels(child, LabelKind::Hierarchical), ["EN"]);
        assert_eq!(labels(child, LabelKind::Power), ["VCC"]);
        assert_eq!(schematic.instances.len(), 2);
    }

    #[test]
    fn a_folder_of_several_pages_gets_a_sheet_that_joins_them() {
        // LG-CAPTURE-4.9
        let top = Page {
            blocks: vec![block(5, "EN", Spot::default())],
            ..page("P1")
        };
        let with_port = Page {
            ports: vec![placed("EN")],
            connectors: vec![placed("CLK")],
            ..page("A")
        };
        let other = Page {
            connectors: vec![placed("CLK")],
            ..page("B")
        };
        let source = design(top, vec![with_port, other]);
        let schematic = schematic(&source, &mut Notes::default()).unwrap();
        assert_eq!(schematic.sheets.len(), 4);
        let joint = &schematic.sheets[1];
        assert_eq!(
            schematic.sheets[0].sheet_symbols[0].file_name,
            joint.file_name
        );
        let boxes: Vec<_> = joint
            .sheet_symbols
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(boxes, ["A", "B"]);
        // The port goes to the page above, the connector only from page to page.
        assert_eq!(labels(joint, LabelKind::Hierarchical), ["EN"]);
        assert_eq!(labels(joint, LabelKind::Local), ["CLK", "CLK"]);
        assert_eq!(
            labels(&schematic.sheets[3], LabelKind::Hierarchical),
            ["CLK"]
        );
    }

    #[test]
    fn each_use_of_a_folder_has_its_own_designators() {
        // LG-CAPTURE-4.10
        let top = Page {
            blocks: vec![
                block(5, "EN", Spot::default()),
                block(6, "EN", Spot::new(300, 0)),
            ],
            ..page("P1")
        };
        let part = Part {
            id: 9,
            reference: "R?".to_owned(),
            ..Part::default()
        };
        let child = Page {
            parts: vec![part],
            ..page("P2")
        };
        let mut source = design(top, vec![child]);
        let inner = |reference: &str| Scope {
            items: HashMap::from([(
                9,
                Occurrence {
                    reference: reference.to_owned(),
                    ..Occurrence::default()
                },
            )]),
        };
        let used = |reference: &str| Occurrence {
            folder: "CHILD".to_owned(),
            inner: inner(reference),
            ..Occurrence::default()
        };
        source.occurrences = Some(Scope {
            items: HashMap::from([(5, used("R1")), (6, used("R2"))]),
        });
        let schematic = schematic(&source, &mut Notes::default()).unwrap();
        let symbol = &schematic.sheets[1].symbols[0];
        let paths = schematic.instances.iter().filter(|i| i.sheet == 1);
        let names: Vec<_> = paths.map(|i| symbol.designator_in(&i.path)).collect();
        assert_eq!(names, ["R1", "R2"]);
    }

    #[test]
    fn values_of_another_use_are_told() {
        // LG-CAPTURE-4.10
        let blocks = [5, 6].map(|id| block(id, "EN", Spot::new(i64::from(id) * 300, 0)));
        let top = Page {
            blocks: blocks.to_vec(),
            ..page("P1")
        };
        let child = Page {
            parts: vec![Part {
                id: 9,
                value: "10k".to_owned(),
                ..Part::default()
            }],
            ..page("P2")
        };
        let mut source = design(top, vec![child]);
        let used = |reference: &str, value: &str| {
            let properties = [("Value", value), ("Part Reference", reference)];
            let part = Occurrence {
                reference: reference.to_owned(),
                properties: properties
                    .map(|(n, v)| (n.to_owned(), v.to_owned()))
                    .to_vec(),
                ..Occurrence::default()
            };
            Occurrence {
                folder: "CHILD".to_owned(),
                inner: Scope {
                    items: HashMap::from([(9, part)]),
                },
                ..Occurrence::default()
            }
        };
        let mut told = |second: &str| {
            source.occurrences = Some(Scope {
                items: HashMap::from([(5, used("R1", "10k")), (6, used("R2", second))]),
            });
            let mut notes = Notes::default();
            schematic(&source, &mut notes).unwrap();
            let notes = notes.finish();
            let told = notes.iter().find(|n| n.code == "orcad.sch.use-values");
            told.map(|note| note.items.clone())
        };
        assert_eq!(told("10k"), None);
        assert_eq!(told("22k"), Some(vec!["R2".to_owned()]));
    }

    #[test]
    fn a_block_without_its_pages_is_told() {
        // LG-CAPTURE-4.8
        let mut own = block(5, "EN", Spot::default());
        own.reference = "IMU".to_owned();
        own.properties = vec![("Implementation".to_owned(), "TOP".to_owned())];
        let top = Page {
            blocks: vec![own],
            ..page("P1")
        };
        let mut notes = Notes::default();
        let schematic = schematic(&design(top, Vec::new()), &mut notes).unwrap();
        assert_eq!(schematic.sheets.len(), 1);
        let notes = notes.finish();
        assert_eq!(notes[0].code, "orcad.sch.block-missing");
        assert_eq!(notes[0].items, ["IMU"]);
    }

    #[test]
    fn a_bus_joins_a_port_line_by_line() {
        // LG-CAPTURE-4.11
        let bus = Wire {
            net: 3,
            ends: [Spot::new(-100, 50), Spot::new(0, 50)],
            is_bus: true,
            aliases: vec![Alias {
                name: "D[0..1]".to_owned(),
                at: Spot::new(-50, 50),
                ..Alias::default()
            }],
            ..Wire::default()
        };
        let top = Page {
            blocks: vec![block(5, "Q[1..0]", Spot::default())],
            nets: vec![(3, "D[0..1]".to_owned())],
            wires: vec![bus],
            ..page("P1")
        };
        let source = design(top, vec![page("P2")]);
        let schematic = schematic(&source, &mut Notes::default()).unwrap();
        let sheet = &schematic.sheets[0];
        let place = |name: &str| {
            let labels = sheet.labels.iter().chain(&sheet.sheet_symbols[0].pins);
            let mut found = labels.filter(|l| l.text.text == name);
            found.next().map(|l| l.text.position)
        };
        // The first line of the bus is on the first line of the port, though their numbers differ.
        assert!(place("D0").is_some());
        assert_eq!(place("D0"), place("Q1"));
        assert_eq!(place("D1"), place("Q0"));
    }
}
