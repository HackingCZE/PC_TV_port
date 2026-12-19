use crate::{MenuWindow, Page, Ui, password, t};
use slint::ComponentHandle;
use std::process::{Command, Stdio};

pub(super) fn ssh(menu: &MenuWindow, action: &'static str) {
    const HELPER: &str = "/opt/pctv/ssh.sh";
    let ui = menu.global::<Ui>();
    if ui.get_ssh_busy() || !ui.get_developer() {
        return;
    }
    if !std::path::Path::new(HELPER).is_file() {
        ui.set_ssh_message("dev.unavailable".into());
        return;
    }
    ui.set_ssh_busy(true);
    ui.set_ssh_message("dev.wait".into());
    let weak = menu.as_weak();
    std::thread::spawn(move || {
        let status = Command::new("/usr/bin/sudo")
            .args(["-n", HELPER, action])
            .stdin(Stdio::null())
            .stderr(Stdio::inherit())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok());
        let addresses = if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|i| match i.ip() {
                std::net::IpAddr::V4(ip) if ip.is_private() => Some(format!("ssh tv@{ip}")),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("    ");
        let _ = weak.upgrade_in_event_loop(move |menu| {
            show(&menu, action, status.as_deref(), &addresses);
        });
    });
}

/// Shows what the helper printed, `None` when it failed. The helper does not
/// turn SSH on while the password is the default one, so the switch then leads
/// to the view that changes it.
fn show(menu: &MenuWindow, action: &str, status: Option<&str>, addresses: &str) {
    let ui = menu.global::<Ui>();
    ui.set_ssh_busy(false);
    let Some(status) = status else {
        ui.set_ssh_message("dev.error".into());
        return;
    };
    let on = status.starts_with("on ");
    let default = status.trim().ends_with("default");
    ui.set_ssh_on(on);
    ui.set_ssh_address(if on { addresses } else { "" }.into());
    let message = if default {
        "dev.password"
    } else if on && addresses.is_empty() {
        "dev.noip"
    } else {
        ""
    };
    ui.set_ssh_message(message.into());
    // Not once the user has left Developer (9) while the helper was running.
    if action == "enable" && default && ui.get_page() == Page::Settings && ui.get_section() == 9 {
        ui.set_section(8);
        password::open(&ui);
        password::refuse(&ui, t(message));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_password_leads_to_the_view_that_changes_it() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(true).unwrap();
        let ui = menu.global::<Ui>();
        let developer = || {
            ui.set_section(9);
            crate::navigation::go(&ui, Page::Settings, 10);
        };
        developer();
        // Opening Developer only reads the state.
        show(&menu, "status", Some("off default\n"), "");
        assert_eq!((ui.get_section(), ui.get_password_view()), (9, false));
        assert_eq!(ui.get_ssh_message(), "dev.password");
        show(&menu, "enable", Some("off default\n"), "");
        assert!(ui.get_password_view() && !ui.get_ssh_on());
        assert_eq!((ui.get_section(), ui.get_focus_id()), (8, 10));
        assert_eq!(
            (ui.get_setup_password(), ui.get_setup_note()),
            (3, t("dev.password").into())
        );
        // An answer that comes after the user has left changes no page.
        crate::navigation::go(&ui, Page::Home, 3);
        show(&menu, "enable", Some("off default\n"), "");
        assert_eq!((ui.get_page(), ui.get_password_view()), (Page::Home, false));
        developer();
        show(&menu, "enable", Some("on changed\n"), "ssh tv@192.168.1.5");
        assert!(ui.get_ssh_on() && ui.get_ssh_message().is_empty());
        assert_eq!((ui.get_section(), ui.get_password_view()), (9, false));
    }
}
