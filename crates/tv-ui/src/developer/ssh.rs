use crate::{MenuWindow, Page, Section, Ui, password, t};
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
    // Not once the user has left the row for another view or section while the
    // helper was running.
    let here = ui.get_page() == Page::Settings
        && ui.get_section() == Section::Security
        && !ui.get_password_view()
        && !ui.get_sign_in_view();
    if action == "enable" && default && here {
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
        let security = || {
            ui.set_section(Section::Security);
            crate::navigation::go(&ui, Page::Settings, 10);
        };
        security();
        // Opening Security only reads the state.
        show(&menu, "status", Some("off default\n"), "");
        assert_eq!(
            (ui.get_section(), ui.get_password_view()),
            (Section::Security, false)
        );
        assert_eq!(ui.get_ssh_message(), "dev.password");
        show(&menu, "enable", Some("off default\n"), "");
        assert!(ui.get_password_view() && !ui.get_ssh_on());
        assert_eq!(
            (ui.get_section(), ui.get_focus_id()),
            (Section::Security, 10)
        );
        assert_eq!(
            (ui.get_setup_password(), ui.get_setup_note()),
            (3, t("dev.password").into())
        );
        // An answer that comes after the user has left changes no page.
        crate::navigation::go(&ui, Page::Home, 3);
        show(&menu, "enable", Some("off default\n"), "");
        assert_eq!((ui.get_page(), ui.get_password_view()), (Page::Home, false));
        security();
        show(&menu, "enable", Some("on changed\n"), "ssh tv@192.168.1.5");
        assert!(ui.get_ssh_on() && ui.get_ssh_message().is_empty());
        assert_eq!(
            (ui.get_section(), ui.get_password_view()),
            (Section::Security, false)
        );
    }

    /// Runs image/ssh.sh without root. The programs it calls are fakes in
    /// `dir`, which note their calls, and `dir` stands for /etc/ssh as well.
    /// Returns what the script printed, `None` when it failed, and the calls.
    fn helper(action: &str, password: &str, broken: &str) -> (Option<String>, String) {
        const FAKES: &str = r#"
            cat > getent <<'X'
#!/bin/sh
perl -e 'print "tv:", crypt($ENV{PASSWORD}, q($6$salt)), ":1:\n"'
X
            cat > apt-get <<'X'
#!/bin/sh
echo "apt-get $*, $(grep -c '^AllowUsers tv@10' "$DIR/sshd_config.d/00-pctv.conf")" >> "$DIR/calls"
[ "$1" != "$BROKEN" ]
X
            cat > systemctl <<'X'
#!/bin/sh
[ "$1" = is-active ] || [ "$1" = cat ] || echo "systemctl $*" >> "$DIR/calls"
case "$1" in
    is-active) [ -e "$DIR/on" ] ;;
    enable) [ "$BROKEN" != start ] && touch "$DIR/on" ;;
esac
X
            chmod +x getent apt-get systemctl"#;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        let script = include_str!("../../../../image/ssh.sh")
            .replace("PATH=/usr/sbin:", &format!("PATH={path}:/usr/sbin:"))
            .replace("/usr/sbin/sshd", &format!("{path}/sshd"))
            .replace("/etc/ssh/", &format!("{path}/"));
        let run = |code: &str| {
            Command::new("sh")
                .args(["-c", code, "ssh.sh", action])
                .current_dir(path)
                .envs([("DIR", path), ("PASSWORD", password), ("BROKEN", broken)])
                .output()
                .unwrap()
        };
        assert!(run(FAKES).status.success());
        let output = run(&script);
        let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap_or_default();
        let printed = String::from_utf8(output.stdout).unwrap();
        (output.status.success().then_some(printed), calls)
    }

    #[test]
    fn the_helper_refuses_the_default_password_and_undoes_a_failed_start() {
        let refused = (Some("off default\n".to_owned()), String::new());
        assert_eq!(helper("enable", "pctv", ""), refused);

        // The restriction is there before the package starts the server.
        let installed = "apt-get update, 1\n\
            apt-get install -y --no-install-recommends -o DPkg::Lock::Timeout=60 openssh-server, 1\n";
        let started = "systemctl enable --now ssh.service\n";
        let stopped = "systemctl disable --now ssh.socket\nsystemctl disable --now ssh.service\n";
        let on = Some("on changed\n".to_owned());
        let calls = format!("{installed}{started}");
        assert_eq!(helper("enable", "other", "update"), (on, calls));
        let calls = format!("{installed}{stopped}");
        assert_eq!(helper("enable", "other", "install"), (None, calls));
        let calls = format!("{installed}{started}{stopped}");
        assert_eq!(helper("enable", "other", "start"), (None, calls));
    }
}
