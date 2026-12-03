#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod location;
mod scheduler;
mod tray;
mod wallpaper;

fn main() -> anyhow::Result<()> {
    app::run()
}
