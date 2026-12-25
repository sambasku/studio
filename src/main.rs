// a window of its own, without a terminal next to it
#![cfg_attr(windows, windows_subsystem = "windows")]

mod ui;

fn main() {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|s| s == "--maestro") {
        match studio::maestro::command(&args.collect::<Vec<_>>()) {
            Ok(message) => println!("{message}"),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return;
    }
    ui::run();
}
