//! The Network step's Wi-Fi views, shown on the wizard's page in place of the
//! overview with the Ethernet and Wi-Fi rows: the networks found and a search
//! for them. `Ui.setup-view` says which is shown and `Ui.setup-note` what
//! went wrong.
use super::{ACTION, BACK, entry};
use crate::{MenuWindow, RadioItem, Ui, i18n::t};
use slint::{ComponentHandle, Model, ModelRc};
use std::sync::atomic::{AtomicBool, Ordering};

pub const OVERVIEW: i32 = 0;
pub const SEARCHING: i32 = 1;
pub const LIST: i32 = 2;
// The focus ids of the list's rows. Its button, Search again where nothing
// was found, is `ACTION`.
pub const ROWS: i32 = 60;

// A search runs on a thread of its own. Searching again meanwhile waits for it.
static SCANNING: AtomicBool = AtomicBool::new(false);

/// OK on the Wi-Fi button or on Search again.
pub fn activate(window: &MenuWindow, id: i32) {
    let ui = window.global::<Ui>();
    match (ui.get_setup_view(), id) {
        (OVERVIEW, ACTION) if super::has_action(ui.get_setup_wifi()) => search(window),
        (LIST, ACTION) => search(window),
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

fn found(ui: &Ui, networks: Vec<RadioItem>) {
    match ui.get_setup_view() {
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

/// Back: from the list to the overview.
pub fn back(ui: &Ui) {
    if matches!(ui.get_setup_view(), SEARCHING | LIST) {
        overview(ui, "");
    }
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
        _ if !matches!(view, SEARCHING | LIST) => None,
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
    fn a_missing_or_switched_off_adapter_ends_the_list() {
        assert_eq!(interrupted(LIST, 1), Some("setup.wifi.adapter"));
        assert_eq!(interrupted(SEARCHING, 2), Some("setup.wifi.off"));
        assert_eq!(
            (interrupted(LIST, 3), interrupted(OVERVIEW, 1)),
            (None, None)
        );
    }
}
