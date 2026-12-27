//! The window: the projects on the left, the views in the middle, layers, nets and notes on the right.

use ecad_model::Severity;
use ecad_model::layer::Side;
use eframe::egui::{self, CentralPanel, Context, Panel, RichText, ScrollArea, Ui};
use rusty_components::{
    Banner, Button, List, ListRow, SearchField, SegmentedChoice, Select, Size, Tone,
};

use crate::opened::{Opened, Picked};
use crate::projects::{Project, projects};
use crate::source::Inbox;
use crate::views::{Item, Tab, Views};

/// How many nets the list shows. The search finds the others.
const NETS_SHOWN: usize = 200;

/// What the list on the right holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SideList {
    Layers,
    Nets,
    Notes,
}

/// The lab.
pub struct App {
    projects: Vec<Project>,
    inbox: Inbox,
    /// What is being fetched.
    waiting: Option<String>,
    title: String,
    opened: Opened,
    views: Views,
    tab: Tab,
    side: Side,
    instance: usize,
    item: Item,
    list: SideList,
    search: String,
    picked: Picked,
}

impl App {
    /// The lab with what the words ask for: `project=` and a part of a name, `view=3d`, `view=schematic`,
    /// `view=library`, or paths of files. Without any it opens the first project.
    pub fn new(ctx: &Context, words: &[String]) -> Self {
        rusty_theme::install(ctx, rusty_theme::Flavor::default());
        ctx.set_theme(egui::Theme::Dark);
        let mut app = Self {
            projects: projects(),
            inbox: Inbox::default(),
            waiting: None,
            title: String::new(),
            opened: Opened::default(),
            views: Views::default(),
            tab: Tab::Board,
            side: Side::Top,
            instance: 0,
            item: Item::Symbol(0),
            list: SideList::Layers,
            search: String::new(),
            picked: Picked::default(),
        };
        let value = |name: &str| words.iter().find_map(|w| w.strip_prefix(name));
        match value("view=") {
            Some("3d") => app.tab = Tab::Solid,
            Some("schematic") => app.tab = Tab::Schematic,
            Some("library") => app.tab = Tab::Library,
            Some(_) | None => {}
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let paths = words.iter().filter(|w| !w.contains('='));
            let paths: Vec<std::path::PathBuf> = paths.map(Into::into).collect();
            if !paths.is_empty() {
                app.inbox.read_paths(ctx, &paths);
                return app;
            }
        }
        let wanted = value("project=").unwrap_or_default().to_lowercase();
        let project = app
            .projects
            .iter()
            .find(|p| p.name.to_lowercase().contains(&wanted));
        if let Some(project) = project.cloned() {
            app.open(ctx, &project);
        }
        app
    }

    fn open(&mut self, ctx: &Context, project: &Project) {
        self.waiting = Some(project.name.to_owned());
        self.inbox.open(ctx, project);
    }

    fn receive(&mut self) {
        let Some((title, files)) = self.inbox.take() else {
            return;
        };
        self.waiting = None;
        self.title = title;
        self.opened = Opened::read(files);
        self.views = Views::default();
        self.picked = Picked::default();
        self.search.clear();
        self.instance = 0;
        let design = &self.opened.design;
        self.item = if design.symbols.is_empty() {
            Item::Footprint(0)
        } else {
            Item::Symbol(0)
        };
        let tabs = self.tabs();
        if !tabs.iter().any(|(tab, _)| *tab == self.tab) {
            self.tab = tabs.first().map_or(Tab::Board, |(tab, _)| *tab);
        }
    }

    /// The views that what is open has something for.
    fn tabs(&self) -> Vec<(Tab, &'static str)> {
        let design = &self.opened.design;
        let has_items = !(design.symbols.is_empty() && design.footprints.is_empty());
        let tabs = [
            (design.board.is_some(), Tab::Board, "Board"),
            (design.board.is_some(), Tab::Solid, "3D"),
            (design.schematic.is_some(), Tab::Schematic, "Schematic"),
            (has_items, Tab::Library, "Library"),
        ];
        let there = tabs.into_iter().filter(|(is_there, ..)| *is_there);
        there.map(|(_, tab, name)| (tab, name)).collect()
    }

    fn pick(&mut self, picked: Picked) {
        self.instance = self.opened.sheet_with(&picked, self.instance);
        self.picked = picked;
    }

    fn project_list(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.heading("Legacy PCB lab");
        ui.label("OrCAD, EAGLE and PADS files");
        ui.add_space(8.0);
        if ui.add(Button::new("Open files…")).clicked() {
            self.inbox.ask(ui.ctx());
        }
        ui.label(RichText::new("or drop a board and its schematic here").weak());
        ui.add_space(8.0);
        let mut chosen = None;
        let formats = self.projects.chunk_by(|a, b| a.format == b.format);
        for of_format in formats {
            let Some(format) = of_format.first().map(|p| p.format) else {
                continue;
            };
            ui.add_space(8.0);
            ui.strong(format);
            List::new(format).label(format).show(ui, |list| {
                for project in of_format {
                    let is_open = self.title == project.name;
                    let row = ListRow::new(project.name, project.name)
                        .meta(project.license)
                        .size(Size::Sm)
                        .current(is_open)
                        .action();
                    if list.row(row).clicked() {
                        chosen = Some(project.clone());
                    }
                }
            });
        }
        if let Some(project) = chosen {
            self.open(ui.ctx(), &project);
        }
    }

    fn bar(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            let tabs = self.tabs();
            if !tabs.is_empty() {
                ui.add(SegmentedChoice::new(&mut self.tab, tabs).label("View"));
            }
            match self.tab {
                Tab::Board => {
                    let sides = [(Side::Top, "Top"), (Side::Bottom, "Bottom")];
                    ui.add(SegmentedChoice::new(&mut self.side, sides).label("Side"));
                }
                Tab::Schematic => {
                    if let Some(schematic) = &self.opened.design.schematic {
                        let titles = schematic.instance_titles().into_iter().enumerate();
                        ui.add(Select::new(&mut self.instance, titles).label("Sheet"));
                    }
                }
                Tab::Library => {
                    let items = self.items();
                    ui.add(Select::new(&mut self.item, items).label("Part"));
                }
                Tab::Solid => {}
            }
            if let Some(project) = self.projects.iter().find(|p| p.name == self.title) {
                if project.built_in().is_none() {
                    ui.hyperlink_to(project.repository, project.page());
                }
            } else {
                ui.label(&self.title);
            }
            let picked = [("Net", &self.picked.net), ("Part", &self.picked.part)];
            for (what, name) in picked {
                if let Some(name) = name {
                    ui.strong(format!("{what} {name}"));
                }
            }
        });
    }

    /// The symbols and footprints of a library, with their names.
    fn items(&self) -> Vec<(Item, String)> {
        let design = &self.opened.design;
        let symbols = design.symbols.iter().enumerate();
        let symbols = symbols.map(|(i, s)| (Item::Symbol(i), format!("Symbol {}", s.lib_id)));
        let footprints = design.footprints.iter().enumerate();
        let footprints = footprints.map(|(i, f)| {
            let name = f.components.first().map_or("", |c| c.footprint.as_str());
            (Item::Footprint(i), format!("Footprint {name}"))
        });
        symbols.chain(footprints).collect()
    }

    fn lists(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        let notes = self.opened.design.diagnostics.len() + self.opened.refused.len();
        let lists = [
            (SideList::Layers, "Layers".to_owned()),
            (SideList::Nets, "Nets".to_owned()),
            (SideList::Notes, format!("Notes {notes}")),
        ];
        ui.add(SegmentedChoice::new(&mut self.list, lists).label("List"));
        ui.add_space(8.0);
        match self.list {
            SideList::Layers => {
                ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| match self.tab {
                        Tab::Solid => self.views.solid_layers(ui, &self.opened),
                        Tab::Board => self.views.board_layers(ui, &self.opened, self.side),
                        Tab::Schematic | Tab::Library => {
                            ui.label("Layers are listed for a board.");
                        }
                    });
            }
            SideList::Nets => self.net_list(ui),
            SideList::Notes => {
                ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| self.notes(ui));
            }
        }
    }

    fn net_list(&mut self, ui: &mut Ui) {
        SearchField::new("Search nets", &mut self.search)
            .placeholder("Search nets")
            .show(ui);
        let search = self.search.to_uppercase();
        let found = self
            .opened
            .nets
            .iter()
            .filter(|(name, _)| name.contains(&search));
        let mut chosen = None;
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            List::new("nets").label("Nets").show(ui, |list| {
                for (name, title) in found.take(NETS_SHOWN) {
                    let is_picked = self.picked.net.as_ref() == Some(name);
                    let row = ListRow::new(name, title).size(Size::Sm).current(is_picked);
                    if list.row(row.action()).clicked() {
                        chosen = Some(Picked {
                            net: Some(name.clone()),
                            part: None,
                        });
                    }
                }
            });
        });
        if let Some(picked) = chosen {
            self.pick(picked);
            self.views.reveal(&self.opened, &self.picked);
        }
    }

    fn notes(&self, ui: &mut Ui) {
        for (i, why) in self.opened.refused.iter().enumerate() {
            let note = Banner::new(("refused", i)).tone(Tone::Danger);
            note.title("Not opened").description(why).show(ui);
        }
        for (i, note) in self.opened.design.diagnostics.iter().enumerate() {
            let tone = match note.severity {
                Severity::Error => Tone::Danger,
                Severity::Warning => Tone::Warning,
                Severity::Info => Tone::Info,
            };
            let banner = Banner::new(("note", i)).tone(tone).title(&note.message);
            banner.description(note.items.join(", ")).show(ui);
        }
        if self.opened.refused.is_empty() && self.opened.design.diagnostics.is_empty() {
            ui.label("Everything in the files was read.");
        }
    }

    fn view(&mut self, ui: &mut Ui) {
        let (opened, picked) = (&self.opened, &self.picked);
        let clicked = match self.tab {
            Tab::Board => self.views.show_board(ui, opened, self.side, picked),
            Tab::Solid => self.views.show_solid(ui, opened, picked),
            Tab::Schematic => self.views.show_sheet(ui, opened, self.instance, picked),
            Tab::Library => {
                self.views.show_item(ui, opened, self.item);
                None
            }
        };
        if let Some(picked) = clicked {
            self.pick(picked);
        }
    }

    /// Draws the window.
    pub fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.inbox.take_dropped(&ctx);
        self.receive();
        Panel::left("projects").default_size(250.0).show(ui, |ui| {
            ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| self.project_list(ui));
        });
        Panel::right("lists")
            .default_size(290.0)
            .show(ui, |ui| self.lists(ui));
        Panel::top("bar").show(ui, |ui| self.bar(ui));
        CentralPanel::default().show(ui, |ui| {
            if let Some(name) = &self.waiting {
                ui.label(format!("Opening {name}…"));
            } else if self.tabs().is_empty() {
                self.notes(ui);
            } else {
                self.view(ui);
            }
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}
