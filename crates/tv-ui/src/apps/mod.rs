//! My apps: Linux apps from Flathub, installed for this user through Flatpak,
//! and the programs added with `pctv app add`. The page with their tiles, those
//! that run, and the way from them back to the menu.
pub mod bar;
mod desk;
mod flathub;
pub mod store;
#[cfg(test)]
pub mod tests;

use crate::{ExtraApp, MenuWindow, Page, Ui, navigation, t};
use flathub::App;
use rustix::process::{Pid, Signal, kill_process_group, test_kill_process_group};
use slint::winit_030::WinitWindowAccessor;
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
    /// When it was asked to close.
    asked: Option<Instant>,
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
    bar::attach(menu);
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
        ui.invoke_app_tick();
    }
}

/// Whether the menu itself has the keyboard, as while an app has no window yet
/// or never opens one.
pub fn menu_in_front(menu: &MenuWindow) -> bool {
    let window = menu.window();
    window.with_winit_window(|window| window.has_focus()) == Some(true)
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

/// The menu comes over the app in front, which goes on behind it. The keys and
/// the phone are the menu's again.
pub fn behind(menu: &MenuWindow) {
    if menu.global::<Ui>().get_app_front() {
        front(menu, false);
        raise_menu(menu);
    }
}

/// Home while an app is in front.
pub fn home(menu: &MenuWindow) {
    let ui = menu.global::<Ui>();
    if !ui.get_app_front() {
        return;
    }
    ui.invoke_activity();
    behind(menu);
    // An app can come up over a page in Chrome or a video, which Home stops.
    navigation::leave(menu);
    navigation::go(&ui, Page::Home, 13);
}

/// Whether the user still waits for an app where it was started. The new window
/// has the keyboard by now, so `app-front` alone does not tell.
fn awaited(ui: &Ui) -> bool {
    ui.get_app_front()
        && matches!(ui.get_page(), Page::Apps | Page::Store | Page::Switcher)
        && !ui.get_locked()
        && !ui.get_updating()
        && !ui.get_asleep()
}

/// The first window of an app is there. It comes to the front, or behind the
/// menu if the user has gone back or something else covers the menu by now.
fn appeared(menu: &MenuWindow) {
    let waiting = RUNNING.with_borrow(|running| {
        let new = running.iter().filter(|app| app.alive && !app.shown);
        new.map(|app| app.pid).collect::<Vec<_>>()
    });
    for pid in waiting {
        let Some(window) = windows(pid).last().copied() else {
            continue;
        };
        RUNNING.with_borrow_mut(|running| {
            running
                .iter_mut()
                .filter(|app| app.pid == pid)
                .for_each(|app| app.shown = true);
        });
        match desk::get() {
            Some(desk) if awaited(&menu.global::<Ui>()) => desk.raise(window),
            _ => raise_menu(menu),
        }
    }
}

/// A key, text or the touchpad of the phone while an app is in front. The menu
/// behind it takes none of them.
pub fn phone(menu: &MenuWindow, url: &str, text: &str) {
    if url == "/key/home" {
        return home(menu);
    }
    if url == "/key/hold" {
        return menu.global::<Ui>().invoke_app_bar();
    }
    let Some(desk) = desk::get() else { return };
    if let Some(name) = url.strip_prefix("/key/") {
        if matches!(
            name,
            "up" | "down" | "left" | "right" | "ok" | "back" | "delete"
        ) {
            desk.press(name);
        }
    } else if url == "/text" {
        text.chars()
            .for_each(|c| desk.press(c.encode_utf8(&mut [0; 4])));
    }
}

/// How far two fingers move for one step of a mouse wheel.
const WHEEL: i32 = 40;

/// The steps of the wheel in a movement, and what is left for the next one.
fn steps(moved: i32) -> (i32, i32) {
    (moved / WHEEL, moved % WHEEL)
}

/// The phone's touchpad while an app is in front: a movement, or a click.
pub fn pointer(moved: Option<(i16, i16)>) {
    if let Some(desk) = desk::get() {
        let _ = match moved {
            Some((x, y)) => desk.motion(x, y),
            None => desk.click(1),
        };
    }
}

pub fn scroll(y: i16) {
    thread_local!(static LEFT: std::cell::Cell<i32> = const { std::cell::Cell::new(0) });
    let (clicks, left) = steps(LEFT.get() + i32::from(y));
    LEFT.set(left);
    if let Some(desk) = desk::get() {
        for _ in 0..clicks.unsigned_abs().min(20) {
            let _ = desk.click(if clicks < 0 { 4 } else { 5 });
        }
    }
}

/// Starts a program and counts it as running until it ends.
// ponytail: a program that leaves its window to another process and ends, as
// gnome-terminal does, stops counting too early.
fn run(menu: &MenuWindow, mut command: Command, name: &str, icon: Image) -> bool {
    desk::connect(&menu.as_weak());
    let Ok(mut child) = command.process_group(0).spawn() else {
        return false;
    };
    let pid = Pid::from_child(&child);
    RUNNING.with_borrow_mut(|running| {
        running.push(Running {
            pid,
            name: name.into(),
            icon,
            since: Instant::now(),
            alive: true,
            shown: false,
            asked: None,
        });
    });
    count(menu);
    front(menu, true);
    menu.set_message(t("app.starting").replace("{app}", name).into());
    let weak = menu.as_weak();
    std::thread::spawn(move || {
        let status = child.wait();
        let _ = weak.upgrade_in_event_loop(move |menu| {
            // One that fails right away has shown nothing.
            let failed = !status.is_ok_and(|status| status.success());
            if ended(pid)
                .is_some_and(|app| app.since.elapsed() < Duration::from_secs(10) && !app.asked)
                && failed
            {
                menu.set_message(t("dev.failed").into());
            }
            count(&menu);
        });
    });
    true
}

/// Shows what runs on Home and in Running apps.
fn count(menu: &MenuWindow) {
    let apps: Vec<_> = RUNNING.with_borrow(|running| {
        let alive = running.iter().filter(|app| app.alive);
        alive
            .map(|app| ExtraApp {
                name: app.name.clone(),
                icon: app.icon.clone(),
                add: false,
            })
            .collect()
    });
    let ui = menu.global::<Ui>();
    ui.set_extra_running(apps.len() as i32);
    ui.set_opened(ModelRc::from(apps.as_slice()));
    crate::show_running(&ui);
    // One that ended before it had a window never took the keyboard, so no
    // event tells that the menu is in front. Another may still be starting.
    let starting = RUNNING.with_borrow(|running| running.iter().any(|a| a.alive && !a.shown));
    if apps.is_empty() || (!starting && menu_in_front(menu)) {
        front(menu, false);
    }
}

struct Ended {
    since: Instant,
    asked: bool,
}

/// A program has ended. What it left running, as a script that starts an app
/// in the background does, is still closed by `end`.
fn ended(pid: Pid) -> Option<Ended> {
    RUNNING.with_borrow_mut(|running| {
        let app = running.iter_mut().find(|app| app.pid == pid)?;
        app.alive = false;
        let ended = Ended {
            since: app.since,
            asked: app.asked.is_some(),
        };
        // Also those that ended before and have left nothing by now, as the
        // system gives their numbers to other programs again.
        running.retain(|app| app.alive || test_kill_process_group(app.pid).is_ok());
        Some(ended)
    })
}

/// Closes the windows of a program as their own buttons do, so that it can save
/// or ask. False if it has none that can.
fn ask(pid: Pid) -> bool {
    let Some(desk) = desk::get() else {
        return false;
    };
    // All of them, not only the first that can.
    windows(pid)
        .into_iter()
        .filter(|window| desk.close(*window))
        .count()
        > 0
}

/// How long an app has to close before PC TV says that it is still open.
const CLOSES: Duration = Duration::from_secs(6);

/// Close in Running apps. The second time it ends the app without asking.
pub fn close(menu: &MenuWindow, index: usize) {
    let Some((pid, name)) = opened(index) else {
        return;
    };
    let again = RUNNING.with_borrow_mut(|running| {
        let app = running.iter_mut().find(|app| app.pid == pid);
        app.is_some_and(|app| app.asked.replace(Instant::now()).is_some())
    });
    if again || !ask(pid) {
        let _ = kill_process_group(pid, Signal::TERM);
    }
    let weak = menu.as_weak();
    Timer::single_shot(CLOSES, move || {
        let still =
            RUNNING.with_borrow(|running| running.iter().any(|app| app.pid == pid && app.alive));
        if let Some(menu) = weak.upgrade().filter(|_| still) {
            menu.set_message(t("app.still").replace("{app}", &name).into());
        }
    });
}

/// Close all, which the user has pressed.
pub fn close_all(menu: &MenuWindow) {
    let count = menu.global::<Ui>().get_extra_running() as usize;
    (0..count).for_each(|index| close(menu, index));
}

/// Ends all programs, each with what it has started itself, before the sign-in
/// screen shows. An app with windows gets a moment to save.
pub fn end(menu: &MenuWindow) {
    behind(menu);
    RUNNING.with_borrow_mut(|running| {
        running.retain_mut(|app| {
            app.asked = Some(Instant::now());
            if !app.alive || !ask(app.pid) {
                return kill_process_group(app.pid, Signal::TERM).is_ok();
            }
            let pid = app.pid;
            Timer::single_shot(Duration::from_secs(3), move || {
                if RUNNING.with_borrow(|running| running.iter().any(|app| app.pid == pid)) {
                    let _ = kill_process_group(pid, Signal::TERM);
                }
            });
            true
        });
    });
}

/// F10 in the design preview.
pub fn preview(menu: &MenuWindow) {
    let ui = menu.global::<Ui>();
    let app = |name: &str, add| ExtraApp {
        name: name.into(),
        add,
        ..Default::default()
    };
    ui.set_extra_apps(ModelRc::from([
        app("Kodi", false),
        app("VLC", false),
        app("", true),
    ]));
    navigation::go(&ui, Page::Apps, 0);
}
