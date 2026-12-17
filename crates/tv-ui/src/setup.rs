//! The first-run wizard: which step follows which, and the glue to the page.
use crate::{MenuWindow, Page, Ui, connectivity::Link, i18n, navigation::go};
use slint::ComponentHandle;

// Steps, counted from 0: Language, Network, Chrome, Password, Favourite sites.
const STEPS: i32 = 5;
const NETWORK: i32 = 1;
// Focus ids. The language rows are 0 (English) and 1 (Čeština).
pub const BACK: i32 = 2;
const SKIP: i32 = 3;
const CONTINUE: i32 = 4;
// The Network step's "Choose a Wi-Fi network" (state 5) or "Turn on Wi-Fi" (6).
const ACTION: i32 = 5;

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

/// Which state the Network step shows for the facts, as numbered by the
/// `setup.net.*` texts. 0 stays for "not checked yet".
fn network_state(link: &Link) -> i32 {
    if link.host.is_some() {
        8
    } else if (link.wired || link.network.is_some()) && !link.internet {
        3
    } else if link.wired {
        1
    } else if link.network.is_some() {
        2
    } else if link.plugged {
        4
    } else {
        match link.wifi {
            Some(true) => 5,
            Some(false) => 6,
            // A port without a cable is not a missing adapter.
            None if link.port => 9,
            None => 7,
        }
    }
}

fn has_action(state: i32) -> bool {
    matches!(state, 5 | 6)
}

/// Shows a network check. Focus moves to Continue once the box gets
/// connected, and when the step's button goes away under it.
pub fn show_network(window: &MenuWindow, link: &Link) {
    let ui = window.global::<Ui>();
    if ui.get_page() != Page::Setup || ui.get_setup_step() != NETWORK {
        return;
    }
    let state = network_state(link);
    let text = i18n::t(&format!("setup.net.{state}"))
        .replace("{host}", link.host.as_deref().unwrap_or_default())
        .replace("{name}", link.network.as_deref().unwrap_or_default());
    ui.set_setup_network_text(text.into());
    if state != ui.get_setup_network()
        && (matches!(state, 1 | 2) || ui.get_focus_id() == ACTION && !has_action(state))
    {
        ui.set_focus_id(CONTINUE);
    }
    ui.set_setup_network(state);
}

/// Whether the Wi-Fi screens were opened from the unfinished wizard's
/// Network step. Leaving them then returns there.
pub fn away(ui: &Ui) -> bool {
    !ui.get_setup_done() && ui.get_setup_step() == NETWORK
}

pub fn resume(ui: &Ui) {
    let id = if has_action(ui.get_setup_network()) {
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
    let target = match id {
        0 | 1 if step == 0 => {
            i18n::select(window, 1 - id);
            return ui.set_focus_id(CONTINUE);
        }
        ACTION if ui.get_setup_network() == 5 => {
            ui.set_section(5);
            go(&ui, Page::Settings, 10);
            return crate::connectivity::activate(window, 10);
        }
        ACTION if ui.get_setup_network() == 6 => return crate::connectivity::wifi_on(window),
        BACK => Some(previous(step)),
        SKIP => skip(step),
        CONTINUE => next(step),
        _ => return,
    };
    if let Some(step) = target {
        ui.set_setup_step(step);
        ui.set_setup_network(0);
        go(&ui, Page::Setup, CONTINUE);
    } else {
        ui.set_setup_done(true);
        crate::preferences::changed(window);
        go(&ui, Page::Home, 3);
    }
}

/// Up and down go through the step's rows to the buttons, left and right
/// between the buttons. Only OK on a language row switches the language.
pub fn navigate(ui: &Ui, id: i32, dx: i32, dy: i32) -> i32 {
    let first = ui.get_setup_step() == 0;
    let rows = if first { 2 } else { 0 };
    if id == ACTION {
        if dy > 0 { CONTINUE } else { ACTION }
    } else if dy < 0 && has_action(ui.get_setup_network()) {
        ACTION
    } else if id < rows {
        if id + dy < rows {
            (id + dy).max(0)
        } else {
            CONTINUE
        }
    } else if dy < 0 && first {
        // Back up to the row of the language in use.
        (1 - ui.get_language()).clamp(0, 1)
    } else {
        // Back is hidden on the first step.
        (id + dx).clamp(if first { SKIP } else { BACK }, CONTINUE)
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
    fn network_state_follows_the_facts() {
        // Cable connected, cable plugged in, Wi-Fi radio, Wi-Fi network, internet.
        let link = |wired, plugged, wifi, network: Option<&str>, internet| Link {
            host: None,
            wired,
            plugged,
            port: false,
            wifi,
            network: network.map(Into::into),
            internet,
        };
        let cases = [
            (link(true, true, Some(true), None, true), 1),
            (link(false, false, Some(true), Some("Home"), true), 2),
            (link(false, false, Some(true), Some("Home"), false), 3),
            (link(true, true, None, None, false), 3),
            (link(false, true, Some(false), None, false), 4),
            (link(false, false, Some(true), None, false), 5),
            (link(false, false, Some(false), None, false), 6),
            (link(false, false, None, None, false), 7),
            (
                Link {
                    port: true,
                    ..link(false, false, None, None, false)
                },
                9,
            ),
        ];
        for (link, state) in cases {
            assert_eq!(network_state(&link), state);
        }
        let host = Link {
            host: Some("Wi-Fi".into()),
            ..link(true, true, Some(true), None, true)
        };
        assert_eq!(network_state(&host), 8);
    }
}
