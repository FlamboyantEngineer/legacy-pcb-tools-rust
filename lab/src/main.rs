//! Starts the lab: `legacy-pcb-lab [FILE...]`, `legacy-pcb-lab project=NAME`, or its web page.

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Legacy PCB lab")
        .with_inner_size([1440.0, 900.0]);
    let options = eframe::NativeOptions {
        viewport,
        depth_buffer: 24,
        multisampling: 4,
        ..eframe::NativeOptions::default()
    };
    let make: eframe::AppCreator<'static> =
        Box::new(move |cc| Ok(Box::new(legacy_pcb_lab::App::new(&cc.egui_ctx, &words))));
    eframe::run_native("legacy-pcb-lab", options, make)
}

#[cfg(target_arch = "wasm32")]
fn main() {
    legacy_pcb_lab::start();
}
