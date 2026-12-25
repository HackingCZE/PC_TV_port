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
        Section::Updates if demo => (10..=12).collect(),
        // The system updates have 14, whether Developer has 12 or not.
        Section::Updates if ui.get_developer() => (10..=14).collect(),
        Section::Updates => vec![10, 11, 12, 14],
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
    slint::platform::update_timers_and_animations();
    let position = LogicalPosition::new(200., 224.);
    let button = PointerEventButton::Left;
    menu.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    menu.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    menu.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    // The list stays where it is, so the row is still under the pointer, which
    // keeps the focus there. Right then enters the section.
    let clicked = navigation::row(&ui, all[3]);
    assert_eq!((ui.get_section(), ui.get_focus_id()), (all[3], clicked));
    assert_eq!(key(&menu, Key::RightArrow), 10);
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
        for _ in 0..down {
            key(&menu, Key::DownArrow);
        }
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
        for arrow in [Key::DownArrow, Key::DownArrow] {
            key(&menu, arrow);
        }
        for _ in 0..right {
            key(&menu, Key::RightArrow);
        }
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

#[test]
fn the_volume_buttons_follow_the_arrows_in_a_mirrored_menu() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = sample(true, false);
    let ui = menu.global::<Ui>();
    let list = navigation::row(&ui, Section::Sound);
    // − (11) is on the left and + (12) on the right in both. Only the list of
    // sections changes sides.
    for (rtl, inward, back, order) in [
        (false, Key::RightArrow, Key::LeftArrow, [11, 12]),
        (true, Key::LeftArrow, Key::RightArrow, [12, 11]),
    ] {
        ui.set_rtl(rtl);
        navigation::settings(&menu, Section::Sound);
        let [near, far] = order;
        let there = [(); 3].map(|()| key(&menu, inward));
        assert_eq!(there, [near, far, far]);
        let returned = [(); 3].map(|()| key(&menu, back));
        assert_eq!(returned, [near, 10, list]);
    }
}

#[test]
fn security_holds_the_password_sign_in_and_ssh() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = sample(true, false);
    let ui = menu.global::<Ui>();
    navigation::settings(&menu, Section::Security);
    ui.invoke_activate(ui.get_focus_id());
    assert!(ui.get_password_view());
    // Back returns to the row that opened the view.
    assert_eq!(key(&menu, Key::Escape), crate::password::ROW);
    assert!(!ui.get_password_view());
    assert_eq!(key(&menu, Key::DownArrow), crate::signin::ROW);
    ui.invoke_activate(ui.get_focus_id());
    assert!(ui.get_sign_in_view());
    // A click on another section leaves the view.
    ui.invoke_activate(navigation::row(&ui, Section::Updates));
    assert!(!ui.get_sign_in_view());
    assert_eq!(ui.get_section(), Section::Updates);
    // Without Developer there is no SSH, neither a row nor an answer to OK.
    navigation::settings(&menu, Section::Security);
    let last = (0..5).map(|_| key(&menu, Key::DownArrow)).last().unwrap();
    assert_eq!(last, crate::signin::ROW);
    ui.invoke_activate(last + 1);
    assert_eq!(ui.get_ssh_message(), "");
    ui.set_developer(true);
    assert_eq!(key(&menu, Key::DownArrow), last + 1);
    // The test machine has no helper to turn it on.
    ui.invoke_activate(last + 1);
    assert_eq!(ui.get_ssh_message(), "dev.unavailable");
}

#[test]
fn bluetooth_is_apart_from_the_network() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = sample(false, false);
    let ui = menu.global::<Ui>();
    let net = menu.global::<Net>();
    net.on_refresh(|| {});
    let found = |name: &str| {
        let item = RadioItem {
            name: name.into(),
            ..Default::default()
        };
        net.set_devices(ModelRc::from([item].as_slice()));
        net.set_adapter("Adapter".into());
    };
    navigation::settings(&menu, Section::Network);
    ui.invoke_activate(12);
    assert_eq!(net.get_tab(), 2);
    found("Port");
    // Down the list to Bluetooth, which shows nothing of the network.
    assert_eq!(
        key(&menu, Key::LeftArrow),
        navigation::row(&ui, Section::Network)
    );
    key(&menu, Key::DownArrow);
    assert_eq!((ui.get_section(), net.get_tab()), (Section::Bluetooth, 1));
    assert_eq!(
        (net.get_devices().row_count(), net.get_adapter()),
        (0, "".into())
    );
    assert_eq!(key(&menu, Key::RightArrow), 13);
    // A device opens on a page of its own, and Back returns to Bluetooth.
    found("Headphones");
    assert_eq!(key(&menu, Key::DownArrow), 16);
    ui.invoke_activate(16);
    assert_eq!(ui.get_page(), Page::Connection);
    assert_eq!(key(&menu, Key::Escape), 13);
    assert_eq!(
        (ui.get_page(), ui.get_section()),
        (Page::Settings, Section::Bluetooth)
    );
    // Up in the list Network starts with Wi-Fi, and is left the way it was.
    key(&menu, Key::LeftArrow);
    key(&menu, Key::UpArrow);
    assert_eq!((ui.get_section(), net.get_tab()), (Section::Network, 0));
    assert_eq!(key(&menu, Key::RightArrow), 10);
}
