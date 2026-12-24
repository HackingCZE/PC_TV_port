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

fn show(ui: &Ui) {
    let tiles: Vec<_> = TILES
        .with_borrow(|tiles| tiles.all(available()))
        .into_iter()
        .map(|tile| match tile {
            Tile::Flatpak(Installed { app, icon }) => ExtraApp {
                name: app.name.into(),
                icon,
                add: false,
            },
            Tile::Program(name) => ExtraApp {
                name: name.into(),
                ..Default::default()
            },
            Tile::Store => ExtraApp {
                add: true,
                ..Default::default()
            },
        })
        .collect();
    let last = tiles.len() as i32 - 1;
    ui.set_extra_apps(ModelRc::from(tiles.as_slice()));
    if ui.get_page() == Page::Apps {
        if tiles.is_empty() {
            navigation::go(ui, Page::Home, 3);
        } else {
            navigation::go(ui, Page::Apps, ui.get_focus_id().min(last));
        }
    } else if tiles.is_empty() && ui.get_page() == Page::Home && ui.get_focus_id() == 13 {
        ui.set_focus_id(3);
    }
}

/// OK on a tile of the page.
pub fn activate(menu: &MenuWindow, index: i32) {
    if menu.global::<Ui>().get_demo() {
        return store::open(menu);
    }
    let tiles = TILES.with_borrow(|tiles| tiles.all(available()));
    match tiles.into_iter().nth(index as usize) {
        Some(Tile::Flatpak(installed)) => launch(menu, &installed),
        Some(Tile::Program(name)) => {
            let started = open(menu, &name)
                || crate::developer::program(&name).is_some_and(|program| {
                    run(menu, Command::new(program), &name, Image::default())
                });
            if !started {
                menu.set_message(t("dev.failed").into());
            }
        }
        Some(Tile::Store) => store::open(menu),
        None => {}
    }
}

fn launch(menu: &MenuWindow, installed: &Installed) {
    let Installed { app, icon } = installed;
    if open(menu, &app.name) || run(menu, flathub::start(&app.id), &app.name, icon.clone()) {
        return;
    }
    menu.set_message(t("dev.failed").into());
}

/// Brings an app that runs already to the front. False if it does not run.
fn open(menu: &MenuWindow, name: &str) -> bool {
    let index = RUNNING.with_borrow(|running| {
        let mut alive = running.iter().filter(|app| app.alive);
        alive.position(|app| *app.name == *name)
    });
    index.is_some_and(|index| {
        bring(menu, index);
        true
    })
}

/// The app in this place of `Ui.opened`.
fn opened(index: usize) -> Option<(Pid, SharedString)> {
    RUNNING.with_borrow(|running| {
        let app = running.iter().filter(|app| app.alive).nth(index)?;
        Some((app.pid, app.name.clone()))
    })
}

fn windows(pid: Pid) -> Vec<u32> {
    desk::get()
        .map(|desk| desk.windows(pid.as_raw_nonzero().get()))
        .unwrap_or_default()
}

/// OK on an app in Running apps.
pub fn bring(menu: &MenuWindow, index: usize) {
    let Some((pid, _)) = opened(index) else {
        return;
    };
    front(menu, true);
    // The last one is the newest, such as a question over its main window.
    if let (Some(desk), Some(window)) = (desk::get(), windows(pid).last()) {
        desk.raise(*window);
    }
}

/// Whether an app covers the menu. Then the Home key is PC TV's, and the phone
/// controls the app.
fn front(menu: &MenuWindow, app: bool) {
    let ui = menu.global::<Ui>();
    if ui.get_app_front() != app {
        ui.set_app_front(app);
        if let Some(Err(error)) = desk::get().map(|desk| desk.grab(app)) {
            eprintln!("The Home key does not lead back from an app: {error}");
        }
    }
}

/// The menu got or lost the keyboard, also by Alt+Tab or because an app ended.
pub fn focused(menu: &MenuWindow, menu_has_it: bool) {
    let ui = menu.global::<Ui>();
    front(
        menu,
        !menu_has_it && ui.get_extra_running() > 0 && !ui.get_terminal_open(),
    );
}

fn raise_menu(menu: &MenuWindow) {
    if let (Some(desk), Some(window)) = (desk::get(), crate::chrome::surface::parent(menu)) {
        desk.raise(window);
    }
}

/// Home while an app is in front. The app goes on behind the menu.
pub fn home(menu: &MenuWindow) {
    let ui = menu.global::<Ui>();
    if !ui.get_app_front() {
        return;
    }
    ui.invoke_activity();
    front(menu, false);
    raise_menu(menu);
    navigation::go(&ui, Page::Home, 13);
}
