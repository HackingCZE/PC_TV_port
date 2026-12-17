//! The first-run wizard: which step follows which, and the glue to the page.
use crate::entry::{self, FIELD};
use crate::{MenuWindow, Page, Ui, connectivity::Link, i18n, navigation::go, password};
use slint::{ComponentHandle, Model};
use std::{path::Path, sync::atomic::Ordering};

pub mod wifi;

// Steps, counted from 0: Language, Network, Chrome, Password, Favourite sites.
const STEPS: i32 = 5;
const NETWORK: i32 = 1;
const CHROME: i32 = 2;
const PASSWORD: i32 = 3;
const SITES: i32 = 4;
// Focus ids. The language rows are 0 (English) and 1 (Čeština).
pub const BACK: i32 = 2;
const SKIP: i32 = 3;
pub const CONTINUE: i32 = 4;
// The step's own button above the others: the Network step's Wi-Fi button,
// see `wifi_row`, or the Chrome step's download button.
const ACTION: i32 = 5;
// The Favourite sites step's rows: the default sites, then none.
const DEFAULTS: i32 = 6;
// The Password step's Set password, right of its two fields (see `entry`).
const SET: i32 = 12;

/// The step after `step`, or `None` once the last one is done.
fn next(step: i32) -> Option<i32> {
    (step + 1 < STEPS).then_some(step + 1)
}

fn previous(step: i32) -> i32 {
    (step - 1).max(0)
}

/// Where Skip leads. Without a network there is nothing to download, so
/// skipping the Network step passes the Chrome step as well.
fn skip(step: i32) -> Option<i32> {
    next(if step == NETWORK { step + 1 } else { step })
}

/// The Network step's Ethernet row, numbered as the `setup.net.cable.*`
/// texts: 0 hides it where there is no port, 1 connected, 2 a cable is
/// plugged in and waits for the network, 3 no cable.
fn cable_row(link: &Link) -> i32 {
    if !link.port {
        0
    } else if link.wired {
        1
    } else if link.plugged {
        2
    } else {
        3
    }
}

/// The Wi-Fi row, numbered as the `setup.net.wifi.*` texts: 1 no adapter,
/// 2 switched off, 3 not connected, 4 connected, 5 connecting, as an adapter
/// just plugged in does to a saved network. It does not depend on the cable,
/// so a Wi-Fi adapter plugged in next to a cable can still be used.
fn wifi_row(link: &Link) -> i32 {
    match link.wifi {
        _ if link.network.is_some() => 4,
        None => 1,
        Some(false) => 2,
        Some(true) if link.connecting => 5,
        Some(true) => 3,
    }
}

/// Whether the Wi-Fi row has a button: 2 "Turn on Wi-Fi", 3 and 5 "Choose a
/// Wi-Fi network" and 4 "Change network", which open the Wi-Fi list.
fn has_action(wifi: i32) -> bool {
    wifi >= 2
}

/// The line under the rows, numbered as the `setup.net.internet.*` texts:
/// 1 the internet works, 2 it cannot be reached, 3 nothing is connected.
fn internet_line(link: &Link) -> i32 {
    if !link.wired && link.network.is_none() {
        3
    } else if link.internet {
        1
    } else {
        2
    }
}

/// The Chrome step's line, numbered as in setup.slint: 1 installed, 2 missing
/// with a download button, 3 downloading, 4 the download failed and the
/// button stays to try again, 5 no installer, as in development, where
/// Chrome is installed separately.
fn chrome_line(chrome: bool, installer: bool, installing: bool) -> i32 {
    if installing {
        3
    } else if chrome {
        1
    } else if installer {
        2
    } else {
        5
    }
}

fn chrome_now() -> i32 {
    use crate::chrome::{CHROME, INSTALLER, INSTALLING};
    let exists = |path| Path::new(path).exists();
    chrome_line(
        exists(CHROME),
        exists(INSTALLER),
        INSTALLING.load(Ordering::Relaxed),
    )
}

/// The download started on the Chrome step has ended. Returns whether the
/// step is shown and took the news.
pub fn installed(ui: &Ui, done: bool) -> bool {
    let shown = ui.get_page() == Page::Setup && ui.get_setup_step() == CHROME;
    if shown {
        ui.set_setup_chrome(if done { 1 } else { 4 });
    }
    shown
}

/// Whether the step shows its own button, `ACTION`.
fn has_button(ui: &Ui) -> bool {
    match ui.get_setup_view() {
        wifi::OVERVIEW => has_action(ui.get_setup_wifi()) || matches!(ui.get_setup_chrome(), 2 | 4),
        // Search again, where no network was found.
        view => view == wifi::LIST && ui.get_setup_networks().row_count() == 0,
    }
}

/// The Password step's Set password: checks the two fields, then changes the
/// password from the default on a thread. The fields are emptied either way.
/// `Ui.setup-password` follows it: 1 changing, 2 changed, 3 refused with
/// `Ui.setup-note` saying why.
fn set_password(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    if ui.get_setup_password() == 1 {
        return;
    }
    let [new, again, _] = entry::take(&ui);
    let refusal = match password::check(&new, &again) {
        Err(id) => id,
        // passwd is the system's, which neither the preview nor WSL may change.
        Ok(()) if ui.get_demo() || window.global::<crate::Net>().get_host() => "password.none",
        Ok(()) => {
            ui.set_setup_password(1);
            let weak = window.as_weak();
            std::thread::spawn(move || {
                let result = password::change(password::DEFAULT, &new);
                let _ = weak.upgrade_in_event_loop(move |window| {
                    let ui = window.global::<Ui>();
                    match result {
                        Ok(()) => ui.set_setup_password(2),
                        Err(reason) if reason.is_empty() => refuse(&ui, i18n::t("password.failed")),
                        Err(reason) => refuse(&ui, &reason),
                    }
                });
            });
            return;
        }
    };
    refuse(&ui, i18n::t(refusal));
}

fn refuse(ui: &Ui, why: &str) {
    ui.set_setup_note(why.into());
    ui.set_setup_password(3);
}

/// Shows a network check. On the overview, focus moves to Continue once the
/// box gets connected by cable or Wi-Fi, and when the Wi-Fi button goes away
/// under it.
pub fn show_network(window: &MenuWindow, link: &Link) {
    let ui = window.global::<Ui>();
    if ui.get_page() != Page::Setup || ui.get_setup_step() != NETWORK {
        return;
    }
    if let Some(host) = &link.host {
        let text = i18n::t("setup.net.wsl").replace("{host}", host);
        return ui.set_setup_internet(text.into());
    }
    let (cable, wifi) = (cable_row(link), wifi_row(link));
    let was_connected = ui.get_setup_cable() == 1 || ui.get_setup_wifi() == 4;
    if ui.get_setup_view() == wifi::OVERVIEW
        && ((cable == 1 || wifi == 4) && !was_connected
            || ui.get_focus_id() == ACTION && !has_action(wifi))
    {
        ui.set_focus_id(CONTINUE);
    }
    ui.set_setup_cable(cable);
    ui.set_setup_wifi(wifi);
    let name = link.network.as_deref().unwrap_or_default();
    let text = i18n::t(&format!("setup.net.wifi.{wifi}")).replace("{name}", name);
    ui.set_setup_wifi_text(text.into());
    let line = i18n::t(&format!("setup.net.internet.{}", internet_line(link)));
    ui.set_setup_internet(line.into());
    wifi::checked(&ui, wifi, &link.networks);
}

/// The Favourite sites row under `id`, as whether it starts with no sites.
/// main.rs saves the choice, as the site form does.
pub fn sites_row(ui: &Ui, id: i32) -> Option<bool> {
    let shown = ui.get_page() == Page::Setup && ui.get_setup_step() == SITES;
    (shown && (DEFAULTS..DEFAULTS + 2).contains(&id)).then_some(id > DEFAULTS)
}

/// Focuses the Network step's overview: its Wi-Fi button where there is one,
/// otherwise Continue.
fn resume(ui: &Ui) {
    let id = if has_action(ui.get_setup_wifi()) {
        ACTION
    } else {
        CONTINUE
    };
    go(ui, Page::Setup, id);
}

/// The one place that decides whether the wizard is shown at the start.
/// `PC_TV_SETUP=0` suppresses it.
pub fn pending(ui: &Ui) -> bool {
    !ui.get_demo()
        && !ui.get_setup_done()
        && std::env::var_os("PC_TV_SETUP").is_none_or(|v| v != "0")
}

pub fn start(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    // English is the second built-in language and the wizard's default.
    i18n::select(window, 1);
    ui.set_setup_step(0);
    go(&ui, Page::Setup, 0);
}

pub fn activate(window: &MenuWindow, id: i32) {
    let ui = window.global::<Ui>();
    let step = ui.get_setup_step();
    if entry::activate(&ui, id) {
        return;
    }
    let target = match id {
        0 | 1 if step == 0 => {
            i18n::select(window, 1 - id);
            return ui.set_focus_id(CONTINUE);
        }
        // The download goes on when the wizard moves on. The preview never runs it.
        ACTION if step == CHROME && !ui.get_demo() => {
            crate::chrome::install(window);
            ui.set_setup_chrome(chrome_now());
            return ui.set_focus_id(CONTINUE);
        }
        ACTION if ui.get_setup_wifi() == 2 => return crate::connectivity::wifi_on(window),
        // The Wi-Fi views do not leave the step, see `wifi`.
        BACK if ui.get_setup_view() != wifi::OVERVIEW => return wifi::back(&ui),
        ACTION | wifi::CONNECT | wifi::ROWS.. if step == NETWORK => {
            return wifi::activate(window, id);
        }
        SET if step == PASSWORD => return set_password(window),
        BACK => Some(previous(step)),
        SKIP => skip(step),
        CONTINUE => next(step),
        _ => return,
    };
    // Nothing typed stays behind once a step is left.
    entry::open(&ui, if target == Some(PASSWORD) { 2 } else { 0 });
    if let Some(step) = target {
        ui.set_setup_step(step);
        ui.set_setup_view(wifi::OVERVIEW);
        ui.set_setup_note("".into());
        ui.set_setup_cable(0);
        ui.set_setup_wifi(0);
        ui.set_setup_internet("".into());
        ui.set_setup_chrome(if step == CHROME { chrome_now() } else { 0 });
        ui.set_setup_password(0);
        let default = i18n::t("password.default").replace("{password}", password::DEFAULT);
        ui.set_setup_default(default.into());
        go(&ui, Page::Setup, CONTINUE);
    } else {
        ui.set_setup_done(true);
        crate::preferences::changed(window);
        go(&ui, Page::Home, 3);
    }
}

/// Up and down go through the step's rows to the buttons, left and right
/// between the buttons. Only OK on a language or sites row chooses it.
pub fn navigate(ui: &Ui, id: i32, dx: i32, dy: i32) -> i32 {
    let step = ui.get_setup_step();
    if step == PASSWORD || ui.get_setup_view() == wifi::PASSWORD {
        let top: &[i32] = if step == PASSWORD {
            &[FIELD, FIELD + 1, SET]
        } else {
            &[FIELD, wifi::CONNECT]
        };
        return entry::navigate(id, dx, dy, top, &[BACK, SKIP, CONTINUE]);
    }
    // The first of the step's rows, how many there are and which is marked.
    let (top, rows, marked) = match step {
        0 => (0, 2, 1 - ui.get_language()),
        SITES => (DEFAULTS, 2, (ui.get_sites().row_count() == 0) as i32),
        NETWORK if ui.get_setup_view() == wifi::LIST => {
            (wifi::ROWS, ui.get_setup_networks().row_count() as i32, 0)
        }
        _ => (0, 0, 0),
    };
    if id == ACTION {
        if dy > 0 { CONTINUE } else { ACTION }
    } else if dy < 0 && has_button(ui) {
        ACTION
    } else if (top..top + rows).contains(&id) {
        if id + dy < top + rows {
            (id + dy).max(top)
        } else {
            CONTINUE
        }
    } else if dy < 0 && rows > 0 {
        // Back up to the row of the language in use, of the chosen sites or
        // of the first network.
        top + marked.clamp(0, 1)
    } else {
        // Back is hidden on the first step.
        (id + dx).clamp(if step == 0 { SKIP } else { BACK }, CONTINUE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skipping_the_network_passes_the_chrome_step() {
        assert_eq!(skip(NETWORK), Some(3));
        assert_eq!((skip(0), skip(2), skip(4)), (Some(1), Some(3), None));
        assert_eq!((next(NETWORK), next(4), previous(0)), (Some(2), None, 0));
    }

    #[test]
    fn network_rows_follow_the_facts() {
        // The Ethernet row, the Wi-Fi row and the internet line, as the facts
        // are added one by one.
        let rows = |link: &Link| (cable_row(link), wifi_row(link), internet_line(link));
        let mut link = Link::default();
        assert_eq!(rows(&link), (0, 1, 3));
        link.port = true;
        link.wifi = Some(false);
        assert_eq!(rows(&link), (3, 2, 3));
        link.plugged = true;
        link.wifi = Some(true);
        assert_eq!(rows(&link), (2, 3, 3));
        // NetworkManager connects an adapter just plugged in to a saved network.
        link.connecting = true;
        assert_eq!(rows(&link), (2, 5, 3));
        link.connecting = false;
        // Connected by cable, a Wi-Fi adapter still offers its button.
        link.wired = true;
        assert_eq!(rows(&link), (1, 3, 2));
        assert!(has_action(wifi_row(&link)));
        link.internet = true;
        link.network = Some("Home".into());
        assert_eq!(rows(&link), (1, 4, 1));
        // Wi-Fi alone reaches the internet too.
        (link.wired, link.plugged) = (false, false);
        assert_eq!(rows(&link), (3, 4, 1));
        assert_eq!([1, 2, 3, 4].map(has_action), [false, true, true, true]);
    }

    #[test]
    fn chrome_line_follows_chrome_the_installer_and_a_download() {
        // Chrome, the installer, a download running.
        assert_eq!(chrome_line(true, true, false), 1);
        assert_eq!(chrome_line(false, true, false), 2);
        assert_eq!(chrome_line(false, true, true), 3);
        assert_eq!(chrome_line(true, false, false), 1);
        assert_eq!(chrome_line(false, false, false), 5);
    }
}
