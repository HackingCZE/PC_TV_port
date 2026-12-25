//! The quick panel: what OK does on its places, and the arrows between them.
//! The volume has the focus ids 0 to 2, the items 3 to 6 and Sleep or shut
//! down 7. While one of the last four ids is in focus, the panel shows those
//! instead. So nothing remembers the choice, and any way out of it forgets it.
use crate::navigation::{go, power, ring, settings, sound, start, volume};
use crate::{MenuWindow, Page, Section, Ui};
use slint::ComponentHandle;

const CHOOSE: i32 = 7;
/// Sleep, with Restart and Shut down after it.
const SLEEP: i32 = 8;
const CANCEL: i32 = 11;
/// A click beside the panel.
const BESIDE: i32 = -1;

pub fn activate(window: &MenuWindow, id: i32) {
    let ui = window.global::<Ui>();
    match id {
        0..=2 => sound(window, id),
        3 => settings(window, Section::Sound),
        4 => settings(window, Section::Connection),
        5 => settings(window, Section::Phones),
        6 => start(window),
        CHOOSE => ui.set_focus_id(SLEEP),
        // Home first, so that waking does not lead back here.
        SLEEP..CANCEL => {
            go(&ui, Page::Home, 3);
            power(window, id - SLEEP);
        }
        CANCEL => ui.set_focus_id(CHOOSE),
        BESIDE => go(&ui, Page::Home, 3),
        _ => {}
    }
}

/// Back in the choice of Sleep, Restart and Shut down leads to the panel.
/// Elsewhere it is not answered here and closes the panel.
pub fn back(ui: &Ui) -> bool {
    let choosing = ui.get_focus_id() >= SLEEP;
    if choosing {
        ui.set_focus_id(CHOOSE);
    }
    choosing
}

/// The arrows, with `dx` already mirrored for right to left.
pub fn navigate(window: &MenuWindow, id: i32, dx: i32, dy: i32) -> i32 {
    let ui = window.global::<Ui>();
    if id >= SLEEP {
        return (id + dy).clamp(SLEEP, CANCEL);
    }
    if id < 3 && dx != 0 {
        volume(window, if ui.get_rtl() { -dx } else { dx });
        return 0;
    }
    // The volume is one place, whichever of its three ids a mouse has chosen.
    let rows: &[i32] = if ui.get_tiles() {
        &[1, 2, 2, 1]
    } else {
        &[1; 6]
    };
    match ring((id - 2).max(0), rows, dx, dy, ui.get_wrap()) {
        0 => 0,
        place => place + 2,
    }
}
