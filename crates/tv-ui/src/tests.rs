use super::*;
use slint::{
    LogicalPosition, LogicalSize,
    platform::{Key, PointerEventButton, WindowEvent},
};
use std::cell::Cell;

fn press(menu: &MenuWindow, key: Key) {
    menu.window()
        .dispatch_event(WindowEvent::KeyPressed { text: key.into() });
    menu.window()
        .dispatch_event(WindowEvent::KeyReleased { text: key.into() });
}

#[test]
fn keyboard_and_click() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    let selected = Rc::new(Cell::new(None));
    let observed = selected.clone();
    menu.on_launch(move |index| observed.set(Some(index)));
    menu.window().set_size(LogicalSize::new(960., 540.));
    menu.show().unwrap();
    press(&menu, Key::RightArrow);
    press(&menu, Key::Return);
    assert_eq!(selected.get(), Some(1));
    press(&menu, Key::DownArrow);
    assert_eq!(ui.get_focus_id(), 9);
    press(&menu, Key::UpArrow);
    assert_eq!(ui.get_focus_id(), 4);
    let position = LogicalPosition::new(120., 200.);
    let button = PointerEventButton::Left;
    menu.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    menu.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
    assert_eq!(selected.get(), Some(0));
    menu.hide().unwrap();
}

#[test]
fn dashboard_sections_and_shared_volume() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    press(&menu, Key::UpArrow);
    press(&menu, Key::RightArrow);
    press(&menu, Key::Return);
    assert_eq!(ui.get_page(), Page::Settings);
    press(&menu, Key::RightArrow);
    assert_eq!(ui.get_volume(), 65);
    press(&menu, Key::UpArrow);
    press(&menu, Key::DownArrow);
    press(&menu, Key::DownArrow);
    press(&menu, Key::RightArrow);
    press(&menu, Key::RightArrow);
    press(&menu, Key::Return);
    assert_eq!(ui.get_wallpaper(), 1);
    press(&menu, Key::Escape);
    ui.invoke_activate(2);
    assert_eq!(ui.get_page(), Page::Panel);
    assert_eq!(ui.get_volume(), 65);
    press(&menu, Key::LeftArrow);
    assert_eq!(ui.get_volume(), 60);
    press(&menu, Key::F8);
    press(&menu, Key::RightArrow);
    assert_eq!(ui.get_page(), Page::Mobile);
    assert_eq!(ui.get_mobile(), 1);
    menu.hide().unwrap();
}

#[test]
fn edit_and_save_a_favorite_in_preview() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    ui.invoke_activate(12);
    assert_eq!(ui.get_page(), Page::Favorite);
    assert_eq!(ui.get_letters().row_count(), 40);
    ui.set_address("file:///tmp".into());
    ui.invoke_activate(7);
    assert_eq!(ui.get_sites().row_count(), 5);
    assert_eq!(ui.get_page(), Page::Favorite);
    ui.set_address("example.org".into());
    press(&menu, Key::Tab);
    ui.set_name("Čaj".into());
    press(&menu, Key::Backspace);
    assert_eq!(ui.get_name(), "Ča");
    ui.invoke_activate(50);
    assert_eq!(ui.get_letters().row_count(), 40);
    ui.invoke_activate(9);
    assert_eq!(ui.get_name(), "Čaě");
    ui.invoke_activate(7);
    assert_eq!(ui.get_page(), Page::Home);
    assert_eq!(ui.get_sites().row_count(), 6);
    assert_eq!(ui.get_sites().row_data(5).unwrap().initials, "Č");
    press(&menu, Key::RightArrow);
    assert_eq!(ui.get_offset(), 1);
    press(&menu, Key::Return);
    assert_eq!(ui.get_page(), Page::Favorite);
    menu.hide().unwrap();
}

#[test]
#[ignore = "Requires a graphical session"]
fn render_design() {
    let menu = dashboard(true).unwrap();
    menu.show().unwrap();
    let weak = menu.as_weak();
    slint::Timer::single_shot(Duration::from_millis(650), move || {
        let menu = weak.unwrap();
        let ui = menu.global::<Ui>();
        for (page, id, section, name) in [
            (Page::Home, 3, 0, "home"),
            (Page::Settings, 10, 0, "sound"),
            (Page::Settings, 10, 2, "appearance"),
            (Page::Panel, 0, 0, "panel"),
            (Page::Favorite, 0, 0, "favorite"),
            (Page::Switcher, 0, 0, "apps"),
            (Page::Video, 0, 0, "video"),
            (Page::Ram, 0, 0, "ram"),
            (Page::Files, 0, 0, "files"),
            (Page::Browser, 0, 0, "browser"),
            (Page::Settings, 11, 1, "sleep"),
            (Page::Settings, 10, 3, "language"),
            (Page::Settings, 10, 4, "phones"),
            (Page::Settings, 10, 5, "network"),
            (Page::Settings, 10, 6, "memory"),
            (Page::Settings, 10, 7, "updates"),
            (Page::Settings, 10, 8, "power"),
            (Page::List, 1, 0, "list"),
            (Page::Photos, 0, 0, "photos"),
            (Page::Power, 0, 0, "shutdown"),
            (Page::Sleep, 0, 0, "countdown"),
            (Page::Pairing, 0, 0, "pair"),
            (Page::Mobile, 0, 1, "phone"),
            (Page::Mobile, 0, 0, "pin"),
            (Page::Mobile, 0, 2, "pad"),
            (Page::Mobile, 0, 3, "keyboard"),
            (Page::Mobile, 0, 4, "wake"),
        ] {
            ui.set_section(section);
            ui.set_mobile(section);
            if page == Page::Favorite {
                navigation::go(&ui, Page::Home, 12);
                ui.invoke_activate(12);
            }
            navigation::go(&ui, page, id);
            let image = menu.window().take_snapshot().unwrap();
            let dir = std::path::Path::new("../../target");
            std::fs::create_dir_all(dir).unwrap();
            let file = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
            let mut encoder = png::Encoder::new(file, image.width(), image.height());
            encoder.set_color(png::ColorType::Rgba);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(image.as_bytes())
                .unwrap();
        }
        slint::quit_event_loop().unwrap();
    });
    slint::run_event_loop().unwrap();
}
