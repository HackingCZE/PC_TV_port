//! The button for Debian's own packages and Google Chrome in Settings →
//! Updates. Nothing here runs by itself: the button looks for updates, and a
//! question with their number and size comes before the installation. It shares
//! the progress screen and the notice with the updates of PC TV.
use super::{ROOT, notice, percentages, restart, system_old};
use crate::{MenuWindow, Ui, t};
use slint::ComponentHandle;
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// Runs as root without a password, see image/system.sh.
const HELPER: &str = "/opt/pctv/update-debian.sh";

/// What the button does depends on `Ui.debian-status`: empty or the outcome of
/// the last run, "debian.checking", "debian.new" while the question waits,
/// "debian.installing" or "debian.ready" for the restart.
pub fn activate(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    ui.set_debian_last(true);
    match ui.get_debian_status().as_str() {
        // The question waits while an app counts as in front, as one without a
        // window does until Home. This button is only pressed on the menu.
        "debian.new" => crate::apps::behind(window),
        "debian.checking" | "debian.installing" => {}
        "debian.ready" => restart(window),
        // The check for updates of PC TV offers to bring an old system part up
        // to date, and that brings the helper.
        _ if system_old(ROOT) => ui.set_debian_status("debian.outdated".into()),
        _ if !Path::new(HELPER).exists() => ui.set_debian_status("debian.missing".into()),
        _ => check(window),
    }
}

/// Whether PC TV's own update has to wait, so that neither takes the notice
/// or the progress screen from the other.
pub fn busy(ui: &Ui) -> bool {
    matches!(
        ui.get_debian_status().as_str(),
        "debian.checking" | "debian.new" | "debian.installing"
    )
}

/// The answer to the notice: the first button installs or restarts. After
/// Later the next press looks again, as the list may be old by then.
pub fn answer(window: &MenuWindow, choice: i32) {
    let ui = window.global::<Ui>();
    match (choice, ui.get_debian_status().as_str()) {
        (0, "debian.new") => install(window),
        (0, "debian.ready") => restart(window),
        (_, "debian.new") => ui.set_debian_status("".into()),
        _ => {}
    }
}

fn helper(step: &str) -> std::io::Result<Child> {
    // Its errors go to the log of tv-ui.
    Command::new("sudo")
        .args(["-n", HELPER, step])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
}

/// The reason behind the code that image/update-debian.sh ends with.
fn refused(code: Option<i32>) -> &'static str {
    match code {
        Some(3) => "debian.busy",
        Some(4) => "debian.network",
        Some(5) => "debian.space",
        _ => "debian.failed",
    }
}

/// The number of packages and the bytes to download.
fn found(output: &str) -> Option<(u32, u64)> {
    let (count, bytes) = output.trim().split_once(' ')?;
    Some((count.parse().ok()?, bytes.parse().ok()?))
}

fn check(window: &MenuWindow) {
    window
        .global::<Ui>()
        .set_debian_status("debian.checking".into());
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let result = helper("check")
            .and_then(|script| script.wait_with_output())
            .map_err(|_| None)
            .and_then(|output| match output.status.success() {
                true => found(&String::from_utf8_lossy(&output.stdout)).ok_or(None),
                false => Err(output.status.code()),
            });
        let _ = weak.upgrade_in_event_loop(move |window| checked(&window.global::<Ui>(), result));
    });
}

fn checked(ui: &Ui, result: Result<(u32, u64), Option<i32>>) {
    match result {
        Err(code) => ui.set_debian_status(refused(code).into()),
        Ok((0, _)) => ui.set_debian_status("debian.current".into()),
        Ok((count, bytes)) => {
            let text = t("debian.new")
                .replace("{count}", &count.to_string())
                .replace("{size}", &bytes.div_ceil(1_000_000).to_string());
            ui.set_debian_text(text.into());
            ui.set_debian_status("debian.new".into());
            ask(ui);
        }
    }
}

/// The notice of PC TV's updates with the question about Debian's.
fn ask(ui: &Ui) {
    notice::show(ui);
    ui.set_debian_asks(true);
}

fn progress(ui: &Ui, percent: u8) {
    let text = t("debian.percent").replace("{percent}", &percent.to_string());
    ui.set_update_percent(percent.into());
    ui.set_update_progress(text.into());
}

fn install(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    progress(&ui, 0);
    ui.set_debian_status("debian.installing".into());
    // Tests press the button, too, and never install anything.
    if cfg!(test) {
        return;
    }
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let result = helper("install").and_then(|mut script| {
            percentages(&mut script, |percent| {
                let _ = weak.upgrade_in_event_loop(move |window| {
                    progress(&window.global::<Ui>(), percent);
                });
            });
            script.wait()
        });
        let _ = weak.upgrade_in_event_loop(move |window| {
            let done = match result {
                Ok(status) if status.success() => Ok(()),
                Ok(status) => Err(status.code()),
                Err(_) => Err(None),
            };
            installed(&window.global::<Ui>(), done);
        });
    });
}

/// Asks for the restart, as a new kernel, driver or library is only in use
/// after it. A failure is said in Settings, where the installation began.
fn installed(ui: &Ui, done: Result<(), Option<i32>>) {
    ui.set_update_progress("".into());
    match done {
        Err(code) => ui.set_debian_status(refused(code).into()),
        Ok(()) => {
            ui.set_debian_status("debian.ready".into());
            ask(ui);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Media, Page, Section, navigation};
    use slint::platform::Key;

    #[test]
    fn system_updates_ask_before_they_install_and_before_the_restart() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(false).unwrap();
        let ui = menu.global::<Ui>();
        ui.set_section(Section::Updates);
        navigation::go(&ui, Page::Settings, 14);
        // Without the helper of an installed system the page says so.
        ui.invoke_activate(14);
        assert_eq!(ui.get_debian_status(), "debian.missing");
        checked(&ui, Ok((0, 0)));
        assert_eq!(ui.get_debian_status(), "debian.current");
        checked(&ui, Err(Some(4)));
        assert_eq!(ui.get_debian_status(), "debian.network");
        assert!(!ui.get_update_notice());

        // The question names the packages and rounds the size up. Later is
        // selected, and the next press looks again.
        checked(&ui, Ok((12, 45_000_001)));
        assert!(ui.get_update_notice() && ui.get_debian_asks());
        let note = ui.get_debian_note();
        assert!(note.contains("12") && note.contains("46 MB"), "{note}");
        notice::answer(&menu, ui.get_update_choice());
        assert!(!ui.get_update_notice() && !ui.get_updating());
        assert_eq!(ui.get_debian_status(), "");

        // The progress screen takes the keys and keeps the TV awake.
        checked(&ui, Ok((1, 1)));
        notice::answer(&menu, 0);
        assert!(ui.get_updating() && crate::sleep::blocked(&menu));
        let back: slint::SharedString = Key::Escape.into();
        assert!(notice::key(&menu, &back) && ui.get_updating());
        progress(&ui, 40);
        assert_eq!(ui.get_update_percent(), 40);
        installed(&ui, Err(Some(5)));
        assert_eq!(ui.get_debian_status(), "debian.space");
        assert!(!ui.get_updating() && !ui.get_update_notice());

        // Afterwards only the restart is asked for. It would stop a copy, which
        // the question of the Restart button says.
        installed(&ui, Ok(()));
        assert!(ui.get_update_notice() && !ui.get_updating());
        menu.global::<Media>().set_task("Copying 10 %".into());
        notice::answer(&menu, 0);
        assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, 2));

        // After Later the button still restarts, also once PC TV has looked for
        // its own update, about which the page then speaks.
        installed(&ui, Ok(()));
        notice::answer(&menu, 1);
        assert!(!ui.get_update_notice() && ui.get_debian_last());
        ui.set_update_status("updates.checking".into());
        crate::updates::activate(&menu);
        assert!(!ui.get_debian_last());
        assert_eq!(ui.get_debian_status(), "debian.ready");
        navigation::go(&ui, Page::Settings, 14);
        ui.invoke_activate(14);
        assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, 2));
    }

    #[test]
    fn an_app_behind_the_menu_neither_hides_the_question_nor_ends_unasked() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(false).unwrap();
        let ui = menu.global::<Ui>();
        ui.set_section(Section::Updates);
        crate::apps::tests::waiting(&menu, "A");
        navigation::go(&ui, Page::Settings, 14);
        checked(&ui, Ok((1, 1)));
        assert!(ui.get_app_front() && !ui.get_update_notice());
        ui.invoke_activate(14);
        assert!(ui.get_update_notice() && ui.get_extra_running() == 1);
        // The restart would close the app, which the Power page says.
        installed(&ui, Ok(()));
        assert!(ui.get_update_notice());
        notice::answer(&menu, 0);
        assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, 2));
        crate::apps::end(&menu);
    }

    #[test]
    fn updates_of_pc_tv_wait_for_the_ones_of_the_system() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(false).unwrap();
        let ui = menu.global::<Ui>();
        ui.set_update_status("updates.current".into());
        for status in ["debian.checking", "debian.new", "debian.installing"] {
            ui.set_debian_status(status.into());
            crate::updates::activate(&menu);
            assert_eq!(ui.get_update_status(), "updates.current");
            assert_eq!(ui.get_debian_status(), status);
        }
    }

    #[test]
    fn system_updates_are_right_of_the_check() {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(false).unwrap();
        let ui = menu.global::<Ui>();
        ui.set_section(Section::Updates);
        let press = |from: i32, key: Key| {
            navigation::go(&ui, Page::Settings, from);
            navigation::key(&menu, &slint::SharedString::from(key));
            ui.get_focus_id()
        };
        for (developer, below) in [(false, 11), (true, 12)] {
            ui.set_developer(developer);
            assert_eq!(press(10, Key::RightArrow), 14);
            assert_eq!(press(14, Key::LeftArrow), 10);
            // The first row, so Up leads to the list of sections.
            let list = navigation::row(&ui, Section::Updates);
            assert_eq!(press(14, Key::UpArrow), list);
            assert_eq!(press(14, Key::DownArrow), below);
        }
        assert_eq!(press(12, Key::UpArrow), 14);
    }

    /// Runs image/update-debian.sh without root. The programs it calls are
    /// stand-ins, which note their calls and fail as `broken` says. Returns the
    /// exit code, what it printed and the calls, without the common options.
    fn script(step: &str, broken: &str) -> (Option<i32>, String, String) {
        const FAKES: &str = r#"
            mkdir boot
            head -c 1000000 /dev/zero > boot/initrd.img-6.12.1
            [ "$BROKEN" = unprotected ] || echo 'APT {}' > 01autoremove
            printf '#!/bin/sh\n[ "$BROKEN" = running ] && echo 6.12.0-amd64 || echo 6.12.1-amd64\n' > uname
            cat > apt-get <<'X'
#!/bin/bash
args=" $* "
for option in Acquire::Retries=2 Acquire::http::Timeout=30 Acquire::https::Timeout=30 \
    Dpkg::Options::=--force-confdef Dpkg::Options::=--force-confold; do
    args=${args/ -o $option / }
done
echo "apt-get$args" | sed 's/ *$//' >> "$DIR/calls"
[ "$BROKEN" != busy ] || { echo "E: Could not get lock /var/lib/dpkg/lock-frontend"; exit 100; }
old="W: Some index files failed to download. They have been ignored, or old ones used instead."
# A second menu asks while this one is at work.
case "$BROKEN $args" in twice*update*) env -u PCTV_APART "$DIR/helper" check; echo "second: $?" >> "$DIR/calls" ;; esac
case "$BROKEN $args" in
    offline*update*) printf 'W: Failed to fetch http://deb.debian.org/debian/x\n%s\n' "$old" ;;
    *google*update*) printf 'E: Failed to fetch https://dl.google.com/linux/x\n%s\n' "$old"; exit 100 ;;
    download*download-only*) echo "E: Failed to fetch http://deb.debian.org/debian/x"; exit 100 ;;
    package*no-download*) echo "E: Sub-process /usr/bin/dpkg returned an error code (1)"; exit 100 ;;
    *autoremove*)
        echo "Remv linux-image-6.12.0-amd64 [6.12.0-1]"
        echo "Remv libneeded [1]" ;;
    *simulate*) [[ $BROKEN == none* ]] || printf 'Inst %s\nConf %s\n' libc6 libc6 linux-image-6.12.2-amd64 x ;;
    *print-uris*) [[ $BROKEN == none* ]] || printf "'http://deb.debian.org/%s.deb' %s.deb %s SHA256:x\n" a a 3000000 b b 45 ;;
    *Status-Fd=3*download-only*) printf 'dlstatus:1:0:x\ndlstatus:2:50.5:x\ndlstatus:2:100:x\n' >&3 ;;
    clean*clean*) echo "E: Could not get lock /var/cache/apt/archives/lock"; exit 100 ;;
    *Status-Fd=3*) printf 'pmstatus:libc6:20.0:x\npmstatus:libc6:amd64:60:1:x\npmstatus:dpkg-exec:100:x\n' >&3 ;;
esac
X
            printf '#!/bin/sh\necho "dpkg $*" >> "$DIR/calls"\n' > dpkg
            printf '#!/bin/sh\necho "installed libfine"\n[ "${BROKEN#none}" != "$BROKEN" ] || echo "half-configured libc6"\n' > dpkg-query
            cat > df <<'X'
#!/bin/sh
free=9000000
case "$BROKEN $2" in "disk /usr" | "boot $DIR/boot") free=62000 ;; esac
printf 'Filesystem 1024-blocks Used Available\nx 0 0 %s\n' "$free"
X
            printf '#!/bin/sh\n' > sleep
            chmod +x apt-get dpkg dpkg-query df sleep uname"#;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        let script = include_str!("../../../../image/update-debian.sh")
            .replace("PATH=/usr/sbin:", &format!("PATH={path}:/usr/sbin:"))
            .replace("/var/log/pctv-debian.log", &format!("{path}/log"))
            .replace("/etc/apt/apt.conf.d", path)
            .replace("boot=/boot", &format!("boot={path}/boot"));
        std::fs::write(dir.path().join("helper"), script).unwrap();
        let run = |args: &[&str]| {
            Command::new("bash")
                .args(args)
                .current_dir(path)
                .envs([("DIR", path), ("BROKEN", broken)])
                .output()
                .unwrap()
        };
        assert!(run(&["-c", FAKES]).status.success());
        assert!(run(&["-c", "chmod +x helper"]).status.success());
        let output = run(&["-c", &format!("./helper {step}")]);
        let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap_or_default();
        let printed = String::from_utf8(output.stdout).unwrap();
        (output.status.code(), printed, calls)
    }

    #[test]
    fn the_helper_only_looks_when_it_checks() {
        // libc6, which has an update and was left unfinished, counts once.
        let (code, printed, calls) = script("check", "");
        assert_eq!((code, printed.as_str()), (Some(0), "2 3000045\n"));
        assert_eq!(found(&printed), Some((2, 3_000_045)));
        assert_eq!(
            calls,
            "apt-get -y update\n\
            apt-get -y --simulate --fix-broken --with-new-pkgs --no-remove upgrade\n\
            apt-get -y -qq --print-uris --fix-broken --with-new-pkgs --no-remove upgrade\n"
        );
        assert_eq!(found(&script("check", "none").1), Some((0, 0)));
        // Without Chrome's server the rest is still updated.
        assert_eq!(script("check", "google").0, Some(0));
        // But then it is not known to be current.
        let (code, printed, _) = script("check", "none google");
        assert_eq!((refused(code), printed.as_str()), ("debian.network", ""));
        // A second run leaves the log of the first one alone.
        let (code, _, calls) = script("check", "twice");
        assert_eq!(code, Some(0));
        assert_eq!(calls.matches(" update\n").count(), 1);
        assert!(calls.contains("second: 3\n"), "{calls}");
        assert_eq!(refused(script("check", "offline").0), "debian.network");
        assert_eq!(refused(script("check", "busy").0), "debian.busy");
        for bad in ["", "upgrade", "install --allow-downgrades", "'check\n'"] {
            let (code, _, calls) = script(bad, "");
            assert_eq!((code, calls.as_str()), (Some(2), ""), "{bad:?}");
        }
    }

    #[test]
    fn the_helper_repairs_first_and_installs_only_what_is_on_the_disk() {
        const REPAIR: &str = "dpkg --force-confdef --force-confold --configure -a\n";
        let (code, printed, calls) = script("install", "");
        assert_eq!(
            (code, printed.as_str()),
            (Some(0), "0\n25\n50\n60\n80\n100\n")
        );
        assert!(calls.starts_with(REPAIR), "{calls}");
        // Only a kernel that apt itself gives up is removed.
        assert!(calls.contains("apt-get -y remove linux-image-6.12.0-amd64\n"));
        assert_eq!(calls.matches(" remove ").count(), 1);
        // Never the one that runs, and none where apt does not spare any.
        for broken in ["running", "unprotected"] {
            let (code, _, calls) = script("install", broken);
            assert_eq!(code, Some(0), "{broken}");
            assert!(!calls.contains(" remove "), "{calls}");
        }
        assert!(calls.ends_with(
            "apt-get -y -o APT::Status-Fd=3 --download-only --fix-broken --with-new-pkgs --no-remove upgrade\n\
            apt-get -y -o APT::Status-Fd=3 --no-download --fix-broken --with-new-pkgs --no-remove upgrade\n\
            apt-get clean\n"
        ), "{calls}");
        for (broken, reason) in [
            ("busy", "debian.busy"),
            ("disk", "debian.space"),
            ("boot", "debian.space"),
            ("download", "debian.network"),
        ] {
            let (code, _, calls) = script("install", broken);
            assert_eq!(refused(code), reason, "{broken}");
            assert!(!calls.contains("--no-download"), "{broken}");
        }
        // What is left to tidy up does not turn a success into a failure.
        assert_eq!(script("install", "clean").0, Some(0));
        // One package that fails leaves no other one half done.
        let (code, _, calls) = script("install", "package");
        assert_eq!(refused(code), "debian.failed");
        assert!(calls.ends_with(REPAIR));
    }

    /// Runs the part of image/system.sh that adds Debian's servers, twice.
    /// Returns the lines it added to `list`, with `more` in a .sources file.
    fn servers(list: &str, more: &str) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        let script = include_str!("../../../../image/system.sh");
        let start = script.find("sources=/etc").unwrap();
        let end = script.find("# Checks that every package").unwrap();
        let script = script[start..end]
            .replace("/etc/apt", path)
            .replace("/etc/os-release", &format!("{path}/release"));
        let folder = dir.path().join("sources.list.d");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("debian.sources"), more).unwrap();
        // apt does not read this one.
        std::fs::write(folder.join("a.bak"), "deb http://a/debian trixie main").unwrap();
        std::fs::write(dir.path().join("release"), "VERSION_CODENAME=trixie\n").unwrap();
        let file = dir.path().join("sources.list");
        std::fs::write(&file, list).unwrap();
        let run = || {
            let status = Command::new("bash").args(["-ec", &script]).status();
            assert!(status.unwrap().success());
            std::fs::read_to_string(&file).unwrap()
        };
        let once = run();
        assert_eq!(run(), once);
        // The lines that were there stay as they are.
        let added = once.strip_prefix(list).unwrap();
        added.lines().map(|line| line.to_owned()).collect()
    }

    #[test]
    fn debian_servers_are_added_only_where_they_are_missing() {
        let release = "deb http://deb.debian.org/debian trixie main non-free-firmware";
        let fixes = "deb http://deb.debian.org/debian trixie-updates main non-free-firmware";
        let added = servers("", "");
        assert_eq!(added.len(), 3);
        assert_eq!((added[0].as_str(), added[2].as_str()), (release, fixes));
        assert!(added[1].contains("/debian-security trixie-security main "));
        // The owner's last line may lack its end.
        let added = servers("deb http://a/x foo main", "");
        assert_eq!(added[..2], ["".to_owned(), release.to_owned()]);
        let list = "deb  [arch=amd64] https://a/debian/  trixie\tmain\n\
            deb http://a/debian-security trixie-security main\n";
        assert_eq!(servers(list, ""), [fixes]);
        for suites in ["trixie trixie-updates", "\n trixie\n trixie-updates"] {
            let more = format!("Suites: {suites}\n\nSuites: trixie-security\n");
            assert!(servers("", &more).is_empty(), "{more}");
        }
    }
}
