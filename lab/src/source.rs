//! Where files come from: the folder or the address of the projects, a dialog, and files that are dropped.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use eframe::egui::Context;

use crate::opened::Arrived;
use crate::projects::Project;

/// A title and the files that came under it.
type Delivery = (String, Vec<Arrived>);

/// Files that were asked for. Those of one delivery belong together.
#[derive(Debug, Clone, Default)]
pub struct Inbox(Arc<Mutex<Asked>>);

#[derive(Debug, Default)]
struct Asked {
    /// The number of the last request.
    last: u64,
    /// What arrived for it since the last frame.
    arrived: Option<Delivery>,
}

/// The number of a request for files. Only the last request counts, however late the others arrive.
#[derive(Debug, Clone, Copy)]
pub struct Ticket(u64);

impl Inbox {
    fn asked(&self) -> MutexGuard<'_, Asked> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts a request for files. What was asked for before is of no interest any more.
    pub fn request(&self) -> Ticket {
        let mut asked = self.asked();
        asked.last += 1;
        asked.arrived = None;
        Ticket(asked.last)
    }

    /// Puts files in and wakes the window up, unless something else was asked for since.
    pub fn put(&self, ctx: &Context, ticket: Ticket, title: String, files: Vec<Arrived>) {
        let mut asked = self.asked();
        if asked.last == ticket.0 {
            asked.arrived = Some((title, files));
            ctx.request_repaint();
        }
    }

    /// Takes the files that arrived.
    pub fn take(&self) -> Option<(String, Vec<Arrived>)> {
        self.asked().arrived.take()
    }

    /// Gets the files of a project.
    pub fn open(&self, ctx: &Context, project: &Project) {
        if let (Some(content), Some(name)) = (project.built_in(), project.files.first()) {
            let files = vec![((*name).to_owned(), Ok(content.to_vec()))];
            self.put(ctx, self.request(), project.name.to_owned(), files);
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
        let ticket = self.request();
        let files = project.files.iter().map(read).collect();
        self.put(ctx, ticket, project.name.to_owned(), files);
    }

    #[cfg(target_arch = "wasm32")]
    fn fetch(&self, ctx: &Context, project: &Project) {
        let (inbox, ctx, project) = (self.clone(), ctx.clone(), project.clone());
        let ticket = self.request();
        wasm_bindgen_futures::spawn_local(async move {
            let mut files = Vec::new();
            for file in &project.files {
                let address = format!("samples/{}", project.local(file));
                files.push(((*file).to_owned(), crate::web::fetch(&address).await));
            }
            inbox.put(&ctx, ticket, project.name.to_owned(), files);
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
            // A dialog that was closed asks for nothing.
            let Some(picked) = picked else { return };
            let ticket = inbox.request();
            let mut files = Vec::new();
            for file in picked {
                files.push((file.file_name(), Ok(file.read().await)));
            }
            inbox.put_named(&ctx, ticket, files);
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
        if !paths.is_empty() {
            self.put_named(ctx, self.request(), paths.iter().map(read).collect());
        }
    }

    /// Puts files in that are called by their first name.
    fn put_named(&self, ctx: &Context, ticket: Ticket, files: Vec<Arrived>) {
        if let Some((name, _)) = files.first() {
            self.put(ctx, ticket, name.clone(), files);
        }
    }

    /// Takes the files that were dropped on the window.
    pub fn take_dropped(&self, ctx: &Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        let ticket = self.request();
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
            ticket,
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
                inbox.put_named(&ctx, ticket, files);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::Context;

    use super::Inbox;

    #[test]
    fn only_what_was_asked_for_last_arrives() {
        // LG-LAB-1.1
        let (inbox, ctx) = (Inbox::default(), Context::default());
        let (slow, quick) = (inbox.request(), inbox.request());
        let file = |name: &str| vec![(name.to_owned(), Ok(Vec::new()))];
        inbox.put(&ctx, quick, "quick".to_owned(), file("quick.brd"));
        assert_eq!(
            inbox.take().map(|(title, _)| title),
            Some("quick".to_owned())
        );
        inbox.put(&ctx, slow, "slow".to_owned(), file("slow.brd"));
        assert_eq!(inbox.take(), None);
    }
}
