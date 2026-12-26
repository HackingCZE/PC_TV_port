//! Developer tools run under the session account. Only the SSH helper uses sudo.
mod apps;
mod commands;
mod control;
pub mod screen;
mod ssh;
use commands::apply;
use ssh::ssh;

use crate::{MenuWindow, Page, Ui, navigation, preferences, sites::Bookmark, t};
use rustix::process::{Pid, Signal, kill_process};
use slint::{ComponentHandle, Model};
use std::{
    cell::{Cell, RefCell},
    os::unix::process::ExitStatusExt,
    process::Command,
    rc::Rc,
};

pub use apps::program;
pub use control::{cli, listen};

pub fn title(s: &str) -> bool {
    !s.is_empty() && s == s.trim() && s.chars().count() <= 32 && !s.chars().any(char::is_control)
}

pub fn attach(menu: &MenuWindow, sites: Rc<RefCell<Vec<Bookmark>>>, writable: bool) {
    let ui = menu.global::<Ui>();
    let weak = menu.as_weak();
    ui.on_check_ssh(move || ssh(&weak.unwrap(), "status"));
    if ui.get_developer() {
        apps::load(&ui);
    }
    control::attach(menu, sites, writable);
}

/// OK on a row of About. Seven on the kernel unlock Developer settings. The
/// focus stays on the row, because more presses or the repeats of a held OK
/// would act on whatever came under it, such as the SSH switch.
pub fn tap(menu: &MenuWindow, id: i32) {
    let ui = menu.global::<Ui>();
    if !ui
        .get_about()
        .row_data(id as usize)
        .is_some_and(|row| row.caption == t("about.kernel"))
    {
        ui.set_unlock_count(0);
        menu.set_message("".into());
        return;
    }
    if !ui.get_developer() {
        let count = ui.get_unlock_count() + 1;
        ui.set_unlock_count(count);
        if count < 7 {
            menu.set_message(
                t("dev.steps")
                    .replace("{count}", &(7 - count).to_string())
                    .into(),
            );
            return;
        }
        ui.set_developer(true);
        preferences::changed(menu);
        if !menu.get_message().is_empty() {
            ui.set_developer(false);
            ui.set_unlock_count(0);
            return;
        }
        apps::load(&ui);
        listen(menu);
    }
    menu.set_message(t("dev.unlocked").into());
}

/// OK on SSH access in Security.
pub fn toggle_ssh(menu: &MenuWindow) {
    let on = menu.global::<Ui>().get_ssh_on();
    ssh(menu, if on { "disable" } else { "enable" });
}

pub fn activate(menu: &MenuWindow, option: i32) {
    let ui = menu.global::<Ui>();
    match option {
        0 if !ui.get_terminal_open() => {
            let path = "/opt/pctv/terminal.py";
            let mut command = Command::new("/usr/bin/python3");
            if std::path::Path::new(path).is_file() {
                command.arg(path);
            } else {
                command.args(["-c", include_str!("../../../../image/terminal.py")]);
            }
            open_terminal(menu, command);
        }
        1 => {
            crate::show_fps(&ui, !ui.get_fps_on());
            preferences::changed(menu);
        }
        _ => {}
    }
}

thread_local! {
    static TERMINAL: Cell<Option<Pid>> = const { Cell::new(None) };
}

fn open_terminal(menu: &MenuWindow, mut command: Command) {
    let Ok(mut child) = command.spawn() else {
        return menu.set_message(t("dev.failed").into());
    };
    TERMINAL.set(Some(Pid::from_child(&child)));
    menu.global::<Ui>().set_terminal_open(true);
    let weak = menu.as_weak();
    std::thread::spawn(move || {
        let status = child.wait();
        // `close_terminal` ends it with a signal, which is no failure.
        let closed = |s: std::process::ExitStatus| s.signal() == Some(Signal::TERM.as_raw());
        let failed = !status.is_ok_and(|s| s.success() || closed(s));
        let _ = weak.upgrade_in_event_loop(move |menu| terminal_ended(&menu, failed));
    });
}

fn terminal_ended(menu: &MenuWindow, failed: bool) {
    TERMINAL.set(None);
    let ui = menu.global::<Ui>();
    ui.set_terminal_open(false);
    // Going to sleep ends it too, which must not wake the TV.
    if !ui.get_asleep() {
        ui.invoke_activity();
    }
    navigation::go(&ui, Page::Home, 3);
    if failed {
        menu.set_message(t("dev.failed").into());
    }
}

/// Home on the phone. The terminal is a program of its own, which the phone's
/// keys do not reach. The shell ends with its window.
pub fn close_terminal() {
    if let Some(pid) = TERMINAL.get() {
        let _ = kill_process(pid, Signal::TERM);
    }
}

/// Ends the terminal and My apps, whose windows cover the menu's, before the
/// sign-in screen shows. Only the programs started here are known.
pub fn close_programs(menu: &MenuWindow) {
    close_terminal();
    crate::apps::end(menu);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Section, Spec};
    use slint::ModelRc;

    #[test]
    fn presses_after_the_unlock_change_nothing() {
        i_slint_backend_testing::init_no_event_loop();
        // The preview saves no preferences.
        let menu = crate::dashboard(true).unwrap();
        let ui = menu.global::<Ui>();
        let row = |caption: &str| Spec {
            caption: caption.into(),
            ..Default::default()
        };
        ui.set_about(ModelRc::from([row("other"), row(t("about.kernel"))]));
        navigation::go(&ui, Page::About, 1);
        let press = |times| (0..times).for_each(|_| ui.invoke_activate(ui.get_focus_id()));
        press(6);
        assert!(!ui.get_developer());
        // Another row starts the count again.
        ui.invoke_activate(0);
        press(6);
        assert!(!ui.get_developer());
        press(1);
        assert!(ui.get_developer());
        for _ in 0..8 {
            press(1);
            assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::About, 1));
            assert_eq!(menu.get_message(), t("dev.unlocked"));
            assert!(!ui.get_ssh_busy() && ui.get_ssh_message().is_empty());
        }
    }

    #[test]
    fn a_terminal_that_sleep_ends_does_not_wake_the_tv() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(false).unwrap();
        let ui = menu.global::<Ui>();
        // As the terminal leaves it: asked for at start and after waking, or off.
        for sign_in in [2, 0] {
            ui.set_sign_in(sign_in);
            navigation::go(&ui, Page::Settings, 10);
            ui.set_terminal_open(true);
            crate::sleep::start(&menu);
            terminal_ended(&menu, false);
            assert!(ui.get_asleep() && !ui.get_terminal_open());
            ui.invoke_activity();
            assert!(!ui.get_asleep());
            assert_eq!(ui.get_locked(), sign_in == 2);
            assert_eq!(
                (ui.get_page(), menu.get_message().as_str()),
                (Page::Home, "")
            );
            crate::signin::LOCKED.store(false, std::sync::atomic::Ordering::Relaxed);
            ui.set_locked(false);
        }
        // One that ends while the TV is awake counts as use.
        ui.set_terminal_open(true);
        ui.set_countdown(9);
        terminal_ended(&menu, true);
        assert_eq!(
            (ui.get_countdown(), menu.get_message()),
            (0, t("dev.failed").into())
        );
    }

    #[test]
    fn the_phone_only_closes_an_open_terminal() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(false).unwrap();
        menu.show().unwrap();
        let ui = menu.global::<Ui>();
        let phone = |url: &str, text: &str| crate::remote::input(&menu, url, text);
        ui.set_tiles(false);
        // Apps, one row down, has nothing under the pointer in the middle.
        ui.set_section(Section::Look);
        let row = navigation::row(&ui, Section::Look);
        navigation::go(&ui, Page::Settings, row);
        phone("/key/down", "");
        phone("/pointer/move?x=9&y=0", "");
        let state = || (ui.get_page(), ui.get_focus_id(), ui.get_cursor_x());
        let before = state();
        assert!(before.1 == row + 1 && before.2 > 0.5);

        let mut sleep = Command::new("sleep");
        sleep.arg("60");
        open_terminal(&menu, sleep);
        assert!(ui.get_terminal_open());
        let process = format!("/proc/{}", TERMINAL.get().unwrap().as_raw_nonzero());
        for url in [
            "/key/down",
            "/key/ok",
            "/key/back",
            "/pointer/move?x=9&y=0",
            "/pointer/click",
        ] {
            phone(url, "");
        }
        phone("/text", " ");
        assert_eq!(state(), before);
        assert!(std::path::Path::new(&process).exists());
        phone("/key/home", "");
        for _ in 0..100 {
            if !std::path::Path::new(&process).exists() {
                return menu.hide().unwrap();
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("the terminal still runs");
    }
}
