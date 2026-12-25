//! Apps left open with Home: closing them in Running apps, and by the guard
//! when memory runs low. When it warns and what it closes is decided in
//! tv-core's memory.rs. Only apps that PC TV opened itself are touched, and
//! those from My apps never by the guard.
use crate::chrome::Browser;
use crate::i18n::t;
use crate::media::Session;
use crate::{Low, LowApp, Media, MenuWindow, Page, Ui, Web, navigation};
use slint::{ComponentHandle, Model, ModelRc, platform::Key, winit_030::WinitWindowAccessor};
use std::time::{Duration, Instant};
use std::{cell::RefCell, rc::Rc};
use tv_core::memory::{COUNTDOWN, Idle, Memory, MemoryGuard, Step, closable};
use tv_core::protocol::App;

struct Running {
    browser: Browser,
    media: Rc<RefCell<Session>>,
    guard: MemoryGuard,
    /// Since when each app is in the background, in the order of `Ui.apps`.
    since: [Option<Instant>; 4],
    /// When low memory was last said with only apps from My apps open.
    told: Option<Instant>,
}

pub fn attach(window: &MenuWindow, browser: Browser, media: Rc<RefCell<Session>>) {
    let running = Rc::new(RefCell::new(Running {
        browser,
        media,
        guard: MemoryGuard::default(),
        since: [None; 4],
        told: None,
    }));
    let state = running.clone();
    let weak = window.as_weak();
    window.on_close_app(move |index| {
        let window = weak.unwrap();
        if index < 0 {
            state.borrow().close_all(&window);
        } else if let Some(app) = App::ALL.get(index as usize) {
            state.borrow().close_chosen(&window, *app);
        } else {
            crate::apps::close(&window, index as usize - App::ALL.len());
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
        let window = weak.unwrap();
        if !unread(&window) {
            running.borrow_mut().choose(&window, button, Instant::now());
        }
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
        // Also while a copy waits for an answer, which Files asks for.
        let transfer = !window.global::<Media>().get_task().is_empty();
        let apps = App::ALL.into_iter().zip(&mut self.since);
        apps.filter_map(|(app, since)| {
            *since = open(app).then(|| since.unwrap_or(now));
            Some(Idle {
                app,
                since: (*since)?,
                busy: match app {
                    App::Chrome => downloading,
                    App::Files => transfer,
                    _ => false,
                },
            })
        })
        .collect()
    }

    fn observe(&mut self, window: &MenuWindow, memory: Option<Memory>, now: Instant) {
        let ui = window.global::<Ui>();
        let low = window.global::<Low>();
        let idle = self.idle(window, now);
        let dark = ui.get_asleep() || ui.get_countdown() > 0 || ui.get_intro();
        // The sign-in screen and an update cover the warning too.
        let hidden = ui.get_locked() || ui.get_updating() || covered(window);
        let seen = !dark && !hidden;
        let short = seen && memory.is_some_and(Memory::above_limit);
        match self.guard.observe(memory.filter(|_| seen), &idle, now) {
            Step::Rest => {
                low.set_left(0);
                // Nothing would close by itself, so there is no countdown.
                let quiet = self
                    .told
                    .is_none_or(|told| now.duration_since(told) > AGAIN);
                if short && quiet && idle.is_empty() && ui.get_extra_running() > 0 {
                    self.told = Some(now);
                    window.set_message(t("app.low").into());
                }
            }
            Step::Warn(left) => {
                let mut apps: Vec<_> = closable(&idle)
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
                // Below them those that stay, as far as there is room.
                let stay = 4..4 + ui.get_extra_running();
                let room = 4usize.saturating_sub(apps.len());
                let detail = t("app.low.stays");
                apps.extend(stay.take(room).map(|app| LowApp {
                    app,
                    detail: detail.into(),
                }));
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

    /// Close under an app in Running apps. Only this way leads to the question
    /// whether to force Chrome. The guard uses `close`, which never does.
    fn close_chosen(&self, window: &MenuWindow, app: App) {
        if app == App::Chrome && !window.global::<Ui>().get_demo() {
            return self.browser.close(window);
        }
        self.close(window, app);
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
        crate::apps::close_all(window);
        if ui.get_chrome_paused() || ui.get_page() == Page::Browser {
            self.browser.ask(window);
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

/// How long the message about low memory rests, as the warning does.
const AGAIN: Duration = Duration::from_secs(300);

fn show(low: &Low, apps: &[LowApp], left: Duration) {
    // Enter meant for the page beneath keeps the apps open.
    if low.get_left() == 0 {
        low.set_focus(0);
    }
    low.set_apps(ModelRc::from(apps));
    low.set_left(left.as_secs_f32().ceil() as i32);
}

/// Whether the warning has just appeared, until the second reading. What comes
/// by then was meant for the page beneath and could end on Close all.
fn unread(window: &MenuWindow) -> bool {
    window.global::<Low>().get_left() >= COUNTDOWN.as_secs() as i32
}

fn key(window: &MenuWindow, text: &str) {
    if unread(window) {
        return;
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn active(menu: &MenuWindow) -> Vec<i32> {
        menu.global::<Ui>().get_active().iter().collect()
    }

    fn press(menu: &MenuWindow, key: Key) {
        use slint::platform::WindowEvent;
        let text = slint::SharedString::from(char::from(key));
        menu.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        menu.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
    }

    #[test]
    fn apps_keep_their_place_on_home_and_close_one_by_one_or_all() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(false).unwrap();
        menu.show().unwrap();
        let ui = menu.global::<Ui>();
        let media = menu.global::<crate::Media>();
        // Files goes on to the photos and to the list, Video stays as it opens.
        ui.invoke_activate(6);
        ui.invoke_activate(1);
        ui.invoke_activate(13);
        press(&menu, Key::Home);
        assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Home, 6));
        ui.invoke_activate(4);
        assert_eq!(media.get_place(), 0);
        press(&menu, Key::Home);
        assert_eq!(active(&menu), [1, 3]);
        ui.invoke_activate(6);
        assert_eq!((ui.get_page(), media.get_place()), (Page::List, 1));
        assert_eq!(active(&menu), [1]);
        // Back goes to where Files began, then out of it for good.
        press(&menu, Key::Escape);
        assert_eq!(media.get_place(), 4);
        press(&menu, Key::Escape);
        assert_eq!((ui.get_page(), active(&menu)), (Page::Home, vec![1]));

        for tile in [5, 6] {
            ui.invoke_activate(tile);
            press(&menu, Key::Home);
        }
        ui.invoke_activate(0);
        assert_eq!(active(&menu), [1, 2, 3]);
        // The Close under Photos.
        press(&menu, Key::RightArrow);
        press(&menu, Key::DownArrow);
        press(&menu, Key::Return);
        assert_eq!((active(&menu), ui.get_focus_id()), (vec![1, 3], 0));
        assert_eq!(ui.get_page(), Page::Switcher);
        press(&menu, Key::DownArrow);
        press(&menu, Key::DownArrow);
        press(&menu, Key::Return);
        assert!(active(&menu).is_empty());
        menu.hide().unwrap();
    }

    #[test]
    fn low_memory_closes_the_apps_in_the_background_only() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(false).unwrap();
        let ui = menu.global::<Ui>();
        let web = menu.global::<Web>();
        let low = menu.global::<Low>();
        let media = crate::media::attach(&menu);
        let mut running = Running {
            browser: Browser::default(),
            media: media.clone(),
            guard: MemoryGuard::default(),
            since: [None; 4],
            told: None,
        };
        let open = |app| media.borrow_mut().open(&menu, app);
        let short = Memory::from_kib(1000, 200);
        let secs = Duration::from_secs;
        let t = Instant::now();
        // Files is left open first, then Chrome, and Video is on the screen.
        open(3);
        media.borrow_mut().home(&menu);
        running.observe(&menu, None, t);
        ui.set_chrome_paused(true);
        crate::status(&ui, [1; 4]);
        web.set_ready(true);
        open(1);
        let t = t + secs(120);
        running.observe(&menu, short, t);
        assert_eq!(low.get_left(), 30);
        let rows = || low.get_apps().iter().map(|row| row.app).collect::<Vec<_>>();
        assert_eq!(rows(), [3, 0]);
        let first = low.get_apps().row_data(0).unwrap();
        assert!(first.detail.contains('2'), "{}", first.detail);
        // Nobody sees the warning while the screen sleeps.
        ui.set_asleep(true);
        running.observe(&menu, short, t + secs(30));
        assert_eq!((low.get_left(), active(&menu)), (0, vec![0, 3]));
        ui.set_asleep(false);

        let t = t + secs(31);
        running.observe(&menu, short, t);
        running.observe(&menu, short, t + secs(29));
        assert_eq!(low.get_left(), 1);
        running.observe(&menu, short, t + secs(30));
        assert_eq!((low.get_left(), active(&menu)), (0, vec![0]));
        assert!(!menu.get_message().is_empty());
        assert!(!web.get_closing());
        // Still short of memory, so Chrome is asked, and does not close.
        running.observe(&menu, short, t + secs(31));
        running.observe(&menu, short, t + secs(34));
        assert!(web.get_closing());
        for after in [35, 49, 60, 300] {
            running.observe(&menu, short, t + secs(after));
            assert_eq!((low.get_left(), active(&menu)), (0, vec![0]));
        }
        assert_eq!(ui.get_page(), Page::Files);
        // Five minutes later it warns again, but not during a download.
        web.set_downloading(true);
        running.observe(&menu, short, t + secs(360));
        assert_eq!(low.get_left(), 0);
        web.set_downloading(false);
        running.observe(&menu, short, t + secs(361));
        assert_eq!((low.get_left(), rows()), (30, vec![0]));
        // Choose manually shows the app on the screen as well.
        running.choose(&menu, 1, t + secs(362));
        assert_eq!((low.get_left(), active(&menu)), (0, vec![0, 1]));
        assert_eq!(ui.get_page(), Page::Switcher);
        running.observe(&menu, short, t + secs(600));
        assert_eq!(low.get_left(), 0);
    }

    #[test]
    fn files_with_a_copy_and_a_menu_behind_an_update_are_left_alone() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(false).unwrap();
        let (ui, low) = (menu.global::<Ui>(), menu.global::<Low>());
        let copy = |text: &str| menu.global::<Media>().set_task(text.into());
        let short = || {
            low.invoke_reading(1000, 200);
            low.get_apps().iter().map(|row| row.app).collect::<Vec<_>>()
        };
        menu.invoke_launch(3);
        ui.invoke_key(char::from(Key::Home).to_string().into());
        copy("Copying 10 %");
        assert!(short().is_empty() && low.get_left() == 0);
        // Another app in the background still counts.
        ui.set_chrome_paused(true);
        assert_eq!((short(), low.get_left()), (vec![0], 30));
        copy("");
        assert_eq!(short().len(), 2);
        // Nobody sees the warning behind an update, and an offered one waits.
        for (pc_tv, debian) in [("updates.installing", ""), ("", "debian.installing")] {
            ui.set_update_status(pc_tv.into());
            ui.set_debian_status(debian.into());
            short();
            assert_eq!(low.get_left(), 0);
        }
        ui.set_debian_status("".into());
        ui.set_update_status("updates.new".into());
        ui.set_update_waiting(true);
        assert!(ui.get_update_notice());
        short();
        assert!(low.get_left() > 0 && !ui.get_update_notice());
    }

    #[test]
    fn the_warning_has_its_own_keys_over_any_page() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(true).unwrap();
        menu.show().unwrap();
        let ui = menu.global::<Ui>();
        let low = menu.global::<Low>();
        navigation::go(&ui, Page::Settings, 10);
        press(&menu, Key::F5);
        assert_eq!((low.get_left(), low.get_focus()), (24, 0));
        press(&menu, Key::RightArrow);
        assert_eq!((low.get_focus(), ui.get_focus_id()), (1, 10));
        press(&menu, Key::Escape);
        assert_eq!((low.get_left(), ui.get_page()), (0, Page::Settings));
        assert_eq!(active(&menu), [0, 1, 3]);
        // A key held since before, and all in the first second, is not for it.
        let still = || (low.get_focus(), low.get_left(), ui.get_focus_id());
        press(&menu, Key::F5);
        let text = slint::SharedString::from(char::from(Key::RightArrow));
        let repeated = slint::platform::WindowEvent::KeyPressRepeated { text };
        menu.window().dispatch_event(repeated);
        assert_eq!(still(), (0, 24, 10));
        low.set_left(30);
        press(&menu, Key::RightArrow);
        press(&menu, Key::Return);
        low.invoke_choose(2);
        assert_eq!(still(), (0, 30, 10));
        low.set_left(29);
        press(&menu, Key::RightArrow);
        press(&menu, Key::RightArrow);
        press(&menu, Key::Return);
        assert_eq!((low.get_left(), ui.get_page()), (0, Page::Home));
        assert!(active(&menu).is_empty());
        menu.hide().unwrap();
    }
}
