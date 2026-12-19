//! Developer tools run under the session account. Only the SSH helper uses sudo.
mod apps;
mod commands;
mod control;
mod ssh;
use commands::apply;
use ssh::ssh;

use crate::{MenuWindow, Page, Ui, navigation, preferences, sites::Bookmark, t};
use slint::{ComponentHandle, Model};
use std::{cell::RefCell, process::Command, rc::Rc};

pub use apps::launch;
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

pub fn activate(menu: &MenuWindow, option: i32) {
    let ui = menu.global::<Ui>();
    match option {
        0 => ssh(menu, if ui.get_ssh_on() { "disable" } else { "enable" }),
        1 if !ui.get_terminal_open() => {
            let path = "/opt/pctv/terminal.py";
            let mut command = Command::new("/usr/bin/python3");
            if std::path::Path::new(path).is_file() {
                command.arg(path);
            } else {
                command.args(["-c", include_str!("../../../../image/terminal.py")]);
            }
            ui.set_terminal_open(true);
            let weak = menu.as_weak();
            std::thread::spawn(move || {
                let success = command.status().is_ok_and(|s| s.success());
                let _ = weak.upgrade_in_event_loop(move |menu| {
                    let ui = menu.global::<Ui>();
                    ui.set_terminal_open(false);
                    ui.invoke_activity();
                    navigation::go(&ui, Page::Home, 3);
                    if !success {
                        menu.set_message(t("dev.failed").into());
                    }
                });
            });
        }
        2 => {
            crate::show_fps(&ui, !ui.get_fps_on());
            preferences::changed(menu);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Spec;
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
}
