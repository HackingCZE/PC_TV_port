use crate::{MenuWindow, Page, Ui, navigation, preferences, remote::Remote, t};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgb8Pixel, SharedPixelBuffer};
use std::{cell::RefCell, rc::Rc};

pub fn valid_name(name: &str) -> bool {
    (1..=20).contains(&name.len())
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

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

fn pairing_url(host: &str, http: bool, windows: bool) -> String {
    if !http {
        format!("https://{host}/")
    } else if windows && host != "pctv.local" {
        format!("http://{host}/pc-tv/")
    } else {
        format!("http://{host}/")
    }
}

fn update_qr(ui: &Ui) {
    let url = if ui.get_qr_ip() {
        ui.get_phone_ip()
    } else {
        ui.get_phone_url()
    };
    ui.set_qr(qr(&url));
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
        ui.set_draft("".into());
        ui.set_phone_pin("".into());
        ui.set_validity(0);
    });
    let weak = menu.as_weak();
    ui.on_manage_phone(move |action| {
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        let mut current = service.borrow_mut();
        let editing = ui.get_page() == Page::PhoneEdit;
        if editing && action == SAVE {
            let name = ui.get_draft().to_ascii_lowercase();
            if !valid_name(&name) {
                menu.set_message(t("pair.invalid").into());
                return;
            }
            if ui.get_host_name() != name {
                current.take();
                ui.set_phones(ModelRc::default());
                ui.set_host_name(name.into());
            }
            preferences::changed(&menu);
        }
        let fresh = current.is_none();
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
        if fresh || action == OPEN || action == RESET {
            let Some(pin) = state.issue() else {
                menu.set_message(t("pair.error").into());
                return;
            };
            ui.set_phone_pin(pin.into());
        }
        drop(state);
        let named = remote.advertise(&ui.get_host_name());
        let addr = remote.ip_authority();
        let host = if named {
            remote.access.lock().unwrap().host.clone()
        } else {
            menu.set_message(t("pair.fallback").into());
            addr.clone()
        };
        let http = remote.addr.port() == 80 && !cfg!(test);
        let windows = remote.on_windows_http();
        let url = pairing_url(&host, http, windows);
        ui.set_phone_ip(pairing_url(&addr, http, windows).into());
        ui.set_local_http(http);
        ui.set_long_url(url.len() > 31);
        ui.set_phone_url(url.into());
        ui.set_qr_ip(!named);
        update_qr(&ui);
        ui.set_draft("".into());
        refresh(&ui, remote);
        navigation::go(&ui, Page::Pairing, 0);
    });
}

const OPEN: i32 = 0;
const RESET: i32 = -1;
const SAVE: i32 = -2;
const CANCEL: i32 = -3;

pub fn action(ui: &Ui, id: i32) {
    if ui.get_page() == Page::Pairing {
        match id {
            0 => {
                ui.set_section(4);
                navigation::go(ui, Page::Settings, 10);
            }
            1 => {
                ui.set_draft(ui.get_host_name());
                navigation::keyboard(ui, false);
                let keys = ui
                    .get_letters()
                    .iter()
                    .filter(|v| v.as_bytes()[0].is_ascii_alphanumeric() || v == "-")
                    .collect::<Vec<_>>();
                ui.set_letters(ModelRc::from(keys.as_slice()));
                navigation::go(ui, Page::PhoneEdit, 1);
            }
            2 => ui.invoke_manage_phone(RESET),
            3 => {
                ui.set_qr_ip(!ui.get_qr_ip());
                update_qr(ui);
            }
            _ => {}
        }
        return;
    }
    match id {
        0 => ui.invoke_manage_phone(CANCEL),
        1 => type_char(ui, ""),
        2 => ui.invoke_manage_phone(SAVE),
        _ => {
            if let Some(c) = ui.get_letters().row_data((id - 3) as usize) {
                type_char(ui, &c);
            }
        }
    }
}

pub fn type_char(ui: &Ui, text: &str) {
    let mut value = ui.get_draft().to_string();
    if text.is_empty() {
        value.pop();
    } else if value.len() + text.len() <= 20
        && text.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        value.push_str(&text.to_ascii_lowercase());
    }
    ui.set_draft(value.into());
}

#[test]
fn phone_domains_are_single_local_labels() {
    for s in [
        "",
        "a.example",
        "-a",
        "a-",
        "a:80",
        "ab/c",
        "ab cd",
        "abcdefghijklmnopqrstuv",
    ] {
        assert!(!valid_name(s));
    }
    assert!(valid_name("living-room-2"));
}

#[test]
fn phone_urls_follow_device_name_and_windows_reservations() {
    assert_eq!(pairing_url("pctv.local", true, true), "http://pctv.local/");
    assert_eq!(
        pairing_url("192.168.1.111", true, true),
        "http://192.168.1.111/pc-tv/"
    );
    assert_eq!(
        pairing_url("living-room.local", true, true),
        "http://living-room.local/pc-tv/"
    );
    assert_eq!(
        pairing_url("living-room.local", true, false),
        "http://living-room.local/"
    );
    assert_eq!(
        pairing_url("192.168.1.111", true, false),
        "http://192.168.1.111/"
    );
}
