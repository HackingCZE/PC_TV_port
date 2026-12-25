mod radios;
mod traffic;

use crate::{MenuWindow, Net, Page, RadioItem, Section, Ui, i18n::t, navigation};
use radios::Action;
pub use radios::{Failure, join};
use slint::{ComponentHandle, Model, ModelRc, SharedString};
use std::{sync::mpsc, thread};

fn open(ui: &Ui) -> bool {
    ui.get_page() == Page::Settings
        && matches!(ui.get_section(), Section::Network | Section::Bluetooth)
}

/// Settings goes to `section`: Bluetooth is `Net.tab` 1, Network the other two.
pub fn enter(menu: &MenuWindow, section: Section) {
    let net = menu.global::<Net>();
    match section {
        Section::Bluetooth => select(&net, 1),
        Section::Network if net.get_tab() == 1 => select(&net, 0),
        _ => {}
    }
}

/// Shows Wi-Fi (0), Bluetooth (1) or Ethernet (2), empty until it has been read.
fn select(net: &Net, tab: i32) {
    if net.get_tab() != tab {
        net.set_tab(tab);
        net.set_adapter("".into());
        net.set_detail("".into());
        net.set_devices(ModelRc::default());
        net.set_available(false);
    }
}

/// The first control of what is shown: its tab, or Scan again in Bluetooth.
pub fn first(menu: &MenuWindow) -> i32 {
    match menu.global::<Net>().get_tab() {
        1 => 13,
        tab => 10 + tab,
    }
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
    // The wizard's Network step asks every two seconds. A request made while
    // a check still runs finds no receiver waiting and is dropped.
    let (tx, rx) = mpsc::sync_channel(0);
    menu.global::<Ui>().on_check_network(move || {
        let _ = tx.try_send(crate::i18n::current());
    });
    let weak = menu.as_weak();
    thread::spawn(move || {
        while let Ok(language) = rx.recv() {
            crate::i18n::use_language(language);
            let link = link();
            if weak
                .upgrade_in_event_loop(move |menu| crate::setup::show_network(&menu, &link))
                .is_err()
            {
                break;
            }
        }
    });
}

/// The Settings page's "Turn on" for Wi-Fi, offered by the wizard.
pub fn wifi_on(menu: &MenuWindow) {
    menu.global::<Net>().set_tab(0);
    request(menu, Action::Power(true));
}

/// What the wizard's Network step shows. Reading it changes nothing.
#[derive(Default)]
pub struct Link {
    /// In WSL, the Windows adapters the way the Settings page shows them.
    pub host: Option<String>,
    /// An Ethernet port is connected.
    pub wired: bool,
    /// A cable is plugged in, connected or not.
    pub plugged: bool,
    /// An Ethernet port exists.
    pub port: bool,
    /// A Wi-Fi adapter exists, and whether its radio is on.
    pub wifi: Option<bool>,
    /// NetworkManager is connecting the Wi-Fi adapter.
    pub connecting: bool,
    /// The Wi-Fi network in use.
    pub network: Option<String>,
    /// The Wi-Fi networks the adapter sees, as the Settings page lists them.
    /// nmcli scans again where its list is older than half a minute.
    pub networks: Vec<RadioItem>,
    /// 1.1.1.1 answers a ping.
    pub internet: bool,
}

pub fn link() -> Link {
    if radios::wsl() {
        let line = |tab| match radios::read(tab, false) {
            Some(r) => [r.label, r.detail]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("  ·  "),
            None => format!("{}  ·  {}", radios::missing(tab), t("net.windows_missing")),
        };
        return Link {
            host: Some(format!("{}\n{}", line(0), line(2))),
            ..Default::default()
        };
    }
    let wifi = radios::read(0, false);
    let ports = radios::read(2, false).map_or_else(Vec::new, |r| r.devices);
    let network = wifi
        .as_ref()
        .and_then(|r| r.devices.iter().find(|d| d.connected))
        .map(|d| d.name.to_string());
    let wired = ports.iter().any(|p| p.connected);
    Link {
        host: None,
        wired,
        plugged: ports.iter().any(|p| radios::carrier(&p.id)),
        port: !ports.is_empty(),
        wifi: wifi.as_ref().map(|r| r.enabled == Some(true)),
        connecting: wifi.is_some() && radios::wifi_connecting(),
        networks: wifi.map_or_else(Vec::new, |r| r.devices),
        internet: (wired || network.is_some()) && traffic::ping().is_some(),
        network,
    }
}

/// The Wi-Fi networks in reach, scanned afresh for the wizard's list. None
/// without an adapter or with Wi-Fi switched off.
pub fn scan() -> Vec<RadioItem> {
    radios::read(0, true).map_or_else(Vec::new, |r| r.devices)
}

fn speed_test(menu: &MenuWindow) {
    let net = menu.global::<Net>();
    if net.get_testing() || menu.global::<Ui>().get_demo() {
        return;
    }
    net.set_testing(true);
    net.set_results(ModelRc::default());
    let weak = menu.as_weak();
    thread::spawn(move || {
        let readings = traffic::speed_test();
        let _ = weak.upgrade_in_event_loop(move |menu| {
            let net = menu.global::<Net>();
            net.set_testing(false);
            if open(&menu.global::<Ui>()) {
                if readings[0] == "—" || readings[1] == "—" {
                    menu.set_message(t("net.test_error").into());
                }
                net.set_results(ModelRc::from(&readings.map(SharedString::from)[..]));
            }
        });
    });
}

fn request(menu: &MenuWindow, action: Action) {
    let net = menu.global::<Net>();
    if net.get_busy() || menu.global::<Ui>().get_demo() {
        return;
    }
    net.set_busy(true);
    let tab = net.get_tab();
    let weak = menu.as_weak();
    let language = crate::i18n::current();
    thread::spawn(move || {
        crate::i18n::use_language(language);
        let scan = matches!(action, Action::Refresh(true));
        let refresh = matches!(action, Action::Refresh(_));
        let message = match &action {
            Action::Connect(item, _) if item.connected => "net.disconnected_ok",
            Action::Connect(item, _) if tab == 1 && !item.paired => "paired",
            _ => "connected",
        };
        let ok = radios::execute(tab, action);
        let radio = if refresh {
            radios::read(tab, scan)
        } else {
            None
        };
        let _ = weak.upgrade_in_event_loop(move |menu| {
            let ui = menu.global::<Ui>();
            let net = menu.global::<Net>();
            net.set_busy(false);
            if ui.get_page() == Page::Connection {
                net.set_progress(t(if ok { message } else { "net.failed" }).into());
                net.set_finished(ok);
                ui.set_focus_id(0);
                return;
            }
            if !open(&ui) {
                return;
            }
            if net.get_tab() != tab || language != crate::i18n::current() || !refresh {
                if !ok {
                    menu.set_message(t("net.failed").into());
                }
                net.invoke_refresh();
                return;
            }
            let radio = radio.unwrap_or_else(|| radios::Radio {
                label: radios::missing(tab).into(),
                detail: t(if net.get_host() {
                    "net.windows_missing"
                } else if tab == 1 {
                    "net.bluez"
                } else {
                    "net.nm"
                })
                .into(),
                enabled: None,
                devices: Vec::new(),
            });
            net.set_adapter(radio.label.into());
            net.set_detail(radio.detail.into());
            net.set_available(radio.enabled.is_some());
            net.set_powered(radio.enabled.unwrap_or(false));
            // Preserve focus by device ID when scan results change order.
            let id = ui.get_focus_id();
            if id >= 16 {
                let current = net.get_devices().row_data((id - 16) as usize);
                let next = current.and_then(|old| {
                    radio
                        .devices
                        .iter()
                        .position(|d| d.name == old.name && d.id == old.id)
                });
                ui.set_focus_id(next.map_or(13, |i| 16 + i as i32));
            } else if id == 14 && (net.get_host() || !net.get_available()) {
                ui.set_focus_id(13);
            }
            net.set_devices(ModelRc::from(radio.devices.as_slice()));
        });
    });
}

pub fn navigate(menu: &MenuWindow, id: i32, dx: i32, dy: i32) -> i32 {
    let net = menu.global::<Net>();
    // Test network (15) is above the tabs Wi-Fi (10) and Ethernet (12), the
    // devices are 16 on. Bluetooth starts at Scan again (13).
    let last = 15 + net.get_devices().row_count() as i32;
    let secondary = net.get_available() && !net.get_host();
    match (id, dx, dy) {
        (15.., -1, _) => id,
        (15, _, 1) => 10 + net.get_tab(),
        (10..=12, _, -1) => 15,
        (12, _, 1) if secondary => 14,
        (10..=12, _, 1) => 13,
        (10..=12, _, _) => (id + 2 * dx).clamp(10, 12),
        (13, 1, _) if secondary => 14,
        (14, -1, _) => 13,
        (13 | 14, _, -1) if net.get_tab() != 1 => 10 + net.get_tab(),
        (13 | 14, _, 1) if last >= 16 => 16,
        (16, _, -1) => 13,
        (16.., _, _) => (id + dy).clamp(16, last.max(16)),
        _ => id,
    }
}

pub fn activate(menu: &MenuWindow, id: i32) {
    let net = menu.global::<Net>();
    let ui = menu.global::<Ui>();
    match id {
        15 => speed_test(menu),
        10 | 12 => {
            select(&net, id - 10);
            net.invoke_refresh();
        }
        13 => request(menu, Action::Refresh(true)),
        14 if !net.get_host() && net.get_available() => {
            request(menu, Action::Power(!net.get_powered()))
        }
        16.. if !net.get_busy() => {
            let Some(device) = net.get_devices().row_data((id - 16) as usize) else {
                return;
            };
            let status_only = if net.get_host() {
                net.get_tab() == 2 || device.connected || (net.get_tab() == 1 && device.paired)
            } else {
                net.get_tab() != 1 && device.connected
            };
            net.set_selected_device(device);
            net.set_choosing(false);
            net.set_key_set(0);
            net.set_security(0);
            net.set_progress("".into());
            net.set_finished(status_only);
            set_password(&net, String::new());
            key_set(&ui, 0);
            navigation::go(&ui, Page::Connection, 0);
        }
        _ => {}
    }
}

pub fn move_connection(menu: &MenuWindow, id: i32, dx: i32, dy: i32) -> i32 {
    let net = menu.global::<Net>();
    if net.get_busy() || net.get_finished() {
        return 0;
    }
    if net.get_choosing() {
        return (id + dy).clamp(48, 52);
    }
    if id == 47 {
        return match dy {
            -1 => 46,
            1 => 1,
            _ => 47,
        };
    }
    if id == 46 {
        if dy == 1 {
            return if net.get_editable() { 47 } else { 1 };
        }

        return 46;
    }
    if id <= 1 && dy < 0 && net.get_wifi() {
        return if net.get_editable() { 47 } else { 46 };
    }
    if net.get_editable() {
        navigation::grid(id, &[2, 11, 11, 11, 11], dx, dy)
    } else {
        (id + dx).clamp(0, 1)
    }
}

fn accepts_security(security: &str, mode: i32) -> bool {
    match mode {
        0 => true,
        1 => security.is_empty(),
        2 => security
            .split_whitespace()
            .any(|s| matches!(s, "WPA" | "WPA1")),
        3 => security.contains("WPA2"),
        4 => security.contains("WPA3"),
        _ => false,
    }
}

fn set_password(net: &Net, value: String) {
    if value.is_empty() {
        net.set_reveal(false);
    }
    net.set_mask("•".repeat(value.chars().count()).into());
    net.set_passphrase(value.into());
}

pub fn password_text(menu: &MenuWindow, text: &str) {
    let net = menu.global::<Net>();
    if !net.get_editable() {
        return;
    }
    net.set_progress("".into());
    let mut value = net.get_passphrase().to_string();
    if value.len() + text.len() <= 64 && !text.chars().any(char::is_control) {
        crate::entry::edit(&menu.global::<Ui>(), &mut value, text);
    }
    set_password(&net, value);
}

pub fn password_action(menu: &MenuWindow, id: i32) {
    let net = menu.global::<Net>();
    let ui = menu.global::<Ui>();
    if net.get_choosing() {
        net.set_choosing(false);
        if (48..=52).contains(&id) {
            net.set_security(id - 48);
            net.set_progress("".into());
        }
        ui.set_focus_id(46);
        return;
    }
    if id == 0 {
        set_password(&net, String::new());
        navigation::go(&ui, Page::Settings, first(menu));
        return;
    }
    if net.get_busy() || net.get_finished() {
        return;
    }
    if id == 47 && net.get_editable() {
        net.set_progress("".into());
        net.set_reveal(!net.get_reveal());
        return;
    }
    if id == 46 {
        net.set_choosing(true);
        ui.set_focus_id(48 + net.get_security());
        net.set_progress("".into());
        return;
    }
    if id == 1 {
        let device = net.get_selected_device();
        if net.get_wifi() && !accepts_security(&device.security, net.get_security()) {
            net.set_progress(t("net.mismatch").into());
            return;
        }
        let password = net.get_passphrase().to_string();
        set_password(&net, String::new());
        ui.set_focus_id(0);
        let progress = if device.connected {
            "net.disconnecting"
        } else if net.get_tab() == 1 && !device.paired {
            "net.pairing"
        } else {
            "net.connecting"
        };
        net.set_progress(t(progress).into());
        request(menu, Action::Connect(device, password));
        return;
    }
    if !net.get_editable() {
        return;
    }
    let row = (id - 2) / 11;
    let col = (id - 2) % 11;
    match (row, col) {
        (0, 10) => password_text(menu, ""),
        (3, 10) => password_text(menu, " "),
        (1, 10) if ui.get_keyboard() == 2 => {
            net.set_key_set(0);
            crate::keyboard::next(&ui);
        }
        (1 | 2, 10) => {
            let set = if net.get_key_set() == row { 0 } else { row };
            net.set_key_set(set);
            key_set(&ui, set);
        }
        _ => {
            if let Some(key) = ui.get_letters().row_data((row * 10 + col) as usize) {
                password_text(menu, &key);
            }
        }
    }
}

/// The keys for a password: letters (0), capitals (1) or symbols (2). The
/// wizard's text entry uses them too.
pub(crate) fn key_set(ui: &Ui, set: i32) {
    crate::keyboard::show_latin(ui);
    match set {
        1 => {
            let letters = ui.get_letters();
            let capitals: Vec<SharedString> =
                letters.iter().map(|s| s.to_uppercase().into()).collect();
            ui.set_letters(ModelRc::from(capitals.as_slice()));
        }
        2 => crate::keyboard::fill(ui, crate::keyboard::PUNCTUATION.chars()),
        _ => {}
    }
}
