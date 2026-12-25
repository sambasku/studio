// a window of its own, without a terminal next to it
#![cfg_attr(windows, windows_subsystem = "windows")]

mod ui;

fn main() {
    ui::run();
}
