//! A lab for the readers: it opens open source projects and any other file of the formats in the board, 3D,
//! schematic and library views of `ecad-egui`.

#![cfg_attr(
    not(test),
    warn(
        clippy::print_stderr,
        clippy::print_stdout,
        clippy::unwrap_in_result,
        clippy::unwrap_used
    )
)]
#![forbid(unsafe_code)]

mod app;
mod opened;
mod projects;
mod source;
mod views;
#[cfg(target_arch = "wasm32")]
mod web;

pub use app::App;
#[cfg(target_arch = "wasm32")]
pub use web::start;
