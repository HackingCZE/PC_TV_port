use crate::{MenuWindow, Ui};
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
            let ui = menu.global::<Ui>();
            ui.set_ssh_busy(false);
            let Some(status) = status else {
                ui.set_ssh_message("dev.error".into());
                return;
            };
            let on = status.starts_with("on ");
            ui.set_ssh_on(on);
            ui.set_ssh_address(if on { addresses.as_str() } else { "" }.into());
            let message = if status.trim().ends_with("default") {
                "dev.password"
            } else if on && addresses.is_empty() {
                "dev.noip"
            } else {
                ""
            };
            ui.set_ssh_message(message.into());
        });
    });
}
