//! MyHelpy: a tiny desktop pet. Linux (Wayland layer-shell) and Windows backends
//! share the pet logic, sprites, UI drawing and settings.
#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(windows, allow(dead_code))]

#[cfg(unix)]
mod agent;
#[cfg(unix)]
mod chat;
mod cli;
#[cfg(unix)]
mod clipboard;
mod config;
#[cfg(unix)]
mod dialog;
#[cfg(unix)]
mod music;
#[cfg(unix)]
mod perms;
mod pet;
#[cfg(unix)]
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
