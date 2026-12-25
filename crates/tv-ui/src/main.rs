mod about;
mod apps;
mod chrome;
mod clicks;
mod connectivity;
mod device;
mod developer;
mod display;
mod entry;
mod i18n;
mod keyboard;
mod panel;
mod icons;
mod intro;
mod media;
mod navigation;
mod password;
mod phone;
mod power;
mod power_button;
mod preferences;
mod remote;
mod running;
mod setup;
mod signin;
mod sites;
mod sleep;
mod sound;
mod timezone;
mod indicators;
mod tls;
mod updates;
mod view_model;
mod wallpaper;

use chrono::{Datelike, Local};
use i18n::t;
use slint::{Model, ModelRc};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{cell::RefCell, rc::Rc, thread};
use tv_core::{memory::Memory, protocol};
use view_model::MemoryView;

slint::include_modules!();

fn config_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|p| p.join("pc-tv-port"))
}

fn time_text(time: chrono::NaiveTime, twelve_hour: bool) -> String {
    time.format(if twelve_hour { "%-I:%M %p" } else { "%H:%M" })
        .to_string()
}

fn clock(ui: &Ui) {
    let now = Local::now();
    let time = if ui.get_demo() {
        chrono::NaiveTime::from_hms_opt(19, 42, 0).unwrap()
    } else {
        now.time()
    };
    ui.set_time(time_text(time, ui.get_format() == 1).into());
    if ui.get_demo() {
        return;
    }
    ui.set_date(
        t("date")
            .replace(
                "{weekday}",
                t(&format!("day.{}", now.weekday().number_from_monday())),
            )
            .replace("{month}", t(&format!("month.{}", now.month())))
            .replace("{day}", &now.day().to_string())
            .into(),
    );
}

fn status(ui: &Ui, mut state: [u8; 4]) {
    if ui.get_chrome_paused() {
        state[0] = 2;
    }
    for (kept, state) in ui.get_kept().iter().zip(&mut state[1..]) {
        if kept {
            *state = 2;
        }
    }
    // The apps that PC TV does not come with are the ones from 4 on.
    let others = 4..4 + ui.get_opened().row_count() as i32;
    let active: Vec<_> = (0..4)
        .filter(|&i| state[i as usize] == 2)
        .chain(others)
        .collect();
    // The tiles move up when one goes, and the focus would be on another's.
    if ui.get_page() == Page::Switcher && active.len() != ui.get_active().row_count() {
        ui.set_focus_id(0);
        ui.set_offset(0);
    }
    ui.set_active(ModelRc::from(active.as_slice()));
    ui.set_running(ModelRc::from(&state.map(|s| s == 2)[..]));
    ui.set_missing(ModelRc::from(&state.map(|s| s == 0)[..]));
}

/// Which of Video, Photos and Files are left open. Chrome stays as it was.
fn show_kept(ui: &Ui, kept: [bool; 3]) {
    ui.set_kept(ModelRc::from(&kept[..]));
    let first = |list: ModelRc<bool>| list.row_data(0).unwrap_or_default();
    let chrome = match (first(ui.get_missing()), first(ui.get_running())) {
        (true, _) => 0,
        (_, running) => 1 + u8::from(running),
    };
    status(ui, [chrome, 1, 1, 1]);
}

/// The apps that run after one of those from My apps has started or ended.
fn show_running(ui: &Ui) {
    let kept = ui.get_kept();
    show_kept(ui, [0, 1, 2].map(|i| kept.row_data(i).unwrap_or_default()));
}

fn dashboard(demo: bool) -> Result<MenuWindow, slint::PlatformError> {
    build_dashboard(demo).map(|(window, _)| window)
}

/// Graphics drivers of virtual machines. They expose a render device but draw
/// OpenGL on the CPU, which measured 15 times slower than the software renderer.
const VIRTUAL_GPUS: [&str; 6] = [
    "vmwgfx",
    "virtio_gpu",
    "vboxvideo",
    "bochs-drm",
    "qxl",
    "hyperv_drm",
];

/// Draw with the GPU when the kernel exposes a real one, otherwise on the CPU.
/// `SLINT_BACKEND=winit-software` or `winit-femtovg` overrides the choice.
// ponytail: a driver name only suggests a usable GPU. Query the GL renderer
// string if a real card without a working driver turns up.
fn select_renderer() {
    let mut selector = slint::BackendSelector::new();
    if std::env::var_os("SLINT_BACKEND").is_none() {
        let gpu = std::fs::read_dir("/sys/class/drm").is_ok_and(|nodes| {
            nodes.flatten().any(|node| {
                node.file_name().as_encoded_bytes().starts_with(b"renderD")
                    && std::fs::read_link(node.path().join("device/driver"))
                        .is_ok_and(|driver| !VIRTUAL_GPUS.iter().any(|v| driver.ends_with(v)))
            })
        });
        selector = selector.renderer_name(if gpu { "femtovg" } else { "software" }.into());
    }
    // Always attached, because the readout can be switched on in Settings later.
    selector = selector.with_winit_custom_application_handler(FrameMeter::default());
    selector = selector.with_winit_window_attributes_hook(apps::bar::attributes);
    // Fails once a platform exists, as in tests and for later windows.
    let _ = selector.select();
}

/// `PC_TV_FPS=1` shows redraws per second and the time each one took in the
/// window title and in a corner of the screen. It covers what Slint draws, so native fullscreen Chrome
/// frames are not counted. An idle screen keeps its last reading.
// The text and, for fullscreen Chrome frames that bypass Slint, when it was set.
static FRAME_READING: std::sync::Mutex<(String, Option<Instant>)> =
    std::sync::Mutex::new((String::new(), None));

/// The frame readout is switched in Developer settings. `PC_TV_FPS=1`
/// switches it on at the start whatever was saved.
static FPS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn fps_on() -> bool {
    FPS.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn show_fps(ui: &Ui, on: bool) {
    FPS.store(on, std::sync::atomic::Ordering::Relaxed);
    ui.set_fps_on(on);
}

/// Frames that Chrome presents directly take precedence over Slint redraws.
pub(crate) fn chrome_reading(text: String) {
    *FRAME_READING.lock().unwrap() = (text, Some(Instant::now()));
}

#[derive(Default)]
struct FrameMeter {
    drawing: Option<Instant>,
    last: Option<Instant>,
    since: Option<Instant>,
    frames: u32,
    busy: Duration,
}

impl slint::winit_030::CustomApplicationHandler for FrameMeter {
    fn window_event(
        &mut self,
        _: &slint::winit_030::winit::event_loop::ActiveEventLoop,
        _: slint::winit_030::winit::window::WindowId,
        window: Option<&slint::winit_030::winit::window::Window>,
        _: Option<&slint::Window>,
        event: &slint::winit_030::winit::event::WindowEvent,
    ) -> slint::winit_030::EventResult {
        use slint::winit_030::winit::event::WindowEvent;
        if matches!(event, WindowEvent::RedrawRequested) {
            let now = Instant::now();
            // Idle time would dilute the rate, so a pause starts a new sample.
            if self
                .last
                .is_some_and(|last| now.duration_since(last) > Duration::from_millis(500))
            {
                (self.since, self.frames, self.busy) = (None, 0, Duration::ZERO);
            }
            self.last = Some(now);
            let since = *self.since.get_or_insert(now);
            let elapsed = now.duration_since(since);
            if elapsed >= Duration::from_secs(1) {
                if self.frames > 0 {
                    let reading = format!(
                        "{:.0} fps · {:.1} ms",
                        self.frames as f32 / elapsed.as_secs_f32(),
                        self.busy.as_secs_f32() * 1000. / self.frames as f32
                    );
                    if let Some(window) = window {
                        let title = std::env::var("PC_TV_INSTANCE")
                            .map_or_else(|_| "PC TV".to_string(), |id| format!("PC TV · {id}"));
                        window.set_title(&format!("{title} · {reading}"));
                    }
                    let mut shown = FRAME_READING.lock().unwrap();
                    if shown
                        .1
                        .is_none_or(|at| at.elapsed() > Duration::from_millis(1500))
                    {
                        *shown = (reading, None);
                    }
                }
                (self.since, self.frames, self.busy) = (Some(now), 0, Duration::ZERO);
            }
            self.frames += 1;
            self.drawing = Some(now);
        }
        slint::winit_030::EventResult::Propagate
    }

    // Slint has drawn and presented by the time the loop goes back to sleep.
    fn about_to_wait(
        &mut self,
        _: &slint::winit_030::winit::event_loop::ActiveEventLoop,
    ) -> slint::winit_030::EventResult {
        if let Some(start) = self.drawing.take() {
            self.busy += start.elapsed();
        }
        slint::winit_030::EventResult::Propagate
    }
}

fn build_dashboard(demo: bool) -> Result<(MenuWindow, chrome::Browser), slint::PlatformError> {
    select_renderer();
    let window = MenuWindow::new()?;
    window.set_instance(std::env::var("PC_TV_INSTANCE").unwrap_or_default().into());
    window.global::<Ui>().on_with_caret(entry::with_caret);
    let ui = window.global::<Ui>();
    ui.set_demo(demo);
    ui.set_version(env!("CARGO_PKG_VERSION").into());
    ui.on_read_fps(|| FRAME_READING.lock().unwrap().0.as_str().into());
    preferences::load(&ui);
    show_fps(
        &ui,
        ui.get_fps_on() || std::env::var_os("PC_TV_FPS").is_some_and(|v| v == "1"),
    );
    i18n::attach(&ui);
    navigation::attach(&window);
    wallpaper::attach(&window);
    let bookmarks = if demo {
        Ok(sites::defaults())
    } else {
        sites::load()
    };
    if bookmarks.is_err() {
        window.set_message(t("sites.load").into());
    }
    let writable = bookmarks.is_ok();
    let bookmarks = Rc::new(RefCell::new(
        bookmarks.unwrap_or_else(|_| sites::defaults()),
    ));
    sites::show(&ui, &bookmarks.borrow());
    if !demo {
        developer::attach(&window, bookmarks.clone(), writable);
        apps::attach(&window);
        sites::fetch_icons(&window, &bookmarks.borrow());
    }
    if demo {
        status(&ui, [2, 2, 1, 2]);
        clock(&ui);
        ui.set_online(true);
        ui.set_usage(0.58);
        ui.set_percentage("58 %".into());
    } else {
        status(&ui, [1; 4]);
        ui.set_percentage("—".into());
        ui.set_details(t("memory.wait").into());
    }
    device::attach(&window);
    connectivity::attach(&window);
    display::attach(&window);
    sound::attach(&window);
    sleep::attach(&window);
    intro::attach(&window);
    signin::attach(&window);
    let browser = chrome::Browser::attach(&window);
    phone::attach(&window, browser.popup_policy());
    let launch_browser = browser.clone();
    let pages = browser.clone();
    let session = media::attach(&window);
    running::attach(&window, browser.clone(), session.clone());
    let launcher = session.clone();
    let weak = window.as_weak();
    window.on_launch(move |index| match index {
        _ if weak.unwrap().global::<Ui>().get_locked() => {}
        0 => launch_browser.open(&weak.unwrap(), None, false),
        1..=3 => launcher.borrow_mut().open(&weak.unwrap(), index),
        4.. => apps::bring(&weak.unwrap(), index as usize - 4),
        _ => {}
    });
    let actions = session.clone();
    let weak = window.as_weak();
    // OK held on a site picks it up for a place on the home screen. Back held
    // opens it in the form.
    let held = bookmarks.clone();
    let holder = window.as_weak();
    ui.on_hold(move |ok| {
        let window = holder.unwrap();
        let ui = window.global::<Ui>();
        // Not under what came up over the page meanwhile, or in its place, and
        // not while a site is being placed, which both mouse buttons together
        // would allow.
        let covered = !matches!(ui.get_page(), Page::Home | Page::Sites)
            || ui.get_locked()
            || ui.get_update_notice()
            || ui.get_updating()
            || window.global::<Low>().get_left() > 0;
        if covered || ui.get_moving() >= 0 {
            return;
        }
        let sites = held.borrow();
        let row = if ui.get_page() == Page::Sites {
            Some(ui.get_focus_id() as usize)
        } else {
            sites::at(&sites, (ui.get_focus_id() - 7) as usize)
        };
        let Some(row) = row.filter(|row| *row < sites.len()) else {
            return;
        };
        if ok {
            ui.set_moving(row as i32);
            navigation::go(&ui, Page::Home, 7 + sites[row].slot.unwrap_or(0) as i32);
        } else {
            let home = if ui.get_page() == Page::Home { ui.get_focus_id() } else { -1 };
            sites::edit(&ui, &sites, row);
            ui.set_form_return(home);
        }
    });
    ui.on_activate(move |id| {
        let window = weak.unwrap();
        let ui = window.global::<Ui>();
        if ui.get_locked() {
            return signin::activate(&window, id);
        }
        ui.set_pressed_id(id);
        // A site picked up with a held OK goes into the chosen place. The low
        // memory warning can have led to another page, whose buttons do their own.
        let row = ui.get_moving();
        ui.set_moving(-1);
        if row >= 0 && ui.get_page() == Page::Home {
            if !writable {
                return window.set_message(t("sites.error").into());
            }
            let slot = (id - 7).clamp(0, sites::SLOTS as i32 - 1) as usize;
            let mut sites = bookmarks.borrow_mut();
            if let Err(message) = sites::place(&ui, &mut sites, row as usize, slot) {
                window.set_message(message.into());
            }
            return;
        }
        if media::handles(&ui) {
            actions.borrow_mut().activate(&window, id);
        } else if demo && ui.get_page() == Page::Browser {
            navigation::new_favorite(&ui, "recepty.example/svickova", t("demo.beef"), 1);
        } else if (ui.get_page() == Page::Home && (7..=12).contains(&id)) || ui.get_page() == Page::Sites {
            // A place on the home screen or a row of "All sites". A free
            // place and the last home tile lead to "All sites".
            let index = if ui.get_page() == Page::Sites {
                Some(id as usize)
            } else {
                sites::at(&bookmarks.borrow(), (id - 7) as usize)
            };
            let Some(index) = index else {
                return navigation::go(&ui, Page::Sites, 0);
            };
            if index == bookmarks.borrow().len() {
                let (url, name) = if demo {
                    ("recepty.example", t("demo.recipes"))
                } else {
                    ("", "")
                };
                navigation::new_favorite(&ui, url, name, 0);
            } else if demo {
                navigation::go(&ui, Page::Browser, 0)
            } else if let Some((url, tv)) = bookmarks
                .borrow()
                .get(index)
                .and_then(|b| Some((b.website()?, b.tv)))
            {
                pages.open(&window, Some(url.address()), tv);
            } else {
                window.set_message(t("site.invalid").into())
            }
        } else if ui.get_page() == Page::Favorite && id == 56 {
            if !writable {
                return window.set_message(t("sites.error").into());
            }
            match sites::remove(&ui, &mut bookmarks.borrow_mut()) {
                Ok(()) => navigation::leave_form(&ui, 0),
                Err(message) => window.set_message(message.into()),
            }
        } else if ui.get_page() == Page::Favorite && id == 55 {
            if !ui.get_demo() {
                sites::preview_icon(&window);
            }
        } else if ui.get_page() == Page::Favorite && id == 7 {
            if !writable {
                window.set_message(t("sites.error").into());
                return;
            }
            // A bare domain is completed first, then this runs again.
            if !ui.get_demo() && sites::complete_address(&window) {
                return;
            }
            // The list is borrowed for the save alone. Held through the match
            // it collided with the borrow below and ended the program.
            let saved = sites::add(&ui, &mut bookmarks.borrow_mut());
            match saved {
                Ok(()) => {
                    if !ui.get_demo() {
                        sites::fetch_icons(&window, &bookmarks.borrow());
                    }
                    let row = if ui.get_editing() >= 0 {
                        ui.get_editing()
                    } else {
                        ui.get_sites().row_count() as i32 - 1
                    };
                    navigation::leave_form(&ui, row)
                }
                Err(message) => window.set_message(message.into()),
            }
        } else if let Some(empty) = setup::sites_row(&ui, id) {
            // The wizard's default sites or none, saved as the form saves.
            if !writable {
                return window.set_message(t("sites.error").into());
            }
            let saved = sites::store(&ui, &mut bookmarks.borrow_mut(), sites::chosen(empty));
            if let Err(message) = saved {
                return window.set_message(message.into());
            }
            if !demo {
                sites::fetch_icons(&window, &bookmarks.borrow());
            }
            ui.set_focus_id(setup::CONTINUE);
        } else {
            navigation::activate(&window, id);
        }
    });
    let weak = window.as_weak();
    let keyboard_window = window.as_weak();
    ui.on_physical_key(move |text, pressed| {
        navigation::physical_key(&keyboard_window.unwrap(), &text, pressed);
    });
    timezone::attach(&window);
    let wheel_window = window.as_weak();
    ui.on_wheeled(move |moved| {
        clicks::wheel(&wheel_window.unwrap().global::<Ui>(), moved);
    });
    let asked = window.as_weak();
    ui.on_update_shown(updates::notice::shown);
    ui.on_answer_update(move |choice| updates::notice::answer(&asked.unwrap(), choice));
    ui.on_key(move |key| {
        let window = weak.unwrap();
        // The sign-in screen first, then what covers the page, as in menu.slint.
        if window.global::<Ui>().get_locked() {
            signin::key(&window, key.as_str());
        } else if updates::notice::key(&window, key.as_str()) {
            return;
        } else if media::handles(&window.global::<Ui>()) {
            session.borrow_mut().key(&window, key.as_str());
        } else {
            let ui = window.global::<Ui>();
            let before = clicks::place(&ui);
            navigation::key(&window, key.as_str());
            clicks::key(&ui, before, key.as_str());
        }
    });
    Ok((window, browser))
}

fn main() -> Result<(), slint::PlatformError> {
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--pctv") {
        developer::cli();
    }
    // scripts/update.sh asks a new release for this before it is used.
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--system") {
        std::process::exit(updates::system_by_hand());
    }
    let demo = std::env::args().any(|arg| arg == "--design");
    let window = dashboard(demo)?;
    // The screen's mode, set before the window is shown. The session's `RES`
    // and the Windows desktop under WSL keep theirs. Quick restarts forget the
    // mode chosen in Settings first, see `display::recover`.
    let sets_mode = !demo
        && !window.global::<Net>().get_host()
        && std::env::var_os("RES").is_none_or(|v| v.is_empty());
    let recovered = sets_mode && display::recover();
    if sets_mode {
        if let Err(message) = display::apply() {
            window.set_message(message.into());
        }
        display::watch(&window);
    }
    if !demo && std::env::args().any(|a| a == "--pair-phone") {
        let ui = window.global::<Ui>();
        ui.set_section(Section::Phones);
        navigation::go(&ui, Page::Settings, 10);
        ui.invoke_activate(10);
    } else if setup::pending(&window.global::<Ui>()) {
        setup::start(&window);
    } else if let Some(mode) = recovered.then(display::in_use).flatten() {
        let ui = window.global::<Ui>();
        ui.set_recovery_mode(mode.into());
        navigation::go(&ui, Page::Recovery, 0);
    }
    signin::start(&window);
    if !demo && std::env::var_os("PC_TV_INTRO").is_none_or(|v| v != "0") {
        window.global::<Ui>().invoke_intro_start();
    }
    if !demo {
        developer::listen(&window);
        updates::notice::undone(&window);
        updates::notice::check(&window);
        if !window.global::<Net>().get_host() {
            indicators::watch(&window);
            media::usb::watch(&window);
        }
        let weak = window.as_weak();
        thread::spawn(move || {
            let mut last = None;
            loop {
                let sample = protocol::read_memory().ok();
                let [chrome, ..] = protocol::status().unwrap_or([1; 4]);
                let state = [chrome, 1, 1, 1];
                let changed = last != Some(state);
                last = Some(state);
                if weak
                    .upgrade_in_event_loop(move |window| {
                        let ui = window.global::<Ui>();
                        clock(&ui);
                        let view = MemoryView::from_sample(sample);
                        if changed {
                            status(&ui, state);
                        }
                        ui.set_online(view.online);
                        ui.set_above_limit(view.above_limit);
                        ui.set_percentage(view.percentage.into());
                        ui.set_usage(view.usage);
                        ui.set_details(view.details.into());
                        let kib = |part: fn(Memory) -> u64| -> i32 {
                            sample.map_or(0, |memory| part(memory).try_into().unwrap_or(0))
                        };
                        window
                            .global::<Low>()
                            .invoke_reading(kib(Memory::total_kib), kib(Memory::available_kib));
                    })
                    .is_err()
                {
                    break;
                }
                thread::sleep(Duration::from_secs(1));
            }
        });
    }
    window.show()?;
    // The TV session sets PC_TV_FULLSCREEN. A window manager rule alone leaves
    // the window unaware that it is fullscreen, and `Browser::fullscreen` then
    // takes it out of fullscreen when Chrome leaves its own.
    if std::env::var_os("PC_TV_FULLSCREEN").is_some() {
        window.window().set_fullscreen(true);
        if !demo {
            power_button::watch(&window);
        }
    }
    updates::trial::start();
    slint::run_event_loop()?;
    window.hide()
}

#[cfg(test)]
mod tests;
