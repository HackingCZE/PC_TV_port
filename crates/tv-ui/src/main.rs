mod chrome;
mod connectivity;
mod device;
mod i18n;
mod media;
mod navigation;
mod preferences;
mod sites;
mod view_model;

use chrono::{Datelike, Local};
use i18n::t;
use slint::{Model, ModelRc};
use std::path::PathBuf;
use std::{cell::RefCell, rc::Rc, thread, time::Duration};
use tv_core::protocol;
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
    let active: Vec<_> = (0..4).filter(|&i| state[i as usize] == 2).collect();
    ui.set_active(ModelRc::from(active.as_slice()));
    ui.set_running(ModelRc::from(&state.map(|s| s == 2)[..]));
    ui.set_missing(ModelRc::from(&state.map(|s| s == 0)[..]));
}

fn dashboard(demo: bool) -> Result<MenuWindow, slint::PlatformError> {
    build_dashboard(demo).map(|(window, _)| window)
}

fn build_dashboard(demo: bool) -> Result<(MenuWindow, chrome::Browser), slint::PlatformError> {
    let window = MenuWindow::new()?;
    let ui = window.global::<Ui>();
    ui.set_demo(demo);
    preferences::load(&ui);
    i18n::attach(&ui);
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
    let browser = chrome::Browser::attach(&window);
    let launch_browser = browser.clone();
    let pages = browser.clone();
    let session = media::attach(&window);
    let launcher = session.clone();
    let weak = window.as_weak();
    window.on_launch(move |index| match index {
        0 => launch_browser.open(&weak.unwrap(), None),
        1..=3 => launcher.borrow_mut().open(&weak.unwrap(), index),
        _ => {}
    });
    let actions = session.clone();
    let weak = window.as_weak();
    ui.on_activate(move |id| {
        let window = weak.unwrap();
        let ui = window.global::<Ui>();
        if media::handles(&ui) {
            actions.borrow_mut().activate(&window, id);
        } else if demo && ui.get_page() == Page::Browser {
            navigation::new_favorite(&ui, "recepty.example/svickova", t("demo.beef"), 1);
        } else if ui.get_page() == Page::Home && id >= 7 {
            let index = (id - 7) as usize;
            if index == bookmarks.borrow().len() {
                let (url, name) = if demo {
                    ("recepty.example", t("demo.recipes"))
                } else {
                    ("", "")
                };
                navigation::new_favorite(&ui, url, name, 0);
            } else if demo {
                navigation::go(&ui, Page::Browser, 0)
            } else if let Some(url) = bookmarks.borrow().get(index).and_then(|b| b.website()) {
                pages.open(&window, Some(url.address()));
            } else {
                window.set_message(t("site.invalid").into())
            }
        } else if ui.get_page() == Page::Favorite && id == 7 {
            if !writable {
                window.set_message(t("sites.error").into());
                return;
            }
            match sites::add(&ui, &mut bookmarks.borrow_mut()) {
                Ok(()) => navigation::go(&ui, Page::Home, 6 + ui.get_sites().row_count() as i32),
                Err(message) => window.set_message(message.into()),
            }
        } else {
            navigation::activate(&window, id);
        }
    });
    let weak = window.as_weak();
    ui.on_key(move |key| {
        let window = weak.unwrap();
        if media::handles(&window.global::<Ui>()) {
            session.borrow_mut().key(&window, key.as_str());
        } else {
            navigation::key(&window, key.as_str());
        }
    });
    Ok((window, browser))
}

fn main() -> Result<(), slint::PlatformError> {
    let demo = std::env::args().any(|arg| arg == "--design");
    let window = dashboard(demo)?;
    if !demo {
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
                    })
                    .is_err()
                {
                    break;
                }
                thread::sleep(Duration::from_secs(1));
            }
        });
    }
    window.run()
}

#[cfg(test)]
mod tests;
