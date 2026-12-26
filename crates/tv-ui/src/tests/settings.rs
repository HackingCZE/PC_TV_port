//! Settings as a whole: every page can be reached and left, in the look with
//! tiles and in the one with a menu at the side, and does its job.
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

/// The page shown and the control in focus.
fn place(menu: &MenuWindow) -> (Section, i32) {
    let ui = menu.global::<Ui>();
    (ui.get_section(), ui.get_focus_id())
}

/// Every page but the start and those that `developer` has to unlock.
fn pages(ui: &Ui, developer: bool) -> Vec<SectionItem> {
    let shown = |page: &SectionItem| {
        page.section != Section::Start && (developer || page.section != Section::Developer)
    };
    ui.get_pages().iter().filter(shown).collect()
}

/// The focus ids of the controls that settings.slint draws on a page.
/// Display is left out, as its lists follow the screen in focus, and the pages
/// of the connections have a test of their own.
fn controls(menu: &MenuWindow, section: Section) -> Option<Vec<i32>> {
    let ui = menu.global::<Ui>();
    let count = |rows: usize| rows as i32;
    let last =
        match section {
            Section::Network | Section::Cable | Section::Bluetooth | Section::Speed => return None,
            Section::Display => return None,
            Section::Start | Section::Look | Section::Delay => 15,
            Section::Connection => 14,
            // The volume, whose − and + are for the mouse, and four entries.
            Section::Picture => return Some(vec![10, 13, 14, 15, 16]),
            // The delays, the time of one's own and Sleep, Restart, Shut down.
            Section::Power => 18,
            Section::System | Section::Security if ui.get_developer() => {
                if section == Section::System { 14 } else { 12 }
            }
            Section::System => 13,
            Section::Security | Section::Developer | Section::Layout => 11,
            Section::Apps | Section::Text | Section::Time | Section::Updates => 12,
            Section::Appearance => 17,
            Section::Language => {
                9 + count(ui.get_languages().row_count() + ui.get_layouts().row_count())
            }
            Section::Phones => 10 + count(ui.get_phones().row_count()),
            Section::Sound => 9 + count(ui.get_sounds().row_count()),
            Section::Size | Section::Clicks => 13,
            Section::Device => 10,
            // The two orders and the processes.
            Section::Tasks => 17,
        };
    Some((10..=last).collect())
}

#[test]
fn every_page_is_described_and_opens_from_the_one_above() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = sample(true, true);
    let ui = menu.global::<Ui>();
    for (index, page) in ui.get_pages().iter().enumerate() {
        assert_eq!(page.section as usize, index);
        assert!(page.title != "?" && page.help != "?", "{:?}", page.section);
        let Some(above) = page.path.iter().last() else {
            continue;
        };
        navigation::settings(&menu, above);
        ui.invoke_activate(page.id);
        assert_eq!(ui.get_section(), page.section);
        // Back returns to what opened it, in both looks.
        for tiles in [true, false] {
            ui.set_tiles(tiles);
            navigation::settings(&menu, page.section);
            key(&menu, Key::Escape);
            assert_eq!(place(&menu), (above, page.id));
        }
    }
    // Developer opens from nowhere while it is locked.
    ui.set_developer(false);
    navigation::settings(&menu, Section::System);
    ui.invoke_activate(14);
    assert_eq!(ui.get_section(), Section::System);
}

#[test]
fn arrows_reach_every_control_and_lead_back_to_the_menu_at_the_side() {
    i_slint_backend_testing::init_no_event_loop();
    let ways = [
        Key::UpArrow,
        Key::DownArrow,
        Key::LeftArrow,
        Key::RightArrow,
    ];
    for (demo, developer, tiles) in [
        (true, false, true),
        (true, true, false),
        (false, false, false),
        (false, true, true),
    ] {
        let menu = sample(demo, developer);
        let ui = menu.global::<Ui>();
        ui.set_tiles(tiles);
        for page in pages(&ui, developer) {
            let section = page.section;
            navigation::settings(&menu, section);
            let list = navigation::row(&ui, section);
            let first = ui.get_focus_id();
            let mut reached = BTreeSet::from([first]);
            let mut left = vec![first];
            while let Some(id) = left.pop() {
                for arrow in ways {
                    ui.set_focus_id(id);
                    let next = key(&menu, arrow);
                    assert_eq!(ui.get_section(), section);
                    if next < 0 {
                        assert!(!tiles && next == list, "{section:?} from {id}");
                    } else if reached.insert(next) {
                        left.push(next);
                    }
                }
                // Up alone and Left alone end at the section's row, but Left
                // turns the volume down.
                for arrow in [Key::UpArrow, Key::LeftArrow] {
                    if (section, id, arrow) == (Section::Picture, 10, Key::LeftArrow) {
                        continue;
                    }
                    ui.set_focus_id(id);
                    let back = (0..100).any(|_| key(&menu, arrow) == list);
                    assert_eq!(back, !tiles, "{section:?} from {id}");
                }
            }
            if let Some(controls) = controls(&menu, section) {
                let controls = BTreeSet::from_iter(controls);
                assert_eq!(reached, controls, "{section:?}, tiles {tiles}");
            }
        }
    }
}

#[test]
fn the_menu_at_the_side_shows_what_is_in_focus() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = sample(true, false);
    let ui = menu.global::<Ui>();
    ui.set_tiles(false);
    navigation::go(&ui, Page::Home, 1);
    key(&menu, Key::Return);
    let all: Vec<_> = ui.get_sections().iter().collect();
    let row = |section| navigation::row(&ui, section);
    assert_eq!(place(&menu), (all[0], row(all[0])));
    // Up stops at the first section and Down at the last one.
    key(&menu, Key::UpArrow);
    for section in &all {
        assert_eq!(place(&menu), (*section, row(*section)));
        key(&menu, Key::DownArrow);
    }
    assert_eq!(place(&menu), (Section::System, row(Section::System)));
    // Right enters, a page in it keeps the row, and Back leaves in the end.
    assert_eq!(key(&menu, Key::RightArrow), 10);
    key(&menu, Key::Return);
    assert_eq!(place(&menu), (Section::Updates, 10));
    assert_eq!(key(&menu, Key::LeftArrow), row(Section::System));
    key(&menu, Key::Escape);
    key(&menu, Key::Escape);
    assert_eq!(ui.get_page(), Page::Home);
    // Settings opens on the section last used.
    key(&menu, Key::UpArrow);
    ui.invoke_activate(1);
    assert_eq!(place(&menu), (Section::System, row(Section::System)));
}

#[test]
fn the_tiles_lead_in_and_back_out() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = sample(true, false);
    let ui = menu.global::<Ui>();
    navigation::go(&ui, Page::Home, 1);
    key(&menu, Key::Return);
    assert_eq!(place(&menu), (Section::Start, 10));
    for arrow in [Key::RightArrow, Key::RightArrow, Key::DownArrow] {
        key(&menu, arrow);
    }
    key(&menu, Key::Return);
    assert_eq!(place(&menu), (Section::System, 10));
    key(&menu, Key::Return);
    assert_eq!(place(&menu), (Section::Updates, 10));
    // A click on the path goes up as far as it says.
    ui.invoke_visit(Section::System);
    assert_eq!(place(&menu), (Section::System, 10));
    key(&menu, Key::Backspace);
    assert_eq!(place(&menu), (Section::Start, 15));
    key(&menu, Key::Escape);
    assert_eq!(ui.get_page(), Page::Home);
    navigation::settings(&menu, Section::Updates);
    ui.invoke_visit(Section::Start);
    assert_eq!(place(&menu), (Section::Start, 15));
    // Home leaves from anywhere.
    navigation::settings(&menu, Section::Updates);
    key(&menu, Key::Home);
    assert_eq!(ui.get_page(), Page::Home);
}

#[test]
fn another_look_starts_settings_over() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = sample(true, false);
    let ui = menu.global::<Ui>();
    navigation::settings(&menu, Section::Layout);
    ui.invoke_activate(11);
    assert!(!ui.get_tiles());
    let row = navigation::row(&ui, Section::Look);
    assert_eq!(place(&menu), (Section::Look, row));
    navigation::settings(&menu, Section::Layout);
    ui.invoke_activate(10);
    assert!(ui.get_tiles());
    assert_eq!(place(&menu), (Section::Start, 12));
}

#[test]
fn switches_and_choices_do_their_job() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = sample(true, true);
    let ui = menu.global::<Ui>();
    let choose = |section, id| {
        navigation::settings(&menu, section);
        ui.invoke_activate(id);
    };
    choose(Section::Look, 15);
    assert!(!ui.get_wrap());
    choose(Section::Look, 15);
    assert!(ui.get_wrap());
    choose(Section::Picture, 16);
    assert!(!ui.get_intro_sound());
    // The card opens the four choices and changes nothing by itself.
    choose(Section::Picture, 15);
    assert_eq!((ui.get_section(), ui.get_clicks()), (Section::Clicks, 2));
    for level in [3, 0, 1] {
        choose(Section::Clicks, 10 + level);
        assert_eq!(
            (ui.get_section(), ui.get_clicks()),
            (Section::Clicks, level)
        );
    }
    choose(Section::Apps, 10);
    choose(Section::Apps, 11);
    assert!(ui.get_media_clock() && ui.get_chrome_clock());
    choose(Section::Size, 13);
    choose(Section::Text, 12);
    assert_eq!((ui.get_chrome_size(), ui.get_text_size()), (3, 2));
    choose(Section::Time, 11);
    assert_eq!(ui.get_time(), "7:42 PM");
    choose(Section::Updates, 12);
    assert!(!ui.get_auto_update());
    choose(Section::Power, 10);
    assert_eq!(ui.get_seconds(), crate::sleep::DELAYS[0]);
    choose(Section::Delay, 12);
    assert_eq!(ui.get_seconds(), crate::sleep::DELAYS[0] + 60);
    choose(Section::Power, 16);
    assert_eq!(ui.get_page(), Page::Sleep);
    // Restart and Shut down ask first.
    for (id, answer) in [(17, 2), (18, 0)] {
        choose(Section::Power, id);
        assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, answer));
    }
    choose(Section::Developer, 11);
    assert!(ui.get_fps_on());
    choose(Section::Developer, 11);
    assert!(!ui.get_fps_on());
    // The preview has nothing to update and says so.
    choose(Section::Updates, 10);
    assert_eq!(menu.get_message(), t("settings.demo"));
}

#[test]
fn left_and_right_change_the_volume_at_once() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = sample(true, false);
    let ui = menu.global::<Ui>();
    for (tiles, rtl) in [(true, false), (true, true), (false, false), (false, true)] {
        ui.set_tiles(tiles);
        ui.set_rtl(rtl);
        navigation::settings(&menu, Section::Picture);
        // The bar is not mirrored: Right is louder in both. It ends at 0 and
        // 100 and the focus stays, also after the mouse was on −.
        ui.set_volume(90);
        ui.set_focus_id(11);
        let turn = |arrow| (key(&menu, arrow), ui.get_volume());
        assert_eq!(
            [(); 3].map(|()| turn(Key::RightArrow)),
            [(10, 95), (10, 100), (10, 100)]
        );
        assert_eq!(turn(Key::LeftArrow), (10, 95));
        ui.set_volume(3);
        assert_eq!([(); 2].map(|()| turn(Key::LeftArrow)), [(10, 0), (10, 0)]);
        // OK mutes, and an arrow is heard again.
        key(&menu, Key::Return);
        assert!(ui.get_silent());
        key(&menu, Key::RightArrow);
        assert!(!ui.get_silent() && ui.get_volume() == 5);
        assert_eq!(key(&menu, Key::DownArrow), 13);
        assert_eq!(key(&menu, Key::UpArrow), 10);
        // Back leads to the menu at the side, and from there out.
        let list = navigation::row(&ui, Section::Picture);
        key(&menu, Key::Escape);
        if tiles {
            assert_eq!(place(&menu), (Section::Start, 11));
        } else {
            assert_eq!(place(&menu), (Section::Picture, list));
            key(&menu, Key::Escape);
            assert_eq!(ui.get_page(), Page::Home);
        }
    }
}

#[test]
fn choices_open_on_the_one_in_use() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = sample(true, false);
    let ui = menu.global::<Ui>();
    for tiles in [true, false] {
        for (section, id) in [
            (Section::Sound, 12),
            (Section::Clicks, 11),
            (Section::Appearance, 12),
            (Section::Text, 12),
            (Section::Language, 14),
            (Section::Time, 11),
            (Section::Size, 13),
            (Section::Power, 13),
        ] {
            navigation::settings(&menu, section);
            ui.invoke_activate(id);
            navigation::settings(&menu, section);
            assert_eq!(place(&menu), (section, id));
        }
        // A time of one's own, between two presets.
        crate::sleep::set_delay(&ui, 1000);
        navigation::settings(&menu, Section::Power);
        assert_eq!(ui.get_focus_id(), 15);
        ui.set_tiles(tiles);
        navigation::settings(&menu, Section::Layout);
        assert_eq!(ui.get_focus_id(), if tiles { 10 } else { 11 });
        crate::i18n::select(&menu, 0);
    }
    // The same from the menu at the side.
    ui.set_focus_id(navigation::row(&ui, Section::Power));
    assert_eq!(key(&menu, Key::RightArrow), 15);
}

#[test]
fn both_keys_for_back_leave_the_pages_beside_settings() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = sample(true, false);
    let ui = menu.global::<Ui>();
    for back in [Key::Escape, Key::Backspace] {
        for (page, above) in [
            (Page::Pairing, (Section::Phones, 10)),
            (Page::About, (Section::System, 13)),
        ] {
            navigation::settings(&menu, above.0);
            navigation::go(&ui, page, 0);
            key(&menu, back);
            assert_eq!((ui.get_page(), place(&menu)), (Page::Settings, above));
        }
    }
}

#[test]
fn the_command_to_type_has_a_line_of_its_own() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = sample(true, false);
    let languages = menu.global::<Ui>().get_languages().row_count();
    for index in 0..languages as i32 {
        crate::i18n::select(&menu, index);
        // Broken in two, "--system" would be typed as "-- system".
        let command = t("updates.system.failed").lines().last();
        let typed = "sudo ~/.local/share/pc-tv-port/current/tv-ui --system";
        assert_eq!(command, Some(typed));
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
    // A click on another section leaves the view, and so does the path.
    ui.invoke_activate(navigation::row(&ui, Section::Look));
    assert!(!ui.get_sign_in_view());
    assert_eq!(ui.get_section(), Section::Look);
    navigation::settings(&menu, Section::Security);
    ui.invoke_activate(crate::signin::ROW);
    ui.invoke_visit(Section::Security);
    assert_eq!(
        (ui.get_sign_in_view(), place(&menu)),
        (false, (Section::Security, 10))
    );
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

/// Draws every page of a look in Czech with large text, those whose texts are
/// the longest in Russian and mirrored in Arabic, and Updates with its longest
/// texts in every language.
fn render(tiles: bool) {
    let menu = sample(true, true);
    let ui = menu.global::<Ui>();
    ui.set_tiles(tiles);
    ui.set_text_size(2);
    menu.window().set_size(LogicalSize::new(1920., 1080.));
    menu.show().unwrap();
    let weak = menu.as_weak();
    slint::Timer::single_shot(Duration::from_millis(450), move || {
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        let look = if tiles { "tiles" } else { "menu" };
        for code in ["cs", "ru", "ar"] {
            let languages = ui.get_languages();
            let mut names = languages.iter();
            let start = code.to_uppercase();
            let index = names.position(|name| name.starts_with(&start)).unwrap();
            crate::i18n::select(&menu, index as i32);
            for page in ui.get_pages().iter() {
                let long = [
                    Section::Look,
                    Section::Power,
                    Section::System,
                    Section::Updates,
                ];
                if code != "cs" && !long.contains(&page.section) {
                    continue;
                }
                if page.section == Section::Start {
                    navigation::start(&menu);
                } else {
                    navigation::settings(&menu, page.section);
                }
                snapshot(&menu, &format!("settings-{look}-{code}-{:?}", page.section));
            }
        }
        // The last line has the command to type.
        navigation::settings(&menu, Section::Updates);
        ui.set_latest("0.3.0".into());
        ui.set_update_status("updates.system.failed".into());
        ui.set_debian_status("debian.new".into());
        for (index, name) in ui.get_languages().iter().enumerate() {
            crate::i18n::select(&menu, index as i32);
            let text = t("debian.new").replace("{count}", "123");
            ui.set_debian_text(text.replace("{size}", "1234").into());
            snapshot(&menu, &format!("settings-{look}-updates-{}", &name[..2]));
        }
        slint::quit_event_loop().unwrap();
    });
    slint::run_event_loop().unwrap();
}

#[test]
#[ignore = "Requires a graphical session"]
fn render_settings_with_tiles() {
    render(true);
}

#[test]
#[ignore = "Requires a graphical session"]
fn render_settings_with_the_menu() {
    render(false);
}
