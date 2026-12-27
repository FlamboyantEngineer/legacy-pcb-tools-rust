//! Where files come from: the folder or the address of the projects, a dialog, and files that are dropped.

use std::sync::{Arc, Mutex, PoisonError};

use eframe::egui::Context;

use crate::opened::Arrived;
use crate::projects::Project;

/// A title and the files that came under it.
type Delivery = (String, Vec<Arrived>);

/// Files that arrived since the last frame. Those of one entry belong together.
#[derive(Debug, Clone, Default)]
pub struct Inbox(Arc<Mutex<Vec<Delivery>>>);

impl Inbox {
    /// Puts files in and wakes the window up.
    pub fn put(&self, ctx: &Context, title: String, files: Vec<Arrived>) {
        let mut inbox = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        inbox.push((title, files));
        ctx.request_repaint();
    }

    /// Takes the last files that arrived. Older ones are of no interest any more.
    pub fn take(&self) -> Option<(String, Vec<Arrived>)> {
        let mut inbox = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *inbox).pop()
    }

    /// Gets the files of a project.
    pub fn open(&self, ctx: &Context, project: &Project) {
        if let (Some(content), Some(name)) = (project.built_in(), project.files.first()) {
            let files = vec![((*name).to_owned(), Ok(content.to_vec()))];
            self.put(ctx, project.name.to_owned(), files);
            return;
        }
        self.fetch(ctx, project);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn fetch(&self, ctx: &Context, project: &Project) {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("samples");
        let read = |file: &&str| {
            let content = std::fs::read(folder.join(project.local(file)));
            let content = content.map_err(|e| format!("{e}. Run python3 lab/fetch.py first."));
            ((*file).to_owned(), content)
        };
        let files = project.files.iter().map(read).collect();
        self.put(ctx, project.name.to_owned(), files);
    }

    #[cfg(target_arch = "wasm32")]
    fn fetch(&self, ctx: &Context, project: &Project) {
        let (inbox, ctx, project) = (self.clone(), ctx.clone(), project.clone());
        wasm_bindgen_futures::spawn_local(async move {
            let mut files = Vec::new();
            for file in &project.files {
                let address = format!("samples/{}", project.local(file));
                files.push(((*file).to_owned(), crate::web::fetch(&address).await));
            }
            inbox.put(&ctx, project.name.to_owned(), files);
        });
    }

    /// Asks for files with a dialog.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn ask(&self, ctx: &Context) {
        let paths = rfd::FileDialog::new().pick_files().unwrap_or_default();
        self.read_paths(ctx, &paths);
    }

    /// Asks for files with a dialog.
    #[cfg(target_arch = "wasm32")]
    pub fn ask(&self, ctx: &Context) {
        let (inbox, ctx) = (self.clone(), ctx.clone());
        wasm_bindgen_futures::spawn_local(async move {
            let picked = rfd::AsyncFileDialog::new().pick_files().await;
            let mut files = Vec::new();
            for file in picked.unwrap_or_default() {
                files.push((file.file_name(), Ok(file.read().await)));
            }
            inbox.put_named(&ctx, files);
        });
    }

    /// Reads files of this computer.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_paths(&self, ctx: &Context, paths: &[std::path::PathBuf]) {
        let read = |path: &std::path::PathBuf| {
            let name = path.file_name().unwrap_or(path.as_os_str());
            let content = std::fs::read(path).map_err(|e| e.to_string());
            (name.to_string_lossy().into_owned(), content)
        };
        self.put_named(ctx, paths.iter().map(read).collect());
    }

    /// Puts files in that are called by their first name.
    fn put_named(&self, ctx: &Context, files: Vec<Arrived>) {
        if let Some((name, _)) = files.first() {
            self.put(ctx, name.clone(), files);
        }
    }

    /// Takes the files that were dropped on the window.
    pub fn take_dropped(&self, ctx: &Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        let named = dropped.into_iter().map(|file| {
            let name = file
                .path()
                .file_name()
                .map(|n| n.to_string_lossy().into_owned());
            (name.unwrap_or_default(), file)
        });
        #[cfg(not(target_arch = "wasm32"))]
        self.put_named(
            ctx,
            named.map(|(name, file)| (name, file.bytes())).collect(),
        );
        #[cfg(target_arch = "wasm32")]
        {
            let named: Vec<_> = named.collect();
            let (inbox, ctx) = (self.clone(), ctx.clone());
            // A browser reads a dropped file later.
            wasm_bindgen_futures::spawn_local(async move {
                let mut files = Vec::new();
                for (name, file) in named {
                    files.push((name, file.bytes_async().await));
                }
                inbox.put_named(&ctx, files);
            });
        }
    }
}
