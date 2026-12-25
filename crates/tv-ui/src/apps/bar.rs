//! PC TV's own button over an app in front, for a mouse, which has no Home
//! key. It is a small window that the window manager does not handle
//! (override-redirect). So it stays above a full-screen app, is in no list of
//! windows and never takes the keyboard.
use super::*;
use crate::AppBar;
use slint::winit_030::winit::platform::x11::WindowAttributesExtX11;
use slint::winit_030::winit::window::WindowAttributes;
use slint::{PhysicalPosition, Weak};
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
    /// Where the mouse is, and since when.
    mouse: Cell<Option<((i16, i16), Instant)>>,
}

pub fn attach(menu: &MenuWindow) {
    let bar = Rc::new(Bar {
        menu: menu.as_weak(),
        window: OnceCell::new(),
        mouse: Cell::new(None),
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
            self.hide();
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
        // The menu behind the app always has the place and size of the screen.
        let (corner, screen) = (menu.window().position(), menu.window().size());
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

    fn hide(&self) {
        if let Some(window) = self.window.get().filter(|w| w.window().is_visible()) {
            let _ = window.hide();
        }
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
            let menu = self.menu.clone();
            window.on_chosen(move || {
                if let Some(menu) = menu.upgrade() {
                    home(&menu);
                }
            });
            let _ = self.window.set(window);
        }
        self.window.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(menu: &MenuWindow) -> Rc<Bar> {
        Rc::new(Bar {
            menu: menu.as_weak(),
            window: OnceCell::new(),
            mouse: Cell::new(None),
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
}
