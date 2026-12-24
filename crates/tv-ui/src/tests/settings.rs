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

#[test]
fn the_list_shows_every_section_and_scrolls() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = sample(true, true);
    let ui = menu.global::<Ui>();
    menu.window().set_size(LogicalSize::new(1920., 1080.));
    menu.show().unwrap();
    let all = sections(&ui);
    assert_eq!(all.len(), 13);
    for (index, item) in ui.get_sections().iter().enumerate() {
        ui.set_section(item.section);
        assert_eq!(ui.get_section_index(), index as i32);
        assert!(!item.title.is_empty() && !item.help.starts_with("help."));
    }
    navigation::settings(&menu, all[0]);
    let first = navigation::row(&ui, all[0]);
    assert_eq!(key(&menu, Key::LeftArrow), first);
    // Up stops at the first section and Down at the last one.
    assert_eq!(key(&menu, Key::UpArrow), first);
    for section in &all[1..] {
        press(&menu, Key::DownArrow);
        assert_eq!(ui.get_section(), *section);
        assert_eq!(ui.get_focus_id(), navigation::row(&ui, *section));
    }
    press(&menu, Key::DownArrow);
    assert_eq!(ui.get_section(), Section::Developer);
    // Ten rows fit, so the row on top is now that of the fourth section.
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(50));
    let position = LogicalPosition::new(200., 224.);
    let button = PointerEventButton::Left;
    menu.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    menu.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    menu.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    assert_eq!((ui.get_section(), ui.get_focus_id()), (all[3], 10));
    // Locked again, Developer is no longer below Updates.
    ui.set_developer(false);
    navigation::settings(&menu, Section::Updates);
    let updates = key(&menu, Key::LeftArrow);
    assert_eq!(key(&menu, Key::DownArrow), updates);
    menu.hide().unwrap();
}

#[test]
fn what_moved_still_works_where_it_is_now() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = sample(true, true);
    let ui = menu.global::<Ui>();
    // OK on the control `down` rows below the first one of a section.
    let choose = |section, down| {
        navigation::settings(&menu, section);
        (0..down).for_each(|_| drop(key(&menu, Key::DownArrow)));
        ui.invoke_activate(ui.get_focus_id());
    };
    // Row wrap-around, from Power to Appearance.
    choose(Section::Appearance, 3);
    assert!(!ui.get_wrap());
    choose(Section::Appearance, 3);
    assert!(ui.get_wrap());
    // The sound of the logo, from Power to Sound.
    choose(Section::Sound, 2 + ui.get_sounds().row_count());
    assert!(!ui.get_intro_sound());
    // The clocks and the size of Chrome, from Appearance to Apps.
    choose(Section::Apps, 0);
    choose(Section::Apps, 1);
    assert!(ui.get_media_clock() && ui.get_chrome_clock());
    ui.set_chrome_size(3);
    choose(Section::Apps, 2);
    assert_eq!(ui.get_chrome_size(), 0);
    // Sleep, Restart and Shut down, now below when to sleep.
    choose(Section::Power, 0);
    assert_eq!(ui.get_seconds(), crate::sleep::DELAYS[0]);
    choose(Section::Power, 2);
    assert_eq!(ui.get_page(), Page::Sleep);
    for (right, answer) in [(1, 2), (2, 0)] {
        navigation::settings(&menu, Section::Power);
        (0..2).for_each(|_| drop(key(&menu, Key::DownArrow)));
        (0..right).for_each(|_| drop(key(&menu, Key::RightArrow)));
        ui.invoke_activate(ui.get_focus_id());
        assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, answer));
    }
    // The frame rate stays in Developer, below the terminal.
    choose(Section::Developer, 1);
    assert!(ui.get_fps_on());
    choose(Section::Developer, 1);
    assert!(!ui.get_fps_on());
    // The preview has no networks to change and says so.
    choose(Section::Network, 0);
    assert_eq!(menu.get_message(), t("settings.demo"));
}
