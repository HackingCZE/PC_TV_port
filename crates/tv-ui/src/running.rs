//! Closes apps left open with Home. Only apps that PC TV opened itself are
//! touched.
use crate::chrome::Browser;
use crate::media::Session;
use crate::{MenuWindow, Page, Ui};
use slint::{ComponentHandle, Model};
use std::{cell::RefCell, rc::Rc};
use tv_core::protocol::App;

struct Running {
    browser: Browser,
    media: Rc<RefCell<Session>>,
}

pub fn attach(window: &MenuWindow, browser: Browser, media: Rc<RefCell<Session>>) {
    let state = Rc::new(RefCell::new(Running {
        browser,
        media,
    }));
    let weak = window.as_weak();
    window.on_close_app(move |index| {
        let window = weak.unwrap();
        if index < 0 {
            state.borrow().close_all(&window);
        } else if let Some(app) = App::ALL.get(index as usize) {
            state.borrow().close(&window, *app);
        }
    });
}

impl Running {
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
