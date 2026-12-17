//! The first-run wizard: which step follows which, and the glue to the page.
use crate::{MenuWindow, Page, Ui, i18n, navigation::go};
use slint::ComponentHandle;

// Steps, counted from 0: Language, Network, Chrome, Password, Favourite sites.
const STEPS: i32 = 5;
const NETWORK: i32 = 1;
// Focus ids. The language rows are 0 (English) and 1 (Čeština).
pub const BACK: i32 = 2;
const SKIP: i32 = 3;
const CONTINUE: i32 = 4;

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
    let target = match id {
        0 | 1 if step == 0 => {
            i18n::select(window, 1 - id);
            return ui.set_focus_id(CONTINUE);
        }
        BACK => Some(previous(step)),
        SKIP => skip(step),
        CONTINUE => next(step),
        _ => return,
    };
    if let Some(step) = target {
        ui.set_setup_step(step);
        go(&ui, Page::Setup, CONTINUE);
    } else {
        ui.set_setup_done(true);
        crate::preferences::changed(window);
        go(&ui, Page::Home, 3);
    }
}

/// Up and down go through the step's rows to the buttons, left and right
/// between the buttons. Moving onto a language row switches to it.
pub fn navigate(window: &MenuWindow, id: i32, dx: i32, dy: i32) -> i32 {
    let ui = window.global::<Ui>();
    let first = ui.get_setup_step() == 0;
    let rows = if first { 2 } else { 0 };
    let next = if id < rows {
        if id + dy < rows {
            (id + dy).max(0)
        } else {
            CONTINUE
        }
    } else if dy < 0 && first {
        // Back up to the row of the language in use, so nothing changes.
        (1 - ui.get_language()).clamp(0, 1)
    } else {
        // Back is hidden on the first step.
        (id + dx).clamp(if first { SKIP } else { BACK }, CONTINUE)
    };
    if id < rows && next < rows && next != id {
        i18n::select(window, 1 - next);
    }
    next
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
}
