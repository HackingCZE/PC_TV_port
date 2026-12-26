//! The quick panel: both looks with the arrows and the mouse, where its items
//! lead and the choice between Sleep, Restart and Shut down.
use super::*;
use std::collections::BTreeSet;

const ARROWS: [Key; 4] = [
    Key::UpArrow,
    Key::DownArrow,
    Key::LeftArrow,
    Key::RightArrow,
];

fn key(menu: &MenuWindow, key: Key) -> i32 {
    navigation::key(menu, slint::SharedString::from(key).as_str());
    menu.global::<Ui>().get_focus_id()
}

fn place(ui: &Ui) -> (Page, i32) {
    (ui.get_page(), ui.get_focus_id())
}

#[test]
fn arrows_reach_everything_in_both_looks() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    let ui = menu.global::<Ui>();
    navigation::go(&ui, Page::Panel, 0);
    for (tiles, rtl) in [(true, false), (true, true), (false, false), (false, true)] {
        ui.set_tiles(tiles);
        ui.set_rtl(rtl);
        // The volume with its − and + is one place. The choice is apart.
        for (first, all) in [(0, vec![0, 3, 4, 5, 6, 7]), (8, vec![8, 9, 10, 11])] {
            let mut reached = BTreeSet::from([first]);
            let mut left = vec![first];
            while let Some(id) = left.pop() {
                for arrow in ARROWS {
                    ui.set_focus_id(id);
                    let next = key(&menu, arrow);
                    if reached.insert(next) {
                        left.push(next);
                    }
                }
                for (arrow, end) in [(Key::UpArrow, first), (Key::DownArrow, all[all.len() - 1])] {
                    ui.set_focus_id(id);
                    assert_eq!((0..6).map(|_| key(&menu, arrow)).last(), Some(end));
                }
            }
            assert_eq!(
                reached,
                BTreeSet::from_iter(all),
                "tiles {tiles}, rtl {rtl}"
            );
        }
    }
    assert_eq!(ui.get_page(), Page::Panel);
}

#[test]
fn left_and_right_follow_the_tiles_and_the_volume() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    let ui = menu.global::<Ui>();
    navigation::go(&ui, Page::Panel, 0);
    for (rtl, on, back) in [
        (false, Key::RightArrow, Key::LeftArrow),
        (true, Key::LeftArrow, Key::RightArrow),
    ] {
        ui.set_rtl(rtl);
        ui.set_wrap(true);
        ui.set_focus_id(5);
        assert_eq!([(); 2].map(|()| key(&menu, on)), [6, 5]);
        ui.set_wrap(false);
        assert_eq!([(); 2].map(|()| key(&menu, on)), [6, 6]);
        assert_eq!([(); 2].map(|()| key(&menu, back)), [5, 5]);
        // The meter is not mirrored: Right is louder in both, also after a
        // click on − or +.
        let before = ui.get_volume();
        ui.set_focus_id(1);
        assert_eq!(key(&menu, Key::RightArrow), 0);
        assert_eq!(ui.get_volume(), before + 5);
        assert_eq!(key(&menu, Key::LeftArrow), 0);
        assert_eq!(ui.get_volume(), before);
    }
}

#[test]
fn items_open_their_sections() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    let ui = menu.global::<Ui>();
    for (id, section) in [
        (3, Section::Sound),
        (4, Section::Connection),
        (5, Section::Phones),
    ] {
        navigation::go(&ui, Page::Panel, id);
        key(&menu, Key::Return);
        assert_eq!((ui.get_page(), ui.get_section()), (Page::Settings, section));
    }
    navigation::go(&ui, Page::Panel, 6);
    key(&menu, Key::Return);
    assert_eq!(ui.get_page(), Page::Settings);
}

#[test]
fn the_choice_of_power_leads_back_and_is_forgotten() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    let ui = menu.global::<Ui>();
    let choose = || {
        navigation::go(&ui, Page::Panel, 7);
        assert_eq!(key(&menu, Key::Return), 8);
    };
    for back in [Key::Escape, Key::Backspace] {
        choose();
        key(&menu, back);
        assert_eq!(place(&ui), (Page::Panel, 7));
        key(&menu, back);
        assert_eq!(place(&ui), (Page::Home, 3));
    }
    choose();
    for _ in 0..3 {
        key(&menu, Key::DownArrow);
    }
    key(&menu, Key::Return);
    assert_eq!(place(&ui), (Page::Panel, 7));
    // Restart and Shut down ask first, as from Settings.
    for (id, answer) in [(9, 2), (10, 0)] {
        choose();
        ui.invoke_activate(id);
        assert_eq!(place(&ui), (Page::Power, answer));
        key(&menu, Key::Escape);
        assert_eq!(place(&ui), (Page::Home, 3));
    }
    choose();
    key(&menu, Key::Home);
    // Open again, it starts on the volume.
    ui.invoke_activate(2);
    assert_eq!(place(&ui), (Page::Panel, 0));
    // The preview shows a page for the sleep. The menu sleeps at once and wakes at home.
    choose();
    key(&menu, Key::Return);
    assert_eq!(ui.get_page(), Page::Sleep);
    ui.set_demo(false);
    choose();
    key(&menu, Key::Return);
    assert!(ui.get_asleep());
    assert_eq!(place(&ui), (Page::Home, 3));
}

#[test]
fn a_click_beside_the_panel_closes_it() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.window().set_size(LogicalSize::new(1920., 1080.));
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    let click = |x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            menu.window().dispatch_event(event);
        }
        place(&ui)
    };
    for tiles in [true, false] {
        ui.set_tiles(tiles);
        for rtl in [false, true] {
            ui.set_rtl(rtl);
            let x = |x: f32| if rtl { 1920. - x } else { x };
            for (id, gap) in [(0, 362.), (8, 406.)] {
                navigation::go(&ui, Page::Panel, id);
                // The edge of the panel, above and below what is in it, and
                // between two of its items.
                for (inside, y) in [(1240., 500.), (1500., 20.), (1550., 1050.), (1550., gap)] {
                    assert_eq!(click(x(inside), y), (Page::Panel, id));
                }
                // The app under the backdrop does not open. The mouse is over it now.
                assert_eq!(click(x(700.), 420.), (Page::Home, 4));
            }
        }
        ui.set_rtl(false);
        navigation::go(&ui, Page::Panel, 0);
        // Cancel comes up under the mouse, which moves the focus to it.
        assert_eq!(click(1400., 890.), (Page::Panel, 11));
        assert_eq!(click(1400., 890.), (Page::Panel, 7));
        assert_eq!(click(1400., 650.).0, Page::Settings);
        assert_eq!(ui.get_section(), Section::Phones);
    }
    // A click on the bar sets the volume there, also in Settings, and one
    // beside the bar mutes.
    for (rtl, page, bar) in [
        (false, Page::Panel, 1396.0..1704.0),
        (true, Page::Panel, 216.0..524.0),
        (false, Page::Settings, 216.0..1704.0),
    ] {
        ui.set_rtl(rtl);
        ui.set_tiles(true);
        navigation::settings(&menu, Section::Picture);
        let (y, id) = if page == Page::Panel {
            navigation::go(&ui, page, 0);
            (308., 0)
        } else {
            (334., 10)
        };
        ui.set_silent(true);
        for part in [0.25, 0.8] {
            let x = bar.start + (bar.end - bar.start) * part;
            assert_eq!(click(x, y), (page, id));
            assert_eq!(ui.get_volume(), (part * 100.).round() as i32);
            assert!(!ui.get_silent());
        }
        click(bar.start, y - 60.);
        assert!(ui.get_silent() && ui.get_volume() == 80);
        ui.set_silent(false);
    }
    ui.set_rtl(false);
    // Elsewhere a click beside a question still does nothing.
    navigation::go(&ui, Page::Power, 0);
    assert_eq!(click(100., 500.), (Page::Power, 0));
    menu.hide().unwrap();
}

#[test]
#[ignore = "Requires a graphical session"]
fn render_quick_panel() {
    let menu = dashboard(true).unwrap();
    menu.window().set_size(slint::PhysicalSize::new(1920, 1080));
    menu.show().unwrap();
    let weak = menu.as_weak();
    slint::Timer::single_shot(Duration::from_millis(650), move || {
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        ui.set_volume(90);
        ui.set_text_size(2);
        for (code, network) in [
            ("cs", "Domácí síť 5G"),
            ("ru", "Домашняя сеть"),
            ("ar", "TP-Link_Living_Room_5G"),
        ] {
            let name = code.to_uppercase();
            let row = ui.get_languages().iter().position(|l| l.starts_with(&name));
            i18n::select(&menu, row.unwrap() as i32);
            for (look, tiles) in [("tiles", true), ("rows", false)] {
                ui.set_tiles(tiles);
                ui.set_network(network.into());
                navigation::go(&ui, Page::Panel, 0);
                snapshot(&menu, &format!("panel-{code}-{look}"));
                // The longest texts: the output is gone, and so is the internet.
                let sounds = ui.get_sounds();
                let now = ui.get_sound_now() as usize;
                let output = sounds.row_data(now).unwrap();
                let gone = SoundOutput {
                    gone: true,
                    ..output.clone()
                };
                sounds.set_row_data(now, gone);
                ui.set_internet(false);
                ui.set_focus_id(3);
                snapshot(&menu, &format!("panel-{code}-{look}-offline"));
                sounds.set_row_data(now, output);
                ui.set_internet(true);
            }
            ui.set_focus_id(8);
            snapshot(&menu, &format!("panel-{code}-power"));
        }
        slint::quit_event_loop().unwrap();
    });
    slint::run_event_loop().unwrap();
}
