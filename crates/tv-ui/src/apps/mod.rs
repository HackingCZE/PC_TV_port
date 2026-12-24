//! My apps: Linux apps from Flathub, installed for this user through Flatpak,
//! and the programs added with `pctv app add`. The page with their tiles, those
//! that run, and the way from them back to the menu.
mod desk;
mod flathub;
pub mod store;
#[cfg(test)]
mod tests;

use crate::{ExtraApp, MenuWindow, Page, Ui, navigation, t};
use flathub::App;
use rustix::process::{Pid, Signal, kill_process_group, test_kill_process_group};
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, Timer};
use std::os::unix::process::CommandExt;
use std::time::{Duration, Instant};
use std::{cell::RefCell, path::Path, process::Command};

/// An installed app with its picture.
#[derive(Clone)]
struct Installed {
    app: App,
    icon: Image,
}

/// What a tile of the page does. They have the order of `Ui.extra-apps`.
#[derive(Clone)]
enum Tile {
    Flatpak(Installed),
    Program(String),
    Store,
}

#[derive(Default)]
struct Tiles {
    installed: Vec<Installed>,
    programs: Vec<String>,
}

impl Tiles {
    fn all(&self, store: bool) -> Vec<Tile> {
        let installed = self.installed.iter().cloned().map(Tile::Flatpak);
        let programs = self.programs.iter().cloned().map(Tile::Program);
        installed
            .chain(programs)
            .chain(store.then_some(Tile::Store))
            .collect()
    }
}

/// A program that PC TV has started.
struct Running {
    /// The first process, which is also the number of its group.
    pid: Pid,
    name: SharedString,
    icon: Image,
    since: Instant,
    /// The first process still runs.
    alive: bool,
    /// Its window was seen.
    shown: bool,
    /// It was asked to close.
    asked: bool,
}

thread_local! {
    static TILES: RefCell<Tiles> = RefCell::default();
    static RUNNING: RefCell<Vec<Running>> = const { RefCell::new(Vec::new()) };
}

/// Whether the system has flatpak. Without it there is only `pctv app add`.
fn available() -> bool {
    !cfg!(test) && Path::new(flathub::FLATPAK).is_file()
}

pub fn attach(menu: &MenuWindow) {
    if available() {
        show(&menu.global::<Ui>());
        refresh(menu);
    }
}

/// Reads which apps are installed.
fn refresh(menu: &MenuWindow) {
    let weak = menu.as_weak();
    std::thread::spawn(move || {
        let output = Command::new(flathub::FLATPAK).args(flathub::LIST).output();
        let text = output.map(|output| String::from_utf8_lossy(&output.stdout).into_owned());
        let found: Vec<_> = flathub::listed(&text.unwrap_or_default())
            .into_iter()
            .map(|app| (flathub::icon(&app.id), app))
            .collect();
        let _ = weak.upgrade_in_event_loop(move |menu| {
            let found = found.into_iter().map(|(icon, app)| {
                let icon = icon.map(|icon| {
                    let (width, height) = icon.dimensions();
                    let pixels = icon.as_raw();
                    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                        pixels, width, height,
                    ))
                });
                Installed {
                    app,
                    icon: icon.unwrap_or_default(),
                }
            });
            set_installed(&menu, found.collect());
        });
    });
}

fn set_installed(menu: &MenuWindow, installed: Vec<Installed>) {
    TILES.with_borrow_mut(|tiles| tiles.installed = installed);
    show(&menu.global::<Ui>());
    store::draw(menu);
}

/// The names added with `pctv app add`.
pub fn set_programs(ui: &Ui, names: Vec<String>) {
    TILES.with_borrow_mut(|tiles| tiles.programs = names);
    show(ui);
}
