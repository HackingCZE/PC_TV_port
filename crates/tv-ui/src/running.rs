//! Apps left open with Home: closing them in Running apps, and by the guard
//! when memory runs low. When it warns and what it closes is decided in
//! tv-core's memory.rs. Only apps that PC TV opened itself are touched.
use crate::chrome::Browser;
use crate::i18n::t;
use crate::media::Session;
use crate::{Low, LowApp, MenuWindow, Page, Ui, Web, navigation};
use slint::{ComponentHandle, Model, ModelRc, platform::Key, winit_030::WinitWindowAccessor};
use std::time::{Duration, Instant};
use std::{cell::RefCell, rc::Rc};
use tv_core::memory::{Idle, Memory, MemoryGuard, Step, closable};
use tv_core::protocol::App;

struct Running {
    browser: Browser,
    media: Rc<RefCell<Session>>,
    guard: MemoryGuard,
    /// Since when each app is in the background, in the order of `Ui.apps`.
    since: [Option<Instant>; 4],
}

pub fn attach(window: &MenuWindow, browser: Browser, media: Rc<RefCell<Session>>) {
    let running = Rc::new(RefCell::new(Running {
        browser,
        media,
        guard: MemoryGuard::default(),
        since: [None; 4],
    }));
    let state = running.clone();
    let weak = window.as_weak();
    window.on_close_app(move |index| {
        let window = weak.unwrap();
        if index < 0 {
            state.borrow().close_all(&window);
        } else if let Some(app) = App::ALL.get(index as usize) {
            state.borrow().close(&window, *app);
        }
    });
    let low = window.global::<Low>();
    let state = running.clone();
    let weak = window.as_weak();
    low.on_reading(move |total, available| {
        let memory = Memory::from_kib(total as u64, available as u64);
        let window = weak.unwrap();
        state.borrow_mut().observe(&window, memory, Instant::now());
    });
    let weak = window.as_weak();
    low.on_choose(move |button| {
        running
            .borrow_mut()
            .choose(&weak.unwrap(), button, Instant::now())
    });
    let weak = window.as_weak();
    low.on_key(move |text| key(&weak.unwrap(), &text));
}

/// Whether another program's window covers the menu, so that nobody could see
/// the warning.
fn covered(window: &MenuWindow) -> bool {
    let ui = window.global::<Ui>();
    (ui.get_terminal_open() || ui.get_extra_running() > 0)
        && window
            .window()
            .with_winit_window(|window| !window.has_focus())
            .unwrap_or(false)
}

impl Running {
    /// The apps in the background. The one on the screen is not among them.
    fn idle(&mut self, window: &MenuWindow, now: Instant) -> Vec<Idle> {
        let ui = window.global::<Ui>();
        let kept = ui.get_kept();
        let open = |app| match app {
            App::Chrome => ui.get_chrome_paused(),
            _ => kept.row_data(app as usize - 2).unwrap_or_default(),
        };
        let downloading = window.global::<Web>().get_downloading();
        let apps = App::ALL.into_iter().zip(&mut self.since);
        apps.filter_map(|(app, since)| {
            *since = open(app).then(|| since.unwrap_or(now));
            Some(Idle {
                app,
                since: (*since)?,
                busy: app == App::Chrome && downloading,
            })
        })
        .collect()
    }

    fn observe(&mut self, window: &MenuWindow, memory: Option<Memory>, now: Instant) {
        let ui = window.global::<Ui>();
        let low = window.global::<Low>();
        let idle = self.idle(window, now);
        let dark = ui.get_asleep() || ui.get_countdown() > 0 || ui.get_intro();
        let seen = !dark && !covered(window);
        match self.guard.observe(memory.filter(|_| seen), &idle, now) {
            Step::Rest => low.set_left(0),
            Step::Warn(left) => {
                let apps: Vec<_> = closable(&idle)
                    .iter()
                    .map(|idle| {
                        let minutes = now.duration_since(idle.since).as_secs() / 60;
                        LowApp {
                            app: idle.app as i32 - 1,
                            detail: t("memory.idle")
                                .replace("{minutes}", &minutes.to_string())
                                .into(),
                        }
                    })
                    .collect();
                show(&low, &apps, left);
            }
            Step::Close(app) => {
                low.set_left(0);
                let name = ui.get_apps().row_data(app as usize - 1);
                let text = t("memory.closing").replace("{app}", &name.unwrap_or_default());
                window.set_message(text.into());
                self.close(window, app);
            }
        }
    }

    fn close(&self, window: &MenuWindow, app: App) {
        if window.global::<Ui>().get_demo() {
            return close_preview(window, Some(app));
        }
        match app {
            App::Chrome => self.browser.quit(window),
            app => self.media.borrow_mut().close(window, app as usize - 1),
        }
    }

    /// Every app, the one on the screen too. The menu and the phones stay.
    fn close_all(&self, window: &MenuWindow) {
        let ui = window.global::<Ui>();
        if ui.get_demo() {
            return close_preview(window, None);
        }
        let mut media = self.media.borrow_mut();
        if crate::media::handles(&ui) {
            media.quit(window);
        }
        for app in 1..=3 {
            media.close(window, app);
        }
        drop(media);
        if ui.get_chrome_paused() || ui.get_page() == Page::Browser {
            self.browser.quit(window);
        }
    }

    /// Keep all, Choose manually or Close all. Each ends the countdown, and
    /// the next warning waits.
    fn choose(&mut self, window: &MenuWindow, button: i32, now: Instant) {
        let ui = window.global::<Ui>();
        let live = !ui.get_demo();
        self.guard.pause(now);
        window.global::<Low>().set_left(0);
        match button {
            1 => {
                // The app on the screen can be chosen as well.
                if live && crate::media::handles(&ui) {
                    self.media.borrow_mut().home(window);
                } else if live && ui.get_page() == Page::Browser {
                    window.global::<Web>().invoke_home();
                }
                navigation::go(&ui, Page::Switcher, 0);
            }
            2 => {
                self.close_all(window);
                if !live {
                    navigation::go(&ui, Page::Home, 3);
                }
            }
            _ => {}
        }
    }
}

fn show(low: &Low, apps: &[LowApp], left: Duration) {
    // Enter meant for the page beneath keeps the apps open.
    if low.get_left() == 0 {
        low.set_focus(0);
    }
    low.set_apps(ModelRc::from(apps));
    low.set_left(left.as_secs_f32().ceil() as i32);
}

fn key(window: &MenuWindow, text: &str) {
    let low = window.global::<Low>();
    let is = |keys: &[Key]| keys.iter().any(|key| text.starts_with(char::from(*key)));
    if is(&[Key::Escape, Key::Backspace, Key::Home]) {
        low.invoke_choose(0);
    } else if is(&[Key::Return]) || text == " " {
        low.invoke_choose(low.get_focus());
    } else if is(&[Key::LeftArrow, Key::RightArrow]) {
        let left = is(&[Key::LeftArrow]) != window.global::<Ui>().get_rtl();
        let next = low.get_focus() + if left { -1 } else { 1 };
        low.set_focus(next.clamp(0, 2));
    }
}

/// F5 in the design preview.
pub fn preview(window: &MenuWindow) {
    let app = |app: App, detail| LowApp {
        app: app as i32 - 1,
        detail: t(detail).into(),
    };
    let apps = [
        app(App::Files, "files.inactive"),
        app(App::Video, "video.paused"),
    ];
    show(&window.global::<Low>(), &apps, Duration::from_secs(24));
}

fn close_preview(window: &MenuWindow, closed: Option<App>) {
    let ui = window.global::<Ui>();
    let mut states = [1; 4];
    for index in ui.get_active().iter() {
        if closed.is_some_and(|app| app as i32 - 1 != index) {
            states[index as usize] = 2;
        }
    }
    crate::status(&ui, states);
}
