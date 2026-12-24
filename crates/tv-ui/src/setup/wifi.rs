//! The Network step's Wi-Fi views, shown on the wizard's page in place of the
//! overview with the Ethernet and Wi-Fi rows: the networks found and a search
//! for them, the password of a secured network and the wait while it
//! connects. `Ui.setup-view` says which is shown and `Ui.setup-note` what
//! went wrong.
use super::{ACTION, BACK, CONTINUE, FIELD, NETWORK, entry};
use crate::{MenuWindow, RadioItem, Ui, connectivity::Failure, i18n::t};
use slint::{ComponentHandle, Model, ModelRc};
use std::sync::atomic::{AtomicBool, Ordering};

pub const OVERVIEW: i32 = 0;
pub const SEARCHING: i32 = 1;
pub const LIST: i32 = 2;
pub const PASSWORD: i32 = 3;
pub const CONNECTING: i32 = 4;
// The focus ids of the list's rows. Its button, Search again where nothing
// was found, is `ACTION`.
pub const ROWS: i32 = 60;
// Connect, right of the password's field.
pub const CONNECT: i32 = 12;

// A search runs on a thread of its own. Searching again meanwhile waits for it.
static SCANNING: AtomicBool = AtomicBool::new(false);
// So does a connection, for 40 seconds at most. No other one starts until it
// has ended, which matters only where the step was left and opened again.
static JOINING: AtomicBool = AtomicBool::new(false);

/// OK on the Wi-Fi button, Search again, a network or Connect.
pub fn activate(window: &MenuWindow, id: i32) {
    let ui = window.global::<Ui>();
    let free = !JOINING.load(Ordering::Relaxed);
    match (ui.get_setup_view(), id) {
        (OVERVIEW, ACTION) if super::has_action(ui.get_setup_wifi()) => search(window),
        (LIST, ACTION) => search(window),
        (LIST, ROWS..) if free => pick(window, id - ROWS),
        (PASSWORD, CONNECT) if free => {
            let [password, ..] = entry::take(&ui);
            entry::open(&ui, 0);
            join(window, password);
        }
        _ => {}
    }
}

/// Shows the list once a search for networks has ended. The preview lists
/// the networks its Settings page shows instead.
fn search(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    ui.set_setup_view(SEARCHING);
    ui.set_setup_note("".into());
    ui.set_setup_networks(ModelRc::default());
    ui.set_focus_id(BACK);
    if ui.get_demo() {
        return found(&ui, sample());
    }
    if SCANNING.swap(true, Ordering::Relaxed) {
        return;
    }
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let networks = crate::connectivity::scan();
        SCANNING.store(false, Ordering::Relaxed);
        let _ = weak.upgrade_in_event_loop(move |window| found(&window.global::<Ui>(), networks));
    });
}

/// A search has ended, unless the step was left. Another step's views have
/// the same numbers.
fn found(ui: &Ui, networks: Vec<RadioItem>) {
    match ui.get_setup_view() {
        _ if ui.get_setup_step() != NETWORK => return,
        SEARCHING => {
            ui.set_setup_view(LIST);
            // `refocus` moves on to the first network, if there is one.
            ui.set_focus_id(ACTION);
        }
        LIST => {}
        _ => return,
    }
    listed(ui, &networks);
}

fn listed(ui: &Ui, networks: &[RadioItem]) {
    let id = ui.get_focus_id();
    let old = ui
        .get_setup_networks()
        .row_data((id - ROWS).max(0) as usize);
    ui.set_focus_id(refocus(id, old.as_ref().map(|n| n.name.as_str()), networks));
    ui.set_setup_networks(ModelRc::from(networks));
}

/// Where the focus goes from `id` once the list shows `networks`: from a row
/// to the row of the same network, `old`, or to the first row once it is
/// gone, and to Search again when nothing is listed.
fn refocus(id: i32, old: Option<&str>, networks: &[RadioItem]) -> i32 {
    if id != ACTION && id < ROWS {
        return id;
    }
    let row = old.and_then(|old| networks.iter().position(|n| n.name == old));
    if networks.is_empty() {
        ACTION
    } else {
        ROWS + row.unwrap_or(0) as i32
    }
}

/// The network in use leads back to the overview, a secured one asks for
/// its password and an open one connects.
fn pick(window: &MenuWindow, row: i32) {
    let ui = window.global::<Ui>();
    let Some(network) = ui.get_setup_networks().row_data(row as usize) else {
        return;
    };
    if network.connected {
        return overview(&ui, "");
    }
    ui.set_setup_network(network.name);
    if network.security.is_empty() {
        join(window, String::new());
    } else {
        password(&ui, "");
    }
}

/// Connects to `Ui.setup-network` on a thread, `password` empty for an open
/// network, while the wait is shown. The preview always connects.
fn join(window: &MenuWindow, password: String) {
    let ui = window.global::<Ui>();
    let from = ui.get_setup_view();
    ui.set_setup_view(CONNECTING);
    ui.set_setup_note("".into());
    ui.set_focus_id(CONTINUE);
    if ui.get_demo() {
        return joined(&ui, from, Ok(()));
    }
    JOINING.store(true, Ordering::Relaxed);
    let name = ui.get_setup_network().to_string();
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let result = crate::connectivity::join(&name, &password);
        JOINING.store(false, Ordering::Relaxed);
        let _ =
            weak.upgrade_in_event_loop(move |window| joined(&window.global::<Ui>(), from, result));
    });
}

/// A connection started from the view `from` has ended, unless the wait was
/// left. Connected, the overview shows it until the next check.
fn joined(ui: &Ui, from: i32, result: Result<(), Failure>) {
    if ui.get_setup_step() != NETWORK || ui.get_setup_view() != CONNECTING {
        return;
    }
    let name = ui.get_setup_network();
    let (view, note) = outcome(&result, from);
    let note = note.map_or_else(String::new, |note| t(note).replace("{name}", &name));
    match view {
        PASSWORD => password(ui, &note),
        LIST => list(ui, &note),
        _ => {
            overview(ui, "");
            ui.set_setup_wifi(4);
            ui.set_setup_wifi_text(t("setup.net.wifi.4").replace("{name}", &name).into());
            if !ui.get_demo() {
                ui.set_setup_internet("".into());
                ui.invoke_check_network();
            }
            ui.set_focus_id(CONTINUE);
        }
    }
}

/// The view a connection started from the view `from` leads to, and what it
/// says there: the password or the list to try again, the list when the
/// network is gone, or the overview once connected.
fn outcome(result: &Result<(), Failure>, from: i32) -> (i32, Option<&'static str>) {
    match result {
        Ok(()) => (OVERVIEW, None),
        Err(Failure::Gone) => (LIST, Some("setup.wifi.gone")),
        Err(Failure::Password) => (from, Some("setup.wifi.wrong")),
        Err(Failure::Timeout) => (from, Some("setup.wifi.timeout")),
        Err(Failure::Other) => (from, Some("setup.wifi.failed")),
    }
}

/// Back: from the password to the list, from the list to the overview. The
/// wait for a connection ends by itself, see `connectivity::join`.
pub fn back(ui: &Ui) {
    match ui.get_setup_view() {
        SEARCHING | LIST => overview(ui, ""),
        PASSWORD => {
            entry::open(ui, 0);
            list(ui, "");
        }
        _ => {}
    }
}

/// The password's view, its field empty.
fn password(ui: &Ui, note: &str) {
    ui.set_setup_view(PASSWORD);
    ui.set_setup_note(note.into());
    entry::open(ui, 1);
    ui.set_focus_id(FIELD);
}

/// The list again, focused on the network chosen.
fn list(ui: &Ui, note: &str) {
    ui.set_setup_view(LIST);
    ui.set_setup_note(note.into());
    let networks: Vec<RadioItem> = ui.get_setup_networks().iter().collect();
    ui.set_focus_id(refocus(ROWS, Some(&ui.get_setup_network()), &networks));
}

fn overview(ui: &Ui, note: &str) {
    entry::open(ui, 0);
    ui.set_setup_view(OVERVIEW);
    ui.set_setup_note(note.into());
    super::resume(ui);
}

/// The Network step's check, every two seconds, with the Wi-Fi row `wifi`
/// numbered as in `setup::wifi_row` and the networks the adapter sees. An
/// adapter pulled out or switched off returns to the overview, which says so,
/// and the list follows the networks.
pub fn checked(ui: &Ui, wifi: i32, networks: &[RadioItem]) {
    let view = ui.get_setup_view();
    if let Some(note) = interrupted(view, wifi) {
        return overview(ui, t(note));
    }
    if view == OVERVIEW && wifi >= 3 {
        // The adapter the note is about is back.
        ui.set_setup_note("".into());
    } else if view == LIST {
        listed(ui, networks);
    }
}

/// What the view `view` says on its way back to the overview when the Wi-Fi
/// row has become `wifi`.
fn interrupted(view: i32, wifi: i32) -> Option<&'static str> {
    match wifi {
        _ if !matches!(view, SEARCHING | LIST | PASSWORD) => None,
        1 => Some("setup.wifi.adapter"),
        2 => Some("setup.wifi.off"),
        _ => None,
    }
}

/// The networks the preview's Settings page shows.
fn sample() -> Vec<RadioItem> {
    [
        ("demo.home", "signal"),
        ("demo.wifi", "saved"),
        ("demo.neighbor", "password"),
    ]
    .iter()
    .enumerate()
    .map(|(i, (name, detail))| RadioItem {
        name: t(name).into(),
        detail: t(detail).into(),
        connected: i == 0,
        security: "WPA2".into(),
        ..Default::default()
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_focus_follows_a_network_through_a_new_list() {
        let two = ["Home", "Cafe"].map(|name| RadioItem {
            name: name.into(),
            ..Default::default()
        });
        assert_eq!(refocus(ROWS, Some("Cafe"), &two), ROWS + 1);
        assert_eq!(refocus(ROWS + 1, Some("Gone"), &two), ROWS);
        // Off the rows the focus stays, except on Search again, which goes.
        assert_eq!(
            (refocus(BACK, None, &two), refocus(ACTION, None, &two)),
            (BACK, ROWS)
        );
        assert_eq!(refocus(ROWS, Some("Home"), &[]), ACTION);
    }

    #[test]
    fn what_ends_after_the_step_was_left_changes_no_other_step() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(true).unwrap();
        let ui = menu.global::<Ui>();
        // The Time zone step's lists have the numbers of a list and a wait.
        ui.set_setup_step(crate::setup::ZONE);
        ui.set_focus_id(ROWS + 7);
        let place = || (ui.get_setup_view(), ui.get_focus_id());
        ui.set_setup_view(LIST);
        found(&ui, Vec::new());
        assert_eq!(place(), (LIST, ROWS + 7));
        ui.set_setup_view(CONNECTING);
        joined(&ui, PASSWORD, Err(Failure::Password));
        assert_eq!(place(), (CONNECTING, ROWS + 7));
    }

    #[test]
    fn a_missing_or_switched_off_adapter_ends_the_list() {
        assert_eq!(interrupted(LIST, 1), Some("setup.wifi.adapter"));
        assert_eq!(interrupted(SEARCHING, 2), Some("setup.wifi.off"));
        assert_eq!(interrupted(PASSWORD, 1), Some("setup.wifi.adapter"));
        assert_eq!(
            (interrupted(LIST, 3), interrupted(OVERVIEW, 1)),
            (None, None)
        );
        // A connection that has begun ends by itself, with its own outcome.
        assert_eq!(interrupted(CONNECTING, 1), None);
    }

    #[test]
    fn a_failed_connection_says_why_where_it_can_be_tried_again() {
        assert_eq!(outcome(&Ok(()), PASSWORD), (OVERVIEW, None));
        let failed = |failure, from| outcome(&Err(failure), from);
        assert_eq!(
            failed(Failure::Password, PASSWORD),
            (PASSWORD, Some("setup.wifi.wrong"))
        );
        assert_eq!(
            failed(Failure::Gone, PASSWORD),
            (LIST, Some("setup.wifi.gone"))
        );
        assert_eq!(
            failed(Failure::Timeout, LIST),
            (LIST, Some("setup.wifi.timeout"))
        );
        assert_eq!(
            failed(Failure::Other, PASSWORD),
            (PASSWORD, Some("setup.wifi.failed"))
        );
    }
}
