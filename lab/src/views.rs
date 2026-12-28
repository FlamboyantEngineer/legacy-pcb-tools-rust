//! The views of what is open. Each is made when it is shown first.

use std::sync::Arc;

use ecad_draw::board::{BoardOptions, board_drawing};
use ecad_draw::sheet::{SheetTheme, sheet_drawing_in};
use ecad_egui::scene3d::{NetHighlighter, Scene3dData};
use ecad_egui::{DrawingView, Highlight, ItemView, Scene3dView, layer_legend, scene_legend};
use ecad_model::layer::Side;
use eframe::egui::Ui;
use pcb_scene3d::SceneOptions;
use pcb_scene3d::loaders::EmbeddedModels;

use crate::opened::{Opened, Picked, part_named};

/// Which view is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// The board from above or below.
    Board,
    /// The board in 3D.
    Solid,
    /// One sheet of the schematic.
    Schematic,
    /// The symbols and footprints of a library.
    Library,
}

/// An entry of a library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    /// By index in `Design::symbols`.
    Symbol(usize),
    /// By index in `Design::footprints`.
    Footprint(usize),
}

/// The views.
#[derive(Default)]
pub struct Views {
    board: Option<(Side, DrawingView)>,
    solid: Option<(Scene3dView, NetHighlighter)>,
    sheet: Option<(usize, DrawingView)>,
    item: Option<(Item, ItemView)>,
}

impl Views {
    /// The view of the board from this side.
    fn board(&mut self, opened: &Opened, side: Side) -> Option<&mut DrawingView> {
        let board = opened.design.board.as_ref()?;
        let options = BoardOptions {
            side,
            ..BoardOptions::default()
        };
        let (shown, view) = self.board.get_or_insert_with(|| {
            let mut view = DrawingView::new(Arc::new(board_drawing(board, &options)));
            view.set_gpu(true);
            (side, view)
        });
        if *shown != side {
            view.set_side(board, &options);
            *shown = side;
        }
        Some(view)
    }

    /// Shows the board and gives what was clicked.
    pub fn show_board(
        &mut self,
        ui: &mut Ui,
        opened: &Opened,
        side: Side,
        picked: &Picked,
    ) -> Option<Picked> {
        let nets = opened.board_nets(picked);
        let parts = opened.board_parts(picked);
        let highlight = Highlight {
            dim_others: !nets.is_empty(),
            nets,
            selected: parts.into_iter().map(ecad_draw::Owner::Component).collect(),
        };
        let events = self.board(opened, side)?.show(ui, &highlight, &[]);
        Some(opened.pick_on_board(&events.clicked?))
    }

    /// Lists the layers of the board.
    pub fn board_layers(&mut self, ui: &mut Ui, opened: &Opened, side: Side) {
        if let Some(view) = self.board(opened, side) {
            layer_legend(ui, view);
        }
    }

    /// Lists what the 3D view shows.
    pub fn solid_layers(&mut self, ui: &mut Ui, opened: &Opened) {
        if let (Some(board), Some((view, _))) = (&opened.design.board, &mut self.solid) {
            scene_legend(ui, view, board);
        }
    }

    /// Brings what is picked into view.
    pub fn reveal(&mut self, opened: &Opened, picked: &Picked) {
        if let Some((_, view)) = &mut self.board {
            let parts = opened.board_parts(picked);
            let highlight = Highlight {
                nets: opened.board_nets(picked),
                selected: parts.into_iter().map(ecad_draw::Owner::Component).collect(),
                dim_others: true,
            };
            view.focus_highlight(&highlight, 5.0);
        }
        if let Some((instance, view)) = &mut self.sheet {
            view.reveal_owners(&opened.on_sheet(*instance, picked));
        }
    }

    /// Shows the board in 3D and gives what was clicked.
    pub fn show_solid(&mut self, ui: &mut Ui, opened: &Opened, picked: &Picked) -> Option<Picked> {
        let board = opened.design.board.as_ref()?;
        let (view, highlighter) = self.solid.get_or_insert_with(|| {
            let options = SceneOptions::default();
            let data = Scene3dData::build(board, &options, &mut EmbeddedModels);
            (
                Scene3dView::new(Arc::new(data)),
                NetHighlighter::new(SceneOptions::default()),
            )
        });
        let nets = opened.board_nets(picked);
        view.show_nets(ui.ctx(), highlighter, board, &nets);
        let clicked = view.show(ui, &opened.board_parts(picked)).clicked?;
        let part = clicked.and_then(|hit| board.components.get(hit.component?));
        Some(Picked {
            net: None,
            part: part.and_then(|c| part_named(&c.designator)),
        })
    }

    /// Shows a sheet instance and gives what was clicked.
    pub fn show_sheet(
        &mut self,
        ui: &mut Ui,
        opened: &Opened,
        instance: usize,
        picked: &Picked,
    ) -> Option<Picked> {
        let schematic = opened.design.schematic.as_ref()?;
        let shown = schematic.instances.get(instance)?;
        let sheet = schematic.sheets.get(shown.sheet)?;
        if self.sheet.as_ref().is_none_or(|(i, _)| *i != instance) {
            let theme = SheetTheme::for_format(opened.design.source.format);
            let drawing = sheet_drawing_in(sheet, &shown.path, &theme);
            self.sheet = Some((instance, DrawingView::new(Arc::new(drawing))));
        }
        let (_, view) = self.sheet.as_mut()?;
        let highlight = Highlight {
            selected: opened.on_sheet(instance, picked),
            ..Highlight::default()
        };
        let events = view.show(ui, &highlight, &[]);
        Some(opened.pick_on_sheet(instance, &events.clicked?))
    }

    /// Shows a symbol or a footprint.
    pub fn show_item(&mut self, ui: &mut Ui, opened: &Opened, item: Item) {
        if self.item.as_ref().is_none_or(|(i, _)| *i != item) {
            let design = &opened.design;
            let view = ItemView::new(design.source.format);
            let view = match item {
                Item::Symbol(i) => design.symbols.get(i).map(|s| view.with_symbol(s)),
                Item::Footprint(i) => design.footprints.get(i).map(|f| {
                    let options = SceneOptions::default();
                    let data = Scene3dData::build(f, &options, &mut EmbeddedModels);
                    view.with_footprint(f).with_model(Arc::new(data))
                }),
            };
            self.item = view.map(|view| (item, view));
        }
        if let Some((_, view)) = &mut self.item {
            view.show(ui, &std::collections::BTreeSet::new());
        }
    }
}
