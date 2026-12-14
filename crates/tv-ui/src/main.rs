mod view_model;

use std::{thread, time::Duration};
use tv_core::protocol::{self, App};
use view_model::{MemoryView, app_name, launch_message};

slint::include_modules!();

fn dashboard() -> Result<MenuWindow, slint::PlatformError> {
    let window = MenuWindow::new()?;
    let names = App::ALL.map(|app| slint::SharedString::from(app_name(app)));
    window.set_apps(slint::ModelRc::from(&names[..]));
    let weak = window.as_weak();
    window.on_launch(move |index| {
        let Some(app) = App::ALL.get(index as usize).copied() else {
            return;
        };
        let window = weak.unwrap();
        if window.get_launching() {
            return;
        }
        window.set_launching(true);
        window.set_message(format!("Spouštím {}…", app_name(app)).into());
        let weak = window.as_weak();
        thread::spawn(move || {
            let message = launch_message(app, protocol::launch(app));
            let _ = weak.upgrade_in_event_loop(move |window| {
                window.set_launching(false);
                window.set_message(message.into());
            });
        });
    });
    window.on_close_requested(move || {
        let _ = slint::quit_event_loop();
    });
    Ok(window)
}

fn main() -> Result<(), slint::PlatformError> {
    let window = dashboard()?;
    let weak = window.as_weak();
    // Keep service restarts and slow reads off the window's event loop.
    thread::spawn(move || {
        loop {
            let view = MemoryView::from_sample(protocol::read_memory().ok());
            if weak
                .upgrade_in_event_loop(move |window| {
                    window.set_online(view.online);
                    window.set_above_limit(view.above_limit);
                    window.set_percentage(view.percentage.into());
                    window.set_usage(view.usage);
                    window.set_details(view.details.into());
                })
                .is_err()
            {
                break;
            }
            thread::sleep(Duration::from_secs(1));
        }
    });
    window.run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::platform::{Key, PointerEventButton, WindowEvent};
    use slint::{LogicalPosition, LogicalSize};
    use std::{cell::Cell, rc::Rc};

    fn press(menu: &MenuWindow, key: Key) {
        menu.window()
            .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        menu.window()
            .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
    }

    #[test]
    fn navigation_launch_click_and_memory_toggle() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = dashboard().unwrap();
        let launched = Rc::new(Cell::new(None));
        let observed = launched.clone();
        menu.on_launch(move |index| observed.set(Some(index)));
        menu.window().set_size(LogicalSize::new(700., 680.));
        menu.show().unwrap();
        press(&menu, Key::UpArrow);
        assert_eq!(menu.get_selected(), 0);
        press(&menu, Key::DownArrow);
        press(&menu, Key::Return);
        assert_eq!(launched.get(), Some(1));

        let position = LogicalPosition::new(120., 115.);
        let button = PointerEventButton::Left;
        menu.window()
            .dispatch_event(WindowEvent::PointerPressed { position, button });
        menu.window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
        assert_eq!(launched.get(), Some(0));
        assert_eq!(menu.get_selected(), 0);

        for _ in 0..6 {
            press(&menu, Key::DownArrow);
        }
        assert_eq!(menu.get_selected(), 5);
        press(&menu, Key::UpArrow);
        press(&menu, Key::Return);
        assert!(!menu.get_expanded());
        press(&menu, Key::Escape);
        assert_eq!(menu.get_selected(), 0);
        assert_eq!(launched.get(), Some(0));
        menu.hide().unwrap();
    }
}
