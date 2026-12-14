mod navigation;
mod sites;
mod view_model;

use chrono::{Datelike, Local};
use slint::{Model, ModelRc};
use std::{cell::RefCell, rc::Rc, thread, time::Duration};
use tv_core::protocol::{self, App, Website};
use view_model::{MemoryView, app_name, launch_message};

slint::include_modules!();

fn clock(ui: &Ui) {
    let now = Local::now();
    let day = [
        "pondělí",
        "úterý",
        "středa",
        "čtvrtek",
        "pátek",
        "sobota",
        "neděle",
    ][now.weekday().num_days_from_monday() as usize];
    let month = [
        "ledna",
        "února",
        "března",
        "dubna",
        "května",
        "června",
        "července",
        "srpna",
        "září",
        "října",
        "listopadu",
        "prosince",
    ][now.month0() as usize];
    ui.set_time(now.format("%H:%M").to_string().into());
    ui.set_date(format!("{day} {}. {month}", now.day()).into());
}

fn status(ui: &Ui, state: [u8; 4]) {
    let active: Vec<_> = (0..4).filter(|&i| state[i as usize] == 2).collect();
    ui.set_active(ModelRc::from(active.as_slice()));
    ui.set_running(ModelRc::from(&state.map(|s| s == 2)[..]));
    ui.set_missing(ModelRc::from(&state.map(|s| s == 0)[..]));
}

fn launch(window: &MenuWindow, app: App, site: Option<Website>) {
    if window.get_launching() {
        return;
    }
    window.set_launching(true);
    window.set_message(format!("Spouštím {}…", app_name(app)).into());
    let weak = window.as_weak();
    thread::spawn(move || {
        let result = match site {
            Some(url) => protocol::open(url),
            None => protocol::launch(app),
        };
        let message = launch_message(app, result);
        let _ = weak.upgrade_in_event_loop(move |window| {
            window.set_launching(false);
            window.set_message(message.into());
        });
    });
}

fn dashboard(demo: bool) -> Result<MenuWindow, slint::PlatformError> {
    let window = MenuWindow::new()?;
    let ui = window.global::<Ui>();
    ui.set_demo(demo);
    let names = App::ALL.map(|app| slint::SharedString::from(app_name(app)));
    ui.set_apps(ModelRc::from(&names[..]));
    let bookmarks = if demo {
        Ok(sites::defaults())
    } else {
        sites::load()
    };
    if bookmarks.is_err() {
        window.set_message("Oblíbené stránky nelze načíst. Ukládání je vypnuté.".into());
    }
    let writable = bookmarks.is_ok();
    let bookmarks = Rc::new(RefCell::new(
        bookmarks.unwrap_or_else(|_| sites::defaults()),
    ));
    sites::show(&ui, &bookmarks.borrow());
    if demo {
        status(&ui, [2, 2, 1, 2]);
        ui.set_time("19:42".into());
        ui.set_date("pondělí 14. prosince".into());
        ui.set_online(true);
        ui.set_usage(0.58);
        ui.set_percentage("58 %".into());
        ui.set_details("Volné 3,4 GB z 8 GB".into());
    } else {
        clock(&ui);
        status(&ui, [1; 4]);
        ui.set_percentage("—".into());
        ui.set_details("Čekám na službu tv-service…".into());
    }
    let weak = window.as_weak();
    window.on_launch(move |index| {
        if let Some(&app) = App::ALL.get(index as usize) {
            launch(&weak.unwrap(), app, None);
        }
    });
    let weak = window.as_weak();
    ui.on_activate(move |id| {
        let window = weak.unwrap();
        let ui = window.global::<Ui>();
        if demo && ui.get_page() == Page::Browser {
            navigation::new_favorite(&ui, "recepty.example/svickova", "Svíčková na smetaně", 1);
        } else if ui.get_page() == Page::Home && id >= 7 {
            let index = (id - 7) as usize;
            if index == bookmarks.borrow().len() {
                let (url, name) = if demo {
                    ("recepty.example", "Recepty")
                } else {
                    ("", "")
                };
                navigation::new_favorite(&ui, url, name, 0);
            } else if demo {
                navigation::go(&ui, Page::Browser, 0)
            } else if let Some(url) = bookmarks.borrow().get(index).and_then(|b| b.website()) {
                launch(&window, App::Chrome, Some(url));
            } else {
                window.set_message("Neplatná adresa stránky.".into())
            }
        } else if ui.get_page() == Page::Favorite && id == 7 {
            if !writable {
                window.set_message("Soubor oblíbených stránek nelze načíst.".into());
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
    ui.on_key(move |key| navigation::key(&weak.unwrap(), key.as_str()));
    Ok(window)
}

fn main() -> Result<(), slint::PlatformError> {
    let demo = std::env::args().any(|arg| arg == "--design");
    let window = dashboard(demo)?;
    if !demo {
        let weak = window.as_weak();
        thread::spawn(move || {
            let mut last = None;
            loop {
                let view = MemoryView::from_sample(protocol::read_memory().ok());
                let state = protocol::status().unwrap_or([1; 4]);
                let changed = last != Some(state);
                last = Some(state);
                if weak
                    .upgrade_in_event_loop(move |window| {
                        let ui = window.global::<Ui>();
                        clock(&ui);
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
