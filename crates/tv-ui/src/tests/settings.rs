//! Settings as a whole: every section can be reached and left with the arrows,
//! and what moved from one section to another still does its job there.
use super::*;
use std::collections::BTreeSet;

/// The preview, which saves nothing, or the real menu with sample devices, both
/// without a window, so that no section reads the hardware.
fn sample(demo: bool, developer: bool) -> MenuWindow {
    let menu = dashboard(demo).unwrap();
    let ui = menu.global::<Ui>();
    ui.set_developer(developer);
    if !demo {
        let phones = vec![slint::SharedString::from("Phone"); 3];
        ui.set_phones(ModelRc::from(phones.as_slice()));
    }
    let tasks = vec![Task::default(); 6];
    let device = menu.global::<Device>();
    device.set_tasks(ModelRc::from(tasks.as_slice()));
    menu
}

fn key(menu: &MenuWindow, key: Key) -> i32 {
    navigation::key(menu, slint::SharedString::from(key).as_str());
    menu.global::<Ui>().get_focus_id()
}

/// Every section in the order of the list, with Developer unlocked.
fn sections(ui: &Ui) -> Vec<Section> {
    ui.get_sections().iter().map(|item| item.section).collect()
}

/// The focus ids of the controls that settings.slint draws in a section.
/// Display is left out, as its lists follow the screen in focus.
fn controls(menu: &MenuWindow, section: Section) -> Option<Vec<i32>> {
    let ui = menu.global::<Ui>();
    let demo = ui.get_demo();
    let count = |rows: usize| rows as i32;
    Some(match section {
        Section::Network if demo => (10..=13).collect(),
        // Wi-Fi, Ethernet, Scan again, Turn off, Test network, two networks.
        Section::Network => vec![10, 12, 13, 14, 15, 16, 17],
        Section::Bluetooth if demo => vec![13, 14],
        Section::Bluetooth => vec![13, 14, 16, 17],
        Section::Display => return None,
        Section::Sound => (10..13 + count(ui.get_sounds().row_count()))
            .chain([crate::sound::CLICKS, crate::sound::INTRO])
            .collect(),
        // The delays, the time of one's own and Sleep, Restart, Shut down.
        Section::Power => (10..=23).collect(),
        Section::Appearance => (10..=21).collect(),
        Section::Language => (10..=crate::timezone::row(&ui)).collect(),
        Section::Phones if demo => (10..=16).collect(),
        Section::Phones => (10..=10 + count(ui.get_phones().row_count())).collect(),
        Section::Security if ui.get_developer() => vec![10, 11, 12],
        Section::Security => vec![10, 11],
        Section::Apps => (10..=15).collect(),
        Section::Device => (10..=17).collect(),
        Section::Updates if ui.get_developer() && !demo => (10..=13).collect(),
        Section::Updates => (10..=12).collect(),
        Section::Developer => vec![10, 11],
    })
}

#[test]
fn arrows_reach_every_control_and_always_lead_back_to_the_list() {
    i_slint_backend_testing::init_no_event_loop();
    for (demo, developer) in [(true, false), (false, false), (false, true)] {
        let menu = sample(demo, developer);
        let ui = menu.global::<Ui>();
        let net = menu.global::<Net>();
        for section in sections(&ui) {
            if section == Section::Developer && !developer {
                continue;
            }
            navigation::settings(&menu, section);
            if !demo {
                let found = vec![RadioItem::default(); 2];
                net.set_devices(ModelRc::from(found.as_slice()));
                net.set_available(true);
                net.set_host(false);
            }
            let list = navigation::row(&ui, section);
            let first = ui.get_focus_id();
            let mut reached = BTreeSet::from([first]);
            let mut left = vec![first];
            while let Some(id) = left.pop() {
                for arrow in [
                    Key::UpArrow,
                    Key::DownArrow,
                    Key::LeftArrow,
                    Key::RightArrow,
                ] {
                    ui.set_focus_id(id);
                    let next = key(&menu, arrow);
                    assert_eq!(ui.get_section(), section);
                    if next < 0 {
                        assert_eq!(next, list, "{section:?} from {id}");
                    } else if reached.insert(next) {
                        left.push(next);
                    }
                }
                // Up alone and Left alone end at the section's row.
                for arrow in [Key::UpArrow, Key::LeftArrow] {
                    ui.set_focus_id(id);
                    let back = (0..100).any(|_| key(&menu, arrow) == list);
                    assert!(back, "{section:?}: {id} does not lead back");
                }
            }
            if let Some(controls) = controls(&menu, section) {
                let controls = BTreeSet::from_iter(controls);
                assert_eq!(reached, controls, "{section:?}, preview {demo}");
            }
        }
    }
}
