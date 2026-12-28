//! Tiles Snow: snow falls over the desktop and piles up on open windows.
//! This file only lists the parts. Those below the line exist twice: next to this file for Windows, in `mac` for the Mac.
#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]

mod art;
mod beat;
mod panel;
mod pile;
mod settings;
mod snow;
mod sprites;
mod stage;
// ---
#[cfg_attr(target_os = "macos", path = "mac/app.rs")]
mod app;
#[cfg_attr(target_os = "macos", path = "mac/audio.rs")]
mod audio;
#[cfg_attr(target_os = "macos", path = "mac/desktop.rs")]
mod desktop;
#[cfg_attr(target_os = "macos", path = "mac/gfx.rs")]
mod gfx;
mod lang;

fn main() -> impl std::process::Termination {
    app::run()
}
