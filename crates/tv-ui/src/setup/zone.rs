//! The Time zone step's views, shown on the wizard's page: the zone in use
//! with two ways to another one, the list of regions and then their cities,
//! and a search with the zones it found. `Ui.setup-view` says which is shown.
//! The list itself and the change are those of Settings, see `timezone`.
use super::{BACK, CONTINUE, DEFAULTS, FIELD, OWN_ROW, entry, wifi};
use crate::{MenuWindow, Ui, i18n::t, timezone};
use slint::{ComponentHandle, Model};

// Numbered as the Wi-Fi views where they look the same: a list, a field.
const OVERVIEW: i32 = wifi::OVERVIEW;
const LIST: i32 = wifi::LIST;
const SEARCH: i32 = wifi::PASSWORD;
const FOUND: i32 = 4;
// The overview's rows.
const PICK: i32 = DEFAULTS;
const FIND: i32 = OWN_ROW;
// The first row of both lists, and the button right of the search field.
const ROWS: i32 = wifi::ROWS;
const GO: i32 = wifi::CONNECT;

/// OK on `id`, or Back. Returns false where the step has nothing of its own
/// for it, as for Continue and for Back on the overview.
pub fn activate(window: &MenuWindow, id: i32) -> bool {
    let ui = window.global::<Ui>();
    match (ui.get_setup_view(), id) {
        (OVERVIEW, PICK) => regions(&ui),
        (OVERVIEW, FIND) | (FOUND, BACK) => search(&ui),
        (LIST, BACK) if !ui.get_zone_region().is_empty() => regions(&ui),
        (LIST, BACK) => show(&ui, OVERVIEW, PICK),
        (SEARCH, BACK) => show(&ui, OVERVIEW, FIND),
        (SEARCH, GO) => {
            let text = ui.get_masks().row_data(0).unwrap_or_default();
            if timezone::find(&ui, &text) {
                show(&ui, FOUND, ROWS + timezone::chosen(&ui));
            } else {
                // The text stays, to be corrected.
                ui.set_setup_note(t("setup.zone.none").into());
                ui.set_focus_id(FIELD);
            }
        }
        (view @ (LIST | FOUND), ROWS..) => {
            let Some(name) = timezone::name(&ui, id - ROWS) else {
                return true;
            };
            if view == LIST && ui.get_zone_region().is_empty() {
                timezone::list(&ui, &name);
                show(&ui, LIST, ROWS + timezone::chosen(&ui));
            } else {
                show(&ui, OVERVIEW, CONTINUE);
                timezone::set(window, name);
            }
        }
        _ => return false,
    }
    true
}

/// Shows a view with nothing typed and nothing said.
fn show(ui: &Ui, view: i32, id: i32) {
    entry::open(ui, 0);
    ui.set_setup_note("".into());
    ui.set_setup_view(view);
    ui.set_focus_id(id);
}

fn regions(ui: &Ui) {
    timezone::list(ui, "");
    show(ui, LIST, ROWS + timezone::chosen(ui));
}

fn search(ui: &Ui) {
    show(ui, SEARCH, FIELD);
    entry::open_search(ui);
}

/// The view's rows for `navigate`: the first one, how many there are and the
/// one that Up from the buttons leads to.
pub fn rows(ui: &Ui) -> (i32, i32, i32) {
    match ui.get_setup_view() {
        OVERVIEW => (PICK, 2, 1),
        LIST | FOUND => {
            let count = ui.get_zone_rows().row_count() as i32;
            (ROWS, count, timezone::chosen(ui))
        }
        _ => (0, 0, 0),
    }
}
