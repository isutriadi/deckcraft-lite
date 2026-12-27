//! DeckCraft for the Raspberry Pi 1: the desktop presentation engine in a classic window.
//!
//! Everything is painted by the CPU into one window-sized canvas. A key repaints only the
//! rectangles it changed, and nothing runs between events.
mod answers;
mod app;
mod appicon;
mod canvas;
mod chrome;
mod colors;
mod dialogs;
mod effects;
mod files;
mod fonts;
mod form;
mod icons;
mod input;
mod lang;
mod masks;
mod menu;
mod panes;
mod player;
mod show;
mod tools;
mod view;
mod xwin;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const TITLE: &str = "Ruztpi DeckCraft";

fn main() -> Result<()> {
    let args: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    match args.first().and_then(|a| a.to_str()) {
        Some("--version") => println!("{TITLE} {}", env!("CARGO_PKG_VERSION")),
        Some("--check-runtime") => {
            let libc = if cfg!(target_env = "musl") { "musl" } else { "gnu" };
            println!("{TITLE}: {} / {libc} (executable loaded, X11 not tested)", std::env::consts::ARCH);
        }
        _ => return app::run(&args),
    }
    Ok(())
}
