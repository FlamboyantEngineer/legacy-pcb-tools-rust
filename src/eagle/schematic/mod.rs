//! Schematics and symbols of EAGLE.

mod drawing;
mod library;
mod page;
mod scope;
mod symbol;
mod values;
mod wiring;

use std::collections::{BTreeMap, HashMap, VecDeque};

use ecad_model::schematic::{SchSymbol, Schematic};
use ecad_model::{Diagnostic, Variant};

use super::Node;
use super::budget::Budget;
use crate::notes::Notes;
use drawing::Look;
pub(super) use library::full_name;
use library::{Libraries, Library, attributes, description, name};
use page::{Page, Shared, page_name};
use scope::{Definition, Scope};
use symbol::Values;

/// Most sheets that the module instances of a file make.
const MOST_SHEETS: usize = 2_000;

/// The schematic of a `.sch` file, and its assembly variants.
pub(super) fn schematic(
    file_name: &str,
    drawing: &Node,
    schematic: &Node,
    notes: &mut Notes,
) -> (Schematic, Vec<Variant>) {
    let budget = Budget::default();
    let libraries = Libraries::of(schematic, &budget);
    let modules: HashMap<&str, Definition<'_>> = schematic
        .list("modules")
        .map(|m| (name(m), Definition::of(m, &libraries)))
        .collect();
    let mut reader = Reader {
        file_name,
        look: Look::of(drawing),
        modules,
        globals: attributes(schematic.list("attributes")),
        variants: schematic
            .list("variantdefs")
            .map(|v| Variant::new(name(v)))
            .collect(),
        shown: HashMap::new(),
        budget: &budget,
        notes,
    };
    let top = Definition::of(schematic, &libraries);
    let mut out = reader.sheets(&top);
    if let Err(error) = out.try_build_instances() {
        let note = Diagnostic::warning("eagle.sch.too-many-modules", error.to_string());
        reader.notes.add(note, "");
    }
    if budget.is_spent() {
        let note = Diagnostic::warning(
            "eagle.sch.too-large",
            "The symbols and modules make too much to draw. Some are left out.",
        );
        reader.notes.add(note, "");
    }
    (out, reader.variants)
}

/// The symbols of a library.
pub(super) fn symbols(drawing: &Node, library: &Node, notes: &mut Notes) -> Vec<SchSymbol> {
    symbol::of_library(&Library::of(library), &Look::of(drawing), notes)
}

/// A use of the schematic or of a module.
struct Use<'r, 'a> {
    definition: &'r Definition<'a>,
    scope: Scope,
    /// The modules around it, itself included.
    around: Vec<&'a str>,
}

struct Reader<'r, 'a> {
    file_name: &'r str,
    look: Look,
    modules: HashMap<&'a str, Definition<'a>>,
    /// The attributes of the whole schematic.
    globals: BTreeMap<String, String>,
    variants: Vec<Variant>,
    /// What the global labels show, see [`Shared::shown`].
    shown: HashMap<String, String>,
    budget: &'r Budget,
    notes: &'r mut Notes,
}

impl Reader<'_, '_> {
    /// Reads the sheets, then those of the module instances on them, level by level. Each instance has sheets of its own,
    /// so that its parts and nets have the names that they have on the board.
    fn sheets(&mut self, top: &Definition<'_>) -> Schematic {
        let mut out = Schematic::default();
        let modules = std::mem::take(&mut self.modules);
        let mut uses = VecDeque::from([Use {
            definition: top,
            scope: Scope::default(),
            around: Vec::new(),
        }]);
        // How many sheets there will be, with those of the uses that wait.
        let mut promised = top.node.list("sheets").count();
        while let Some(this) = uses.pop_front() {
            self.variants_of(&this);
            let pages = this.definition.node.list("sheets").count();
            for (i, node) in this.definition.node.list("sheets").enumerate() {
                let values = SheetValues {
                    stem: stem(self.file_name),
                    number: i + 1,
                    count: pages,
                    headline: node.child("description").and(description(node)),
                    globals: &self.globals,
                };
                let shared = Shared {
                    look: &self.look,
                    notes: self.notes,
                    budget: self.budget,
                    shown: &mut self.shown,
                };
                let mut page = Page::new(this.definition, &this.scope, i, &values, shared);
                for instance in node.list("moduleinsts") {
                    let module = instance.attr("module").and_then(|m| modules.get(m));
                    let count = module.map_or(0, |m| m.node.list("sheets").count()).max(1);
                    let refused = match module {
                        None => Some("eagle.sch.missing-module"),
                        Some(m) if this.around.contains(&name(m.node)) => {
                            Some("eagle.sch.module-in-itself")
                        }
                        Some(m) if promised + count > MOST_SHEETS || !self.budget.take(m.size) => {
                            Some("eagle.sch.too-many-modules")
                        }
                        Some(_) => None,
                    };
                    if let Some(code) = refused {
                        page.shared.notes.add(refusal(code), name(instance));
                    }
                    // Each instance has the ports of its module.
                    let ports =
                        |m: &&Definition<'_>| self.budget.take(m.node.list("ports").count());
                    let Some(module) = module.filter(ports) else {
                        continue;
                    };
                    let scope = this.scope.inside(this.definition, instance, module.node);
                    // One without its sheets is a single box.
                    let shown = if refused.is_none() { count } else { 1 };
                    let files: Vec<String> = (0..shown)
                        .map(|i| module_file(self.file_name, &scope, i))
                        .collect();
                    page.module(instance, module.node, &files);
                    if refused.is_none() {
                        promised += count;
                        let around = this.around.iter().copied();
                        uses.push_back(Use {
                            definition: module,
                            scope,
                            around: around.chain([name(module.node)]).collect(),
                        });
                    }
                }
                let mut sheet = page.read(node);
                (sheet.name, sheet.file_name) = if this.scope.is_module() {
                    let own = this.scope.path.trim_end_matches(':');
                    (
                        page_name(own, i),
                        module_file(self.file_name, &this.scope, i),
                    )
                } else {
                    (values.sheet_name(), self.file_name.to_owned())
                };
                sheet.title_block = values.title_block();
                out.sheets.push(sheet);
            }
        }
        out
    }

    /// Adds what the variants change about the parts of a scope.
    fn variants_of(&mut self, this: &Use<'_, '_>) {
        // Those of a module have names of their own.
        if this.scope.is_module() {
            return;
        }
        for part in this.definition.node.list("parts") {
            for change in part.all("variant") {
                let named = |v: &&mut Variant| v.name == name(change);
                let Some(variant) = self.variants.iter_mut().find(named) else {
                    continue;
                };
                let entry = variant.part_mut(&this.scope.part(name(part)));
                if change.attr("populate") == Some("no") {
                    entry.dnp = Some(true);
                }
                if let Some(value) = change.attr("value") {
                    entry.fields.insert("Value".to_owned(), value.to_owned());
                }
            }
        }
    }
}

fn refusal(code: &str) -> Diagnostic {
    let message = match code {
        "eagle.sch.missing-module" => {
            "A module instance names a module that the file does not have."
        }
        "eagle.sch.module-in-itself" => {
            "A module contains itself. The inner instance is shown without its sheets."
        }
        _ => "The module instances make too many sheets. The sheets of the last ones are left out.",
    };
    Diagnostic::warning(code, message)
}

/// The name of the file without its folder and its extension.
fn stem(file_name: &str) -> &str {
    let file = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    file.rsplit_once('.').map_or(file, |(stem, _)| stem)
}

/// Names a sheet of a module instance, which has no file of its own.
fn module_file(file_name: &str, scope: &Scope, page: usize) -> String {
    let own = scope.path.trim_end_matches(':');
    format!("{file_name}#{}", page_name(own, page))
}

/// What the texts of a sheet stand for.
struct SheetValues<'r> {
    stem: &'r str,
    number: usize,
    count: usize,
    headline: Option<String>,
    globals: &'r BTreeMap<String, String>,
}

impl SheetValues<'_> {
    fn sheet_name(&self) -> String {
        let by_number = || {
            if self.count == 1 {
                self.stem.to_owned()
            } else {
                format!("Sheet {}", self.number)
            }
        };
        self.headline.clone().unwrap_or_else(by_number)
    }

    fn title_block(&self) -> BTreeMap<String, String> {
        let mut block = self.globals.clone();
        for (own, names) in [
            ("title", &["TITLE"][..]),
            ("revision", &["REVISION", "REV", "VERSION"]),
            ("date", &["DATE"]),
            ("company", &["COMPANY"]),
            ("drawn_by", &["AUTHOR", "DESIGNER", "DRAWN_BY"]),
        ] {
            let value = names.iter().find_map(|n| self.globals.get(*n));
            block.extend(value.map(|v| (own.to_owned(), v.clone())));
        }
        block
            .entry("title".to_owned())
            .or_insert_with(|| self.stem.to_owned());
        block.insert("sheet_number".to_owned(), self.number.to_string());
        block.insert("sheet_count".to_owned(), self.count.to_string());
        block
    }
}

impl Values for SheetValues<'_> {
    fn value(&self, name: &str) -> Option<String> {
        match name {
            "DRAWING_NAME" => Some(self.stem.to_owned()),
            "SHEET" | "SHEET_TOTAL" => Some(format!("{}/{}", self.number, self.count)),
            "SHEETNR" | "SHEETNR_TOTAL" => Some(self.number.to_string()),
            "SHEETS" | "SHEETS_TOTAL" => Some(self.count.to_string()),
            "SHEET_HEADLINE" => self.headline.clone(),
            // Dates of the last change and of printing are not in the file.
            _ => self.globals.get(name).cloned(),
        }
    }
}
