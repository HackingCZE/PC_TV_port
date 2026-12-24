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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::{self, NETWORK, ZONE};
    use slint::{SharedString, platform::Key};

    /// The preview on the Time zone step, one after Language.
    fn step() -> MenuWindow {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(true).unwrap();
        setup::start(&menu);
        setup::activate(&menu, CONTINUE);
        menu
    }

    fn press(ui: &Ui, keys: &[Key]) {
        for key in keys {
            ui.invoke_key(SharedString::from(char::from(*key)));
        }
    }

    fn write(ui: &Ui, text: &str) {
        for c in text.chars() {
            ui.invoke_key(c.to_string().into());
        }
    }

    fn focused(ui: &Ui) -> Option<String> {
        timezone::name(ui, ui.get_focus_id() - ROWS)
    }

    #[test]
    fn a_city_is_picked_from_its_region() {
        let menu = step();
        let ui = menu.global::<Ui>();
        let place = || (ui.get_setup_step(), ui.get_setup_view(), ui.get_focus_id());
        // Continue keeps the zone in use.
        assert_eq!(place(), (ZONE, OVERVIEW, CONTINUE));
        assert_eq!(ui.get_zone(), "Europe/Prague");
        press(&ui, &[Key::UpArrow, Key::UpArrow, Key::Return]);
        // Both lists start on the zone in use.
        assert_eq!(focused(&ui).as_deref(), Some("Europe"));
        press(&ui, &[Key::Return]);
        assert_eq!(focused(&ui).as_deref(), Some("Europe/Prague"));
        // Back leaves one level at a time, then the step.
        press(&ui, &[Key::Escape]);
        assert_eq!(focused(&ui).as_deref(), Some("Europe"));
        press(&ui, &[Key::Escape]);
        assert_eq!(place(), (ZONE, OVERVIEW, PICK));
        // Moving changes nothing, OK does.
        press(&ui, &[Key::Return, Key::Return, Key::UpArrow]);
        let city = focused(&ui).unwrap();
        assert!(city.starts_with("Europe/") && city != "Europe/Prague");
        assert_eq!(ui.get_zone(), "Europe/Prague");
        press(&ui, &[Key::Return]);
        assert_eq!(ui.get_zone(), city.as_str());
        assert_eq!(place(), (ZONE, OVERVIEW, CONTINUE));
        press(&ui, &[Key::Escape]);
        assert_eq!(ui.get_setup_step(), 0);
    }

    #[test]
    fn a_city_is_found_by_its_name() {
        let menu = step();
        let ui = menu.global::<Ui>();
        let text = || ui.get_masks().row_data(0).unwrap();
        ui.invoke_activate(FIND);
        // What finds nothing stays to be corrected, readable.
        write(&ui, "praha");
        press(&ui, &[Key::RightArrow, Key::Return]);
        assert_eq!(ui.get_setup_note(), t("setup.zone.none"));
        assert_eq!((ui.get_setup_view(), ui.get_focus_id()), (SEARCH, FIELD));
        press(&ui, &[Key::Backspace]);
        assert_eq!(text(), "prah");
        // Back forgets it.
        press(&ui, &[Key::Escape, Key::Return]);
        assert_eq!((text(), ui.get_setup_note()), ("".into(), "".into()));
        write(&ui, "new york");
        press(&ui, &[Key::RightArrow, Key::Return]);
        assert_eq!(ui.get_setup_view(), FOUND);
        // Right leaves the list, however long, and Up returns to it.
        press(&ui, &[Key::RightArrow]);
        assert_eq!(ui.get_focus_id(), CONTINUE);
        press(&ui, &[Key::UpArrow, Key::Return]);
        assert_eq!(ui.get_zone(), "America/New_York");
        // An own password's field shows bullets again.
        entry::open(&ui, 1);
        write(&ui, "a");
        assert_eq!(text(), "•");
        entry::open(&ui, 0);
        press(&ui, &[Key::Return]);
        assert_eq!(ui.get_setup_step(), NETWORK);
    }
}
