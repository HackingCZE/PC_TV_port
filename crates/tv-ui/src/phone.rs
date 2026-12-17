use crate::{MenuWindow, Page, Ui, navigation, remote::Remote, t};
use slint::{ComponentHandle, Image, ModelRc, Rgb8Pixel, SharedPixelBuffer};
use std::{cell::RefCell, rc::Rc};

fn qr(url: &str) -> Image {
    // Keep the four-module quiet zone inside the image. The card adds no extra padding.
    let code = qrcode::QrCode::with_error_correction_level(url, qrcode::EcLevel::H)
        .expect("bounded LAN address");
    let size = (code.width() + 8) as u32;
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(size, size);
    for (i, pixel) in buffer.make_mut_slice().iter_mut().enumerate() {
        let x = i % size as usize;
        let y = i / size as usize;
        let inner = 4..code.width() + 4;
        let dark =
            inner.contains(&x) && inner.contains(&y) && code[(x - 4, y - 4)] == qrcode::Color::Dark;
        *pixel = if dark {
            Rgb8Pixel::new(0, 0, 0)
        } else {
            Rgb8Pixel::new(255, 255, 255)
        };
    }
    Image::from_rgb8(buffer)
}

fn refresh(ui: &Ui, remote: &Remote) {
    let mut state = remote.access.lock().unwrap();
    if let Some(pin) = state.renew_expired() {
        ui.set_phone_pin(pin.into());
    }
    ui.set_validity(state.remaining());
    ui.set_pin_locked(state.locked());
    ui.set_reset_delay(state.cooldown());
    if ui.get_validity() == 0 {
        ui.set_phone_pin("".into());
    }
}

pub fn attach(menu: &MenuWindow, popups: crate::chrome::PopupPolicy) {
    let ui = menu.global::<Ui>();
    if ui.get_demo() {
        let url = "http://192.168.1.42/";
        ui.set_phone_url(url.into());
        ui.set_qr(qr(url));
    }
    let cursor = slint::Timer::default();
    let weak = menu.as_weak();
    ui.on_cursor_activity(move || {
        let window = weak.unwrap();
        window.global::<Ui>().set_cursor_visible(true);
        let weak = window.as_weak();
        cursor.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_secs(3),
            move || {
                if let Some(window) = weak.upgrade() {
                    window.global::<Ui>().set_cursor_visible(false);
                }
            },
        );
    });
    let service = Rc::new(RefCell::new(None::<Remote>));
    let state = service.clone();
    let weak = menu.as_weak();
    ui.on_phone_tick(move || {
        if let Some(remote) = state.borrow().as_ref() {
            refresh(&weak.unwrap().global::<Ui>(), remote);
        }
    });
    let state = service.clone();
    let weak = menu.as_weak();
    ui.on_cancel_pin(move || {
        if let Some(remote) = state.borrow().as_ref() {
            remote.access.lock().unwrap().cancel();
        }
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        ui.set_phone_pin("".into());
        ui.set_validity(0);
    });
    let weak = menu.as_weak();
    ui.on_manage_phone(move |action| {
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        let mut current = service.borrow_mut();
        if current.is_none() {
            *current = Remote::start(&menu, popups.clone());
        }
        let Some(remote) = current.as_mut() else {
            menu.set_message(t("pair.error").into());
            return;
        };
        if action > 0 {
            let mut state = remote.access.lock().unwrap();
            state.remove((action - 1) as usize);
            let names = state.names();
            ui.set_phones(ModelRc::from(names.as_slice()));
            ui.set_focus_id((10 + action).min(10 + names.len() as i32));
            return;
        }
        let mut state = remote.access.lock().unwrap();
        if action == RESET && state.cooldown() > 0 {
            menu.set_message(t("pair.wait").into());
            return;
        }
        let Some(pin) = state.issue() else {
            menu.set_message(t("pair.error").into());
            return;
        };
        drop(state);
        let url = remote.url();
        ui.set_phone_pin(pin.into());
        ui.set_local_http(url.starts_with("http://"));
        ui.set_long_url(url.len() > 31);
        ui.set_qr(qr(&url));
        ui.set_phone_url(url.into());
        refresh(&ui, remote);
        navigation::go(&ui, Page::Pairing, 0);
    });
}

const RESET: i32 = -1;

pub fn action(ui: &Ui, id: i32) {
    match id {
        0 => {
            ui.set_section(4);
            navigation::go(ui, Page::Settings, 10);
        }
        1 => ui.invoke_manage_phone(RESET),
        _ => {}
    }
}
