//! MyHelpy: a tiny desktop pet. Linux (Wayland layer-shell) and Windows backends
//! share the pet logic, sprites, UI drawing and settings.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod agent;
mod chat;
mod cli;
mod clipboard;
mod config;
mod dialog;
mod music;
mod perms;
mod pet;
mod services;
mod sprites;
mod ui;

#[cfg(unix)]
mod wayland;
#[cfg(windows)]
mod win;

fn main() {
    let cfg = cli::parse_args();
    #[cfg(unix)]
    wayland::run(cfg);
    #[cfg(windows)]
    win::run(cfg);
}
