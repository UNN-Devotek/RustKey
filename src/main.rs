#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod canvas;
mod config;
mod engine;
mod key;
mod platform;
mod shared;
mod ui;
mod winmsg;

fn main() {
    if let Err(message) = platform::run() {
        platform::show_error(&message);
        std::process::exit(1);
    }
}
