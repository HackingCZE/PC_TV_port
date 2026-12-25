//! The first-run wizard: which step follows which, and the glue to the page.
use crate::entry::{self, FIELD};
use crate::{MenuWindow, Page, Ui, connectivity::Link, i18n, navigation::go, password};
use slint::{ComponentHandle, Model};
use std::{path::Path, sync::atomic::Ordering};

pub mod wifi;
mod zone;

// The steps' numbers in `Ui.setup-step`, 0 for Language, and the order they
// are shown in, which setup.slint repeats.
const ORDER: [i32; 7] = [0, ZONE, NETWORK, CHROME, PASSWORD, SITES, LAYOUT];
const NETWORK: i32 = 1;
const CHROME: i32 = 2;
const PASSWORD: i32 = 3;
const SITES: i32 = 4;
const ZONE: i32 = 5;
const LAYOUT: i32 = 6;
// Language rows 0 and 1 are English and Czech. Further rows skip the buttons 2–4.
pub const BACK: i32 = 2;
const SKIP: i32 = 3;
pub const CONTINUE: i32 = 4;
// The step's own button above the others: the Network step's Wi-Fi button,
// see `wifi_row`, or the Chrome step's download button.
const ACTION: i32 = 5;
// The Favourite sites step's rows: the default sites, then none. The
// Password step's rows have the same ids: the default password, then an own one.
// So have the two looks of Settings, side by side: tiles, then the menu at the side.
const DEFAULTS: i32 = 6;
const OWN_ROW: i32 = DEFAULTS + 1;
// The Password step's views in `Ui.setup-view`: the choice, and the fields
// for an own password (see `entry`), numbered as the Wi-Fi password's view.
const CHOICE: i32 = wifi::OVERVIEW;
const OWN: i32 = wifi::PASSWORD;

/// What OK does on the Password step where it differs from the other steps,
/// see `own`.
#[derive(Debug, PartialEq)]
enum Own {
    /// Shows the choice, Continue focused, or the fields for an own password.
    Show(i32),
    /// Sets the password typed, see `set_password`.
    Set,
    Wait,
}

/// OK on `id` in the Password step's `view`, with the change in `state` as
/// `Ui.setup-password`. Continue in the fields sets the password, waits
/// while it is being changed and moves on once it has been, as it does by
/// itself after a second. Back returns to the choice, except meanwhile.
fn own(view: i32, id: i32, state: i32) -> Option<Own> {
    match (view, id) {
        (CHOICE, DEFAULTS) => Some(Own::Show(CHOICE)),
        (CHOICE, OWN_ROW) => Some(Own::Show(OWN)),
        (OWN, BACK) if state == 1 || state == 2 => Some(Own::Wait),
        (OWN, BACK) => Some(Own::Show(CHOICE)),
        (OWN, CONTINUE) if state == 1 => Some(Own::Wait),
        (OWN, CONTINUE) if state != 2 => Some(Own::Set),
        _ => None,
    }
}

/// The step after `step`, or `None` once the last one is done.
fn next(step: i32) -> Option<i32> {
    let mut later = ORDER.into_iter().skip_while(|&other| other != step);
    later.nth(1)
}

/// The step before `step`. The first one stays.
fn previous(step: i32) -> i32 {
    let earlier = ORDER.into_iter().take_while(|&other| other != step);
    earlier.last().unwrap_or(ORDER[0])
}

/// Where Skip leads. Without a network there is nothing to download, so
/// skipping the Network step passes the Chrome step as well.
fn skip(step: i32) -> Option<i32> {
    next(if step == NETWORK { CHROME } else { step })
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
        _ if ui.get_setup_step() == ZONE => false,
        wifi::OVERVIEW => has_action(ui.get_setup_wifi()) || matches!(ui.get_setup_chrome(), 2 | 4),
        // Search again, where no network was found.
        view => view == wifi::LIST && ui.get_setup_networks().row_count() == 0,
    }
}

/// Shows one of the Password step's views, nothing typed and nothing said.
fn show_own(ui: &Ui, view: i32) {
    entry::open(ui, if view == OWN { 2 } else { 0 });
    ui.set_setup_view(view);
    ui.set_setup_password(0);
    ui.set_focus_id(if view == OWN { FIELD } else { CONTINUE });
}

/// Changes the password from the default to the one typed, see
/// `password::submit`, and empties the fields. The first one is selected
/// for another try, also for a refusal that comes after a while.
fn set_password(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    let [new, again, _] = entry::take(&ui);
    password::submit(window, password::DEFAULT.into(), new, again);
    ui.set_field(FIELD);
    ui.set_focus_id(FIELD);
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
    // The wizard keeps the language PC TV started in, the system's from the
    // installer, and saves one only when it is chosen. The design preview
    // shows English, the second built-in language.
    if ui.get_demo() {
        i18n::select(window, 1);
    }
    ui.set_setup_step(0);
    // The focus starts on that language.
    go(&ui, Page::Setup, language_row(ui.get_language()));
}

/// The focus id of a language. English is row 0 and Czech row 1, and ids 2 to
/// 4 are the buttons.
fn language_row(language: i32) -> i32 {
    if language < 2 {
        1 - language
    } else {
        language + 3
    }
}

pub fn activate(window: &MenuWindow, id: i32) {
    let ui = window.global::<Ui>();
    let step = ui.get_setup_step();
    if entry::activate(&ui, id) || (id == CONTINUE && ui.get_setup_busy()) {
        return;
    }
    if step == PASSWORD {
        match own(ui.get_setup_view(), id, ui.get_setup_password()) {
            Some(Own::Show(view)) => return show_own(&ui, view),
            Some(Own::Set) => return set_password(window),
            Some(Own::Wait) => return,
            None => {}
        }
    }
    if step == ZONE && zone::activate(window, id) {
        return;
    }
    let target = match id {
        0 | 1 | 5.. if step == 0 => {
            let language = if id < 2 { 1 - id } else { id - 3 };
            i18n::select(window, language);
            return ui.set_focus_id(CONTINUE);
        }
        // The download goes on when the wizard moves on. The preview never runs it.
        ACTION if step == CHROME && !ui.get_demo() => {
            crate::chrome::install(window);
            ui.set_setup_chrome(chrome_now());
            return ui.set_focus_id(CONTINUE);
        }
        // Saved with the rest once the wizard is done.
        DEFAULTS | OWN_ROW if step == LAYOUT => {
            ui.set_tiles(id == DEFAULTS);
            return ui.set_focus_id(CONTINUE);
        }
        ACTION if ui.get_setup_wifi() == 2 => return crate::connectivity::wifi_on(window),
        // The Wi-Fi views do not leave the step, see `wifi`.
        BACK if ui.get_setup_view() != wifi::OVERVIEW => return wifi::back(&ui),
        ACTION | wifi::CONNECT | wifi::ROWS.. if step == NETWORK => {
            return wifi::activate(window, id);
        }
        BACK => Some(previous(step)),
        SKIP => skip(step),
        CONTINUE => next(step),
        _ => return,
    };
    // Nothing typed stays behind once a step is left.
    entry::open(&ui, 0);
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
/// between the buttons. Only OK on a language or sites row chooses it. The two
/// looks of Settings are side by side, with the buttons below both.
pub fn navigate(ui: &Ui, id: i32, dx: i32, dy: i32) -> i32 {
    let step = ui.get_setup_step();
    if ui.get_setup_view() == wifi::PASSWORD {
        let top: &[i32] = if step == PASSWORD {
            &[FIELD, FIELD + 1]
        } else {
            &[FIELD, wifi::CONNECT]
        };
        return entry::navigate(id, dx, dy, top, &[BACK, SKIP, CONTINUE]);
    }
    if step == 0 {
        if (BACK..=CONTINUE).contains(&id) {
            if dy < 0 {
                return language_row(ui.get_language());
            }
            return (id + dx).clamp(SKIP, CONTINUE);
        }
        let row = if id < 2 { id } else { id - 3 };
        let next = (row + dy).max(0);
        return if next >= ui.get_languages().row_count() as i32 || dx != 0 {
            CONTINUE
        } else if next < 2 {
            next
        } else {
            next + 3
        };
    }
    // The zones are many, so left and right leave their list, as Language's.
    if step == ZONE && id >= wifi::ROWS && dx != 0 {
        return CONTINUE;
    }
    if step == LAYOUT && id >= DEFAULTS {
        return if dy > 0 {
            CONTINUE
        } else {
            (id + dx).clamp(DEFAULTS, OWN_ROW)
        };
    }
    // The first of the step's rows, how many there are and which is marked.
    let (top, rows, marked) = match step {
        SITES => (DEFAULTS, 2, (ui.get_sites().row_count() == 0) as i32),
        // Continue already keeps the default, so Up offers the other choice.
        PASSWORD => (DEFAULTS, 2, 1),
        LAYOUT => (DEFAULTS, 2, !ui.get_tiles() as i32),
        ZONE => zone::rows(ui),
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
        // Return to the chosen sites, look or zone, an own password or the first network.
        top + marked
    } else {
        (id + dx).clamp(BACK, CONTINUE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skipping_the_network_passes_the_chrome_step() {
        assert_eq!(skip(NETWORK), Some(PASSWORD));
        assert_eq!((skip(0), skip(2), skip(6)), (Some(ZONE), Some(3), None));
        assert_eq!((next(NETWORK), next(6), previous(0)), (Some(2), None, 0));
    }

    #[test]
    fn the_time_zone_comes_between_the_language_and_the_network() {
        assert_eq!((next(0), next(ZONE)), (Some(ZONE), Some(NETWORK)));
        assert_eq!((previous(NETWORK), previous(ZONE)), (ZONE, 0));
        // Every step is reached once, and Back returns the same way.
        for pair in ORDER.windows(2) {
            assert_eq!((next(pair[0]), previous(pair[1])), (Some(pair[1]), pair[0]));
        }
    }

    #[test]
    fn the_password_step_offers_the_fields_after_the_choice() {
        assert_eq!(own(CHOICE, OWN_ROW, 0), Some(Own::Show(OWN)));
        assert_eq!(own(CHOICE, DEFAULTS, 0), Some(Own::Show(CHOICE)));
        // Continue and Back of the choice are those of every step.
        assert_eq!(
            (own(CHOICE, CONTINUE, 0), own(CHOICE, BACK, 3)),
            (None, None)
        );
        // Continue sets the password, again after a refusal, and moves on
        // once it has been changed. Back returns to the choice.
        assert_eq!(
            (own(OWN, CONTINUE, 0), own(OWN, CONTINUE, 3)),
            (Some(Own::Set), Some(Own::Set))
        );
        assert_eq!((own(OWN, CONTINUE, 2), own(OWN, SKIP, 0)), (None, None));
        assert_eq!(own(OWN, BACK, 3), Some(Own::Show(CHOICE)));
        // Neither while the password is being changed.
        assert_eq!(
            (own(OWN, CONTINUE, 1), own(OWN, BACK, 1)),
            (Some(Own::Wait), Some(Own::Wait))
        );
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
