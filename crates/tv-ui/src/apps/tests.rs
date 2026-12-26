use super::*;
use crate::{Apps, Low};
use slint::{Model, platform::Key};

/// A program that waits, as an app that is open does.
pub fn waiting(menu: &MenuWindow, name: &str) -> Pid {
    let mut command = Command::new("sleep");
    command.arg("60");
    assert!(run(menu, command, name, Image::default()));
    RUNNING.with_borrow(|running| running.last().unwrap().pid)
}

fn gone(pid: Pid) -> bool {
    (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        !Path::new(&format!("/proc/{}", pid.as_raw_nonzero())).exists()
    })
}

fn active(ui: &Ui) -> Vec<i32> {
    ui.get_active().iter().collect()
}

fn key(ui: &Ui, key: Key) {
    ui.invoke_key(char::from(key).to_string().into());
}

#[test]
fn a_running_app_keeps_the_laptop_awake() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let run = |program| run(&menu, Command::new(program), program, Image::default());
    assert!(!run("/nonexistent"));
    assert!(!crate::sleep::blocked(&menu));
    assert!(run("true"));
    assert!(crate::sleep::blocked(&menu));
}

#[test]
fn an_app_that_a_script_left_running_is_closed_too() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let mut script = Command::new("sh");
    script.args(["-c", "sleep 60 &"]);
    assert!(run(&menu, script, "script", Image::default()));
    let pid = RUNNING.with_borrow(|running| running[0].pid);
    assert!(gone(pid));
    ended(pid);
    assert_eq!(RUNNING.with_borrow(|running| running.len()), 1);
    end(&menu);
    assert!((0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        ended(pid);
        RUNNING.with_borrow(|running| running.is_empty())
    }));
}

#[test]
fn the_phone_does_not_move_the_menu_behind_an_app() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    menu.show().unwrap();
    let ui = menu.global::<Ui>();
    let phone = |url: &str, text: &str| crate::remote::input(&menu, url, text);
    set_programs(&ui, vec!["A".into(), "B".into()]);
    navigation::go(&ui, Page::Apps, 0);
    let pid = waiting(&menu, "A");
    let state = || (ui.get_page(), ui.get_focus_id(), ui.get_cursor_x());
    let before = state();
    assert!(awaited(&ui));
    for url in [
        "/key/right",
        "/key/ok",
        "/key/back",
        "/key/hold",
        "/pointer/move?x=90&y=0",
        "/pointer/scroll?y=90",
        "/pointer/click",
    ] {
        phone(url, "");
        assert_eq!(state(), before, "{url}");
    }
    phone("/text", " ");
    assert_eq!(state(), before);
    assert_eq!([steps(90), steps(-50)], [(2, 10), (-1, -10)]);
    // What wakes the TV does nothing else.
    for sleeps in [true, false] {
        ui.set_asleep(sleeps);
        ui.set_countdown(if sleeps { 0 } else { 9 });
        phone("/key/home", "");
        assert!(!ui.get_asleep() && ui.get_countdown() == 0);
        assert!(ui.get_app_front());
        assert_eq!(state(), before);
    }
    // Home leaves it open. Then the phone has the menu again.
    phone("/key/home", "");
    assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Home, 13));
    assert_eq!((ui.get_app_front(), active(&ui)), (false, vec![4]));
    phone("/key/right", "");
    assert_eq!(ui.get_focus_id(), 2);
    // Its first window takes the keyboard, but the user has gone on.
    focused(&menu, false);
    assert!(ui.get_app_front() && !awaited(&ui));
    focused(&menu, true);
    // A held Back is one like any other there.
    navigation::go(&ui, Page::Apps, 0);
    phone("/key/hold", "");
    assert_eq!(ui.get_page(), Page::Home);
    // A TV with an app forgotten behind the menu still goes to sleep.
    assert!(!crate::sleep::blocked(&menu));
    end(&menu);
    assert!(gone(pid));
    menu.hide().unwrap();
}

#[test]
fn running_apps_shows_apps_and_closes_each_only_when_told() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    let low = menu.global::<Low>();
    let pids = ["A", "B", "C", "D", "E"].map(|name| waiting(&menu, name));
    home(&menu);
    ui.invoke_activate(0);
    assert_eq!(
        (ui.get_page(), active(&ui)),
        (Page::Switcher, vec![4, 5, 6, 7, 8])
    );
    assert_eq!(ui.get_opened().row_data(4).unwrap().name, "E");
    // Four fit, the fifth moves them on.
    for _ in 0..4 {
        key(&ui, Key::RightArrow);
    }
    assert_eq!((ui.get_focus_id(), ui.get_offset()), (4, 1));
    ui.invoke_activate(4);
    assert!(ui.get_app_front());
    home(&menu);

    // With little memory they are named and stay.
    low.invoke_reading(1000, 200);
    assert_eq!(
        (low.get_left(), menu.get_message().as_str()),
        (0, t("app.low"))
    );
    ui.set_chrome_paused(true);
    low.invoke_reading(1000, 200);
    let rows: Vec<_> = low.get_apps().iter().map(|row| row.app).collect();
    assert_eq!((low.get_left(), rows), (30, vec![0, 4, 5, 6]));
    ui.set_chrome_paused(false);
    assert_eq!(
        RUNNING.with_borrow(|running| running.iter().filter(|app| app.asked.is_some()).count()),
        0
    );

    close(&menu, 1);
    assert!(gone(pids[1]));
    assert!(ended(pids[1]).unwrap().asked);
    count(&menu);
    assert_eq!(
        (
            active(&ui),
            ui.get_opened().row_data(1).unwrap().name.as_str()
        ),
        (vec![4, 5, 6, 7], "C")
    );
    close_all(&menu);
    assert!(pids.into_iter().all(gone));
}

#[test]
fn the_page_has_installed_apps_programs_and_no_empty_state() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    let app = |id: &str, name: &str| Installed {
        app: App {
            id: id.into(),
            name: name.into(),
        },
        icon: Image::default(),
    };
    set_installed(
        &menu,
        vec![app("tv.kodi.Kodi", "Kodi"), app("org.videolan.VLC", "VLC")],
    );
    set_programs(&ui, vec!["Mine".into()]);
    let names = || {
        ui.get_extra_apps()
            .iter()
            .map(|app| app.name.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(), ["Kodi", "VLC", "Mine"]);
    let kinds = TILES.with_borrow(|tiles| tiles.all(true));
    assert!(matches!(
        kinds[..],
        [
            Tile::Flatpak(_),
            Tile::Flatpak(_),
            Tile::Program(_),
            Tile::Store
        ]
    ));
    // The focus stays on a tile that is there, and an empty page leads Home.
    navigation::go(&ui, Page::Apps, 2);
    set_installed(&menu, Vec::new());
    assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Apps, 0));
    set_programs(&ui, Vec::new());
    assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Home, 3));
}

#[test]
fn one_installation_at_a_time_goes_on_behind_other_pages() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let (ui, apps) = (menu.global::<Ui>(), menu.global::<Apps>());
    let buttons = || {
        apps.get_buttons()
            .iter()
            .map(|text| text.to_string())
            .collect::<Vec<_>>()
    };
    let place = || (ui.get_page(), apps.get_chosen(), ui.get_focus_id());
    store::open(&menu);
    key(&ui, Key::DownArrow);
    key(&ui, Key::RightArrow);
    key(&ui, Key::Return);
    assert_eq!(place(), (Page::Store, 3, 20));
    assert_eq!(buttons(), [t("app.install"), t("back")]);
    assert!(!apps.get_working() && !crate::sleep::blocked(&menu));
    ui.invoke_activate(20);
    assert_eq!(buttons(), [t("app.stop"), t("back")]);
    assert!(apps.get_working() && crate::sleep::blocked(&menu));
    // A restart for an update asks first.
    ui.set_update_status("updates.ready".into());
    crate::updates::activate(&menu);
    assert_eq!(ui.get_page(), Page::Power);
    // So does one for Debian's updates, and the power button leads there too.
    store::open(&menu);
    ui.set_debian_status("debian.ready".into());
    crate::updates::debian::activate(&menu);
    assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, 2));
    store::open(&menu);
    ui.invoke_activate(3);
    crate::power_button::press(&menu);
    assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, 0));
    assert!(apps.get_working());
    store::open(&menu);
    ui.invoke_activate(0);
    assert_eq!(
        (buttons(), apps.get_text().as_str()),
        (vec![t("back").to_string()], t("app.busy"))
    );
    // Back closes the question, then the page.
    key(&ui, Key::Escape);
    assert_eq!(place(), (Page::Store, -1, 0));
    ui.invoke_activate(3);
    ui.invoke_activate(20);
    assert_eq!(apps.get_text(), t("app.stopped"));
    assert!(!apps.get_working());
    key(&ui, Key::Backspace);
    key(&ui, Key::Backspace);
    assert_eq!(ui.get_page(), Page::Apps);
}

#[test]
fn an_app_is_removed_only_after_a_second_question() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let (ui, apps) = (menu.global::<Ui>(), menu.global::<Apps>());
    let app = App {
        id: "org.videolan.VLC".into(),
        name: "VLC".into(),
    };
    set_installed(
        &menu,
        vec![Installed {
            app,
            icon: Image::default(),
        }],
    );
    store::open(&menu);
    assert_eq!(
        apps.get_store().row_data(0).unwrap().state,
        t("app.installed")
    );
    ui.invoke_activate(0);
    assert_eq!(apps.get_buttons().row_count(), 4);
    // Remove opens the question on Back, which leads to the app again.
    ui.invoke_activate(22);
    assert_eq!((ui.get_focus_id(), apps.get_buttons().row_count()), (20, 2));
    assert!(apps.get_text().contains("VLC"));
    ui.invoke_activate(20);
    assert_eq!((apps.get_chosen(), apps.get_buttons().row_count()), (0, 4));
    assert!(!apps.get_working());
    ui.invoke_activate(22);
    ui.invoke_activate(21);
    // One that is being removed is not stopped half way.
    assert!(apps.get_working());
    assert_eq!(
        (apps.get_buttons().row_count(), apps.get_percent()),
        (1, -1)
    );
}
