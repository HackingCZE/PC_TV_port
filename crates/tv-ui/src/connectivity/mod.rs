mod radios;
mod traffic;

use crate::{MenuWindow, Net, Page, Ui, i18n::t, navigation};
use radios::Action;
use slint::{ComponentHandle, Model, ModelRc, SharedString};
use std::{sync::mpsc, thread};

fn open(ui: &Ui) -> bool {
    ui.get_page() == Page::Settings && ui.get_section() == 5
}

pub fn attach(menu: &MenuWindow) {
    let net = menu.global::<Net>();
    net.set_host(radios::wsl());
    let weak = menu.as_weak();
    let (tx, rx) = mpsc::sync_channel(1);
    net.on_sample(move |reset| {
        let _ = tx.try_send(reset);
    });
    thread::spawn(move || {
        let mut traffic = traffic::Traffic::default();
        while let Ok(reset) = rx.recv() {
            if reset {
                traffic = traffic::Traffic::default();
            }
            let values = traffic
                .sample()
                .unwrap_or_else(|| std::array::from_fn(|_| "—".into()));
            if weak
                .upgrade_in_event_loop(move |menu| {
                    if open(&menu.global::<Ui>()) {
                        menu.global::<Net>()
                            .set_values(ModelRc::from(&values.map(SharedString::from)[..]));
                    }
                })
                .is_err()
            {
                break;
            }
        }
    });
    let weak = menu.as_weak();
    net.on_refresh(move || request(&weak.unwrap(), Action::Refresh(false)));
}

fn request(menu: &MenuWindow, action: Action) {
    let net = menu.global::<Net>();
    if net.get_busy() || menu.global::<Ui>().get_demo() {
        return;
    }
    net.set_busy(true);
    let bluetooth = net.get_bluetooth();
    let weak = menu.as_weak();
    let language = crate::i18n::current();
    thread::spawn(move || {
        crate::i18n::use_language(language);
        let scan = matches!(action, Action::Refresh(true));
        let ok = radios::execute(bluetooth, action);
        let radio = radios::read(bluetooth, scan);
        let _ = weak.upgrade_in_event_loop(move |menu| {
            let ui = menu.global::<Ui>();
            let net = menu.global::<Net>();
            net.set_busy(false);
            if !open(&ui) {
                return;
            }
            if net.get_bluetooth() != bluetooth || language != crate::i18n::current() {
                net.invoke_refresh();
                return;
            }
            if !ok {
                menu.set_message(t("net.failed").into());
            }
            let radio = radio.unwrap_or_else(|| radios::Radio {
                label: t("net.unavailable").to_owned(),
                detail: t(if net.get_host() {
                    "net.windows_missing"
                } else if bluetooth {
                    "net.bluez"
                } else {
                    "net.nm"
                })
                .to_owned(),
                enabled: None,
                devices: Vec::new(),
            });
            net.set_adapter(radio.label.into());
            net.set_detail(radio.detail.into());
            net.set_available(radio.enabled.is_some());
            net.set_powered(radio.enabled.unwrap_or(false));
            // Preserve the selected device as signal strength and order change.
            let id = ui.get_focus_id();
            if id >= 14 {
                let current = net.get_devices().row_data((id - 14) as usize);
                let next = current.and_then(|old| {
                    radio
                        .devices
                        .iter()
                        .position(|d| d.name == old.name && d.id == old.id)
                });
                ui.set_focus_id(next.map_or(12, |i| 14 + i as i32));
            } else if id == 13 && !net.get_host() && !net.get_available() {
                ui.set_focus_id(12);
            }
            net.set_devices(ModelRc::from(radio.devices.as_slice()));
        });
    });
}

pub fn navigate(menu: &MenuWindow, id: i32, dx: i32, dy: i32) -> i32 {
    let net = menu.global::<Net>();
    let last = 13 + net.get_devices().row_count() as i32;
    let secondary = net.get_available() || net.get_host();
    match (id, dx, dy) {
        (10 | 12 | 14.., -1, _) => 5,
        (10, 1, _) => 11,
        (11, -1, _) => 10,
        (10 | 11, _, 1) => {
            if secondary {
                id + 2
            } else {
                12
            }
        }
        (12, 1, _) if secondary => 13,
        (13, -1, _) => 12,
        (12 | 13, _, -1) => id - 2,
        (12 | 13, _, 1) if last >= 14 => 14,
        (14, _, -1) => 12,
        (14.., _, _) => (id + dy).clamp(14, last.max(14)),
        _ => id,
    }
}

pub fn activate(menu: &MenuWindow, id: i32) {
    let net = menu.global::<Net>();
    let ui = menu.global::<Ui>();
    match id {
        10 | 11 => {
            if net.get_bluetooth() != (id == 11) {
                net.set_bluetooth(id == 11);
                net.set_adapter("".into());
                net.set_detail("".into());
                net.set_devices(ModelRc::default());
                net.set_available(false);
            }
            net.invoke_refresh();
        }
        12 => request(menu, Action::Refresh(true)),
        13.. if net.get_host() => request(menu, Action::Settings),
        13 if net.get_available() => request(menu, Action::Power(!net.get_powered())),
        14.. if !net.get_busy() => {
            let Some(device) = net.get_devices().row_data((id - 14) as usize) else {
                return;
            };
            if net.get_bluetooth() {
                request(
                    menu,
                    if device.connected {
                        Action::Disconnect(device.id.to_string())
                    } else {
                        Action::Connect(device.id.to_string(), String::new())
                    },
                );
            } else if !device.connected {
                net.set_selected(device.name);
                net.set_key_set(0);
                set_password(&net, String::new());
                navigation::keyboard(&ui, false);
                navigation::go(&ui, Page::Wifi, 0);
            }
        }
        _ => {}
    }
}

fn set_password(net: &Net, value: String) {
    net.set_mask("•".repeat(value.chars().count()).into());
    net.set_passphrase(value.into());
}

pub fn password_text(menu: &MenuWindow, text: &str) {
    let net = menu.global::<Net>();
    let mut value = net.get_passphrase().to_string();
    if text.is_empty() {
        value.pop();
    } else if value.len() + text.len() <= 64 && !text.chars().any(char::is_control) {
        value.push_str(text);
    }
    set_password(&net, value);
}

pub fn password_action(menu: &MenuWindow, id: i32) {
    let net = menu.global::<Net>();
    let ui = menu.global::<Ui>();
    if id <= 1 {
        let password = net.get_passphrase();
        set_password(&net, String::new());
        if id == 1 {
            request(
                menu,
                Action::Connect(net.get_selected().to_string(), password.to_string()),
            );
        }
        navigation::go(&ui, Page::Settings, 10);
        return;
    }
    let row = (id - 2) / 11;
    let col = (id - 2) % 11;
    match (row, col) {
        (0, 10) => password_text(menu, ""),
        (3, 10) => password_text(menu, " "),
        (1 | 2, 10) => {
            let set = if net.get_key_set() == row { 0 } else { row };
            net.set_key_set(set);
            navigation::keyboard(&ui, false);
            if set == 1 {
                let keys: Vec<SharedString> = ui
                    .get_letters()
                    .iter()
                    .map(|s| s.to_uppercase().into())
                    .collect();
                ui.set_letters(ModelRc::from(keys.as_slice()));
            } else if set == 2 {
                let keys: Vec<SharedString> = r##"!@#$%^&*()_+-={}[]|\:;'"<>,.?/~`12345678"##
                    .chars()
                    .map(|c| c.to_string().into())
                    .collect();
                ui.set_letters(ModelRc::from(keys.as_slice()));
            }
        }
        _ => {
            if let Some(key) = ui.get_letters().row_data((row * 10 + col) as usize) {
                password_text(menu, &key);
            }
        }
    }
}
