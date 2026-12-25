//! PC TV's own button over an app in front, for a mouse, which has no Home
//! key, and the bar it opens. Both are one small window that the window manager
//! does not handle (override-redirect). So it stays above a full-screen app, is
//! in no list of windows and takes the keyboard only while the bar is open.
use super::*;
use crate::AppBar;
use slint::winit_030::winit::event::{ElementState, MouseButton, WindowEvent};
use slint::winit_030::winit::platform::x11::WindowAttributesExtX11;
use slint::winit_030::{EventResult, winit::window::WindowAttributes};
use slint::{PhysicalPosition, PhysicalSize, Weak};
use std::cell::{Cell, OnceCell};
use std::rc::Rc;

/// How long the button stays after the mouse has moved.
const STAY: Duration = Duration::from_secs(3);

thread_local!(static MAKING: Cell<bool> = const { Cell::new(false) });

/// Slint asks this for every window. Only the bar is kept from the window manager.
pub fn attributes(window: WindowAttributes) -> WindowAttributes {
    window.with_override_redirect(MAKING.get())
}

struct Bar {
    menu: Weak<MenuWindow>,
    /// Made when it is needed first.
    window: OnceCell<AppBar>,
    /// The app and the window of it that the open bar belongs to.
    app: Cell<Option<(Pid, u32)>>,
    /// Where the mouse is, and since when.
    mouse: Cell<Option<((i16, i16), Instant)>>,
    screen: Cell<PhysicalSize>,
}

pub fn attach(menu: &MenuWindow) {
    let bar = Rc::new(Bar {
        menu: menu.as_weak(),
        window: OnceCell::new(),
        app: Cell::new(None),
        mouse: Cell::new(None),
        screen: Cell::default(),
    });
    menu.global::<Ui>().on_app_tick(move || bar.tick());
}

/// The app that has the keyboard, and which of its windows.
fn in_front() -> Option<(Pid, u32)> {
    let desk = desk::get()?;
    let window = desk.active()?;
    let owner = desk.owner(window)?;
    RUNNING.with_borrow(|running| {
        let mut alive = running.iter().filter(|app| app.alive);
        let app = alive.find(|app| desk::descends(owner, app.pid.as_raw_nonzero().get()))?;
        Some((app.pid, window))
    })
}

impl Bar {
    fn open(&self) -> bool {
        self.window.get().is_some_and(AppBar::get_open)
    }

    /// Whether the mouse has moved a short time ago. The first look counts too.
    fn moved(&self, at: (i16, i16), now: Instant) -> bool {
        match self.mouse.get() {
            Some((last, since)) if last == at => now.duration_since(since) < STAY,
            _ => {
                self.mouse.set(Some((at, now)));
                true
            }
        }
    }

    /// Twice a second while an app covers the menu, and once when it no
    /// longer does.
    fn tick(self: &Rc<Self>) {
        let Some(menu) = self.menu.upgrade() else {
            return;
        };
        let ui = menu.global::<Ui>();
        let covered = ui.get_locked() || ui.get_asleep() || ui.get_updating();
        let shown = if covered || !ui.get_app_front() {
            self.mouse.set(None);
            false
        } else if self.open() {
            let app = self.app.get();
            app.is_some_and(|(pid, _)| !windows(pid).is_empty())
        } else {
            let mouse = desk::get().and_then(desk::Desk::pointer);
            let moved = mouse.is_some_and(|at| self.moved(at, Instant::now()));
            let there = moved && in_front().is_some();
            if moved && !there {
                // An app that is still starting shows it once its window is there.
                self.mouse.set(None);
            }
            there
        };
        if shown {
            self.show(&menu);
        } else {
            self.hide(&menu);
        }
    }

    fn show(self: &Rc<Self>, menu: &MenuWindow) {
        let Some(window) = self.window() else { return };
        let (ui, from) = (window.global::<Ui>(), menu.global::<Ui>());
        ui.set_s(from.get_s());
        ui.set_rtl(from.get_rtl());
        ui.set_language(from.get_language());
        ui.set_text_size(from.get_text_size());
        ui.set_accent_index(from.get_accent_index());
        ui.set_performance(from.get_performance());
        self.say(window);
        // The menu behind the app always has the place and size of the screen.
        let (corner, screen) = (menu.window().position(), menu.window().size());
        if self.screen.replace(screen) != screen && window.get_open() {
            // The window manager lets the menu come up then, as no app has the keyboard.
            self.back();
        }
        let scale = menu.window().scale_factor();
        let reach = (window.get_reach() * scale).round() as i32;
        let down = (window.get_margin() * scale).round() as i32;
        let x = corner.x + screen.width as i32 - reach;
        window
            .window()
            .set_position(PhysicalPosition::new(x, corner.y + down));
        if !window.window().is_visible() {
            let _ = window.show();
        }
    }

    fn hide(&self, menu: &MenuWindow) {
        let shown = self.window.get().filter(|w| w.window().is_visible());
        let Some(window) = shown else { return };
        if window.get_open() {
            // The app has ended or goes behind, and the keyboard was here.
            window.set_open(false);
            raise_menu(menu);
        }
        let _ = window.hide();
    }

    fn window(self: &Rc<Self>) -> Option<&AppBar> {
        if self.window.get().is_none() {
            MAKING.set(true);
            let window = AppBar::new();
            MAKING.set(false);
            let window = window.ok()?;
            window
                .global::<Ui>()
                .on_lookup(|id, _| t(id.as_str()).into());
            let bar = Rc::downgrade(self);
            window.on_chosen(move |tile| {
                if let Some(bar) = bar.upgrade() {
                    bar.choose(tile);
                }
            });
            let bar = Rc::downgrade(self);
            window.window().on_winit_window_event(move |_, event| {
                let Some(bar) = bar.upgrade().filter(|bar| bar.open()) else {
                    return EventResult::Propagate;
                };
                match event {
                    // A click beside it, or a question of the app.
                    WindowEvent::Focused(false) => bar.window.get().unwrap().set_open(false),
                    // Back with a mouse alone, as in the menu.
                    WindowEvent::MouseInput {
                        state: ElementState::Pressed,
                        button: MouseButton::Right | MouseButton::Back,
                        ..
                    } => bar.back(),
                    _ => {}
                }
                EventResult::Propagate
            });
            let _ = self.window.set(window);
        }
        self.window.get()
    }

    fn unfold(self: &Rc<Self>) {
        let (Some(menu), Some(window), Some(app)) =
            (self.menu.upgrade(), self.window.get(), in_front())
        else {
            return;
        };
        self.app.set(Some(app));
        window.set_selected(0);
        window.set_open(true);
        self.show(&menu);
        if let (Some(desk), Some(id)) = (desk::get(), crate::chrome::surface::parent(window)) {
            desk.focus(id);
        }
    }

    /// Back to the app, to the window it was in if that is still there.
    fn back(&self) {
        let (Some(window), Some((pid, last))) = (self.window.get(), self.app.get()) else {
            return;
        };
        window.set_open(false);
        let all = windows(pid);
        let found = all.iter().find(|window| **window == last).or(all.last());
        if let (Some(desk), Some(window)) = (desk::get(), found) {
            desk.raise(*window);
        }
    }

    /// The button (-1) or a tile of the bar.
    fn choose(self: &Rc<Self>, tile: i32) {
        match tile {
            -1 => self.unfold(),
            0 => self.back(),
            1 => {
                if let Some(menu) = self.menu.upgrade() {
                    home(&menu);
                }
            }
            _ => self.close(),
        }
    }

    fn close(&self) {
        let (Some(menu), Some(window), Some((pid, _))) =
            (self.menu.upgrade(), self.window.get(), self.app.get())
        else {
            return;
        };
        let place = RUNNING.with_borrow(|running| {
            let mut alive = running.iter().filter(|app| app.alive);
            alive.position(|app| app.pid == pid)
        });
        // A double click must not end an app that has not had time to ask.
        if let Some(place) = place.filter(|_| !window.get_busy()) {
            close(&menu, place);
            self.say(window);
        }
    }

    /// What became of Close.
    fn say(&self, window: &AppBar) {
        let asked = RUNNING.with_borrow(|running| {
            let app = running
                .iter()
                .find(|app| Some(app.pid) == self.app.get().map(|app| app.0))?;
            Some((app.asked?.elapsed() < CLOSES, app.name.clone()))
        });
        window.set_busy(asked.as_ref().is_some_and(|(busy, _)| *busy));
        let note = asked.map(|(busy, name)| {
            t(if busy { "app.closing" } else { "app.still" }).replace("{app}", &name)
        });
        window.set_note(note.unwrap_or_default().into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::platform::{Key, WindowEvent::KeyPressed};

    fn bar(menu: &MenuWindow) -> Rc<Bar> {
        Rc::new(Bar {
            menu: menu.as_weak(),
            window: OnceCell::new(),
            app: Cell::new(None),
            mouse: Cell::new(None),
            screen: Cell::default(),
        })
    }

    #[test]
    fn the_button_comes_with_the_mouse_and_goes_after_a_while() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(false).unwrap();
        let bar = bar(&menu);
        let start = Instant::now();
        let at = |x, seconds| bar.moved((x, 5), start + Duration::from_secs(seconds));
        // An app that has just come to the front shows it once.
        assert!(at(5, 0) && at(5, 2) && !at(5, 3) && !at(5, 60));
        // Each movement starts the time again.
        assert!(at(6, 61) && at(7, 63) && at(7, 65) && !at(7, 66));
    }

    #[test]
    fn the_bar_leads_back_home_and_closes_the_app_in_two_steps() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(false).unwrap();
        let ui = menu.global::<Ui>();
        let [other, pid] = ["A", "B"].map(|name| crate::apps::tests::waiting(&menu, name));
        let bar = bar(&menu);
        bar.app.set(Some((pid, 0)));
        let window = bar.window().unwrap();
        window.show().unwrap();
        let press = |key: Key| {
            let text = key.into();
            window.window().dispatch_event(KeyPressed { text });
        };
        let asked = |pid| {
            RUNNING.with_borrow(|running| running.iter().find(|app| app.pid == pid).unwrap().asked)
        };
        window.set_open(true);
        press(Key::Escape);
        assert!(!window.get_open() && ui.get_app_front());

        // Left from Back goes round to Close, which waits, then may end it.
        window.set_open(true);
        press(Key::LeftArrow);
        press(Key::Return);
        let first = asked(pid);
        assert!(first.is_some() && asked(other).is_none());
        assert!(window.get_open() && window.get_busy());
        press(Key::Return);
        assert_eq!(asked(pid), first);
        let late = Instant::now().checked_sub(CLOSES);
        RUNNING.with_borrow_mut(|running| running.iter_mut().for_each(|app| app.asked = late));
        bar.say(window);
        assert!(!window.get_busy() && window.get_note().contains('B'));
        press(Key::Return);
        assert!(asked(pid) > late && window.get_busy());

        press(Key::LeftArrow);
        press(Key::Return);
        assert_eq!((ui.get_app_front(), ui.get_page()), (false, Page::Home));
        end(&menu);
    }
}
