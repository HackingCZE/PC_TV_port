//! Checks GitHub for releases when asked and, unless switched off, by itself, see
//! updates/notice.rs. A release is installed only when asked. Git handles
//! private repositories through its credential helper.
pub mod debian;
pub mod notice;
pub mod trial;

use crate::i18n::t;
use crate::{Media, MenuWindow, Page, Ui, navigation};
use semver::Version;
use slint::ComponentHandle;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};

const ORIGIN: &str = "https://github.com/HackingCZE/PC_TV_port.git";

/// Downloads, verifies and stages a release for the next session.
const SCRIPT: &str = include_str!("../../../scripts/update.sh");

/// Brings the part that belongs to root, such as packages, to a version.
/// SCRIPT runs the copy in /opt/pctv, which sudo allows without a password.
const SYSTEM: &str = include_str!("../../../image/update-system.sh");
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The folder of that part.
const ROOT: &str = "/opt/pctv";

/// Systems installed before 0.2.2 do not have that copy yet, and older ones
/// than this version lack the helper for Debian's updates or the one that opens
/// partitions for Files. The run that brings them has to come from here and
/// needs the password. It writes system-version last, so without that it stopped
/// halfway, before sudo allows the others.
/// Without session.sh it is no system that PC TV's installer set up.
fn system_old(root: &str) -> bool {
    let has = |file: &str| Path::new(root).join(file).exists();
    let parts = [
        "update-system.sh",
        "update-debian.sh",
        "open-partition.sh",
        "system-version",
    ];
    has("session.sh") && !parts.into_iter().all(has)
}

/// `sudo tv-ui --system`, for a system whose password was changed.
pub fn system_by_hand() -> i32 {
    Command::new("bash")
        .args(["-c", SYSTEM, "update-system.sh", VERSION])
        .status()
        .ok()
        .and_then(|status| status.code())
        .unwrap_or(1)
}

fn latest(refs: &str) -> Option<Version> {
    refs.lines()
        .filter_map(|line| line.split_once("\trefs/tags/v"))
        .filter_map(|(_, tag)| Version::parse(tag).ok())
        .filter(|v| v.build.is_empty())
        .max()
}

fn fetch(git: &str) -> Option<String> {
    let output = Command::new("timeout")
        .args([
            "15",
            git,
            "ls-remote",
            "--refs",
            "--tags",
            ORIGIN,
            "refs/tags/v*",
        ])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("WSLENV", "GIT_TERMINAL_PROMPT/w:GCM_INTERACTIVE/w")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Calls `each` with every line of a script's output that is a number, the
/// percentage it has downloaded.
pub(crate) fn percentages(script: &mut Child, mut each: impl FnMut(u8)) {
    let Some(output) = script.stdout.take() else {
        return;
    };
    for line in BufReader::new(output).lines().map_while(|line| line.ok()) {
        if let Ok(percent) = line.trim().parse() {
            each(percent);
        }
    }
}

/// The button of the page checks first, then installs the version found, then
/// restarts the computer. The menu alone is not enough: new firmware and
/// system settings load at boot, and a Radeon drew nothing after it.
pub fn activate(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    if debian::busy(&ui) {
        return;
    }
    // The page says what became of the button pressed last. The one of the
    // system updates keeps the restart that waits.
    ui.set_debian_last(false);
    match ui.get_update_status().as_str() {
        "updates.checking" | "updates.installing" => {}
        "updates.new" | "updates.failed" => install(window),
        "updates.system" | "updates.system.failed" => system(window),
        "updates.ready" => restart(window),
        _ => check(window),
    }
}

fn restart(window: &MenuWindow) {
    let copying = !window.global::<Media>().get_task().is_empty();
    let ui = window.global::<Ui>();
    let installing = window.global::<crate::Apps>().get_working();
    if !copying && !installing && ui.get_extra_running() == 0 {
        return crate::sleep::request(window, "reboot", "power.failed");
    }
    // The question of the Restart button says that this would stop a copy or
    // the installation of an app, or close those from My apps.
    // The notice can come over Files, whose own question about the copy must
    // not stay open behind this one.
    if crate::media::handles(&ui) {
        window.global::<Media>().invoke_leave();
    }
    navigation::go(&ui, Page::Power, 2);
}

fn install(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    let version = ui.get_latest().to_string();
    let progress = move |ui: &Ui, version: &str, percent: u8| {
        let text = match percent {
            100.. => t("updates.finish").into(),
            _ => t("updates.percent")
                .replace("{version}", version)
                .replace("{percent}", &percent.to_string()),
        };
        ui.set_update_percent(percent.into());
        ui.set_update_progress(text.into());
    };
    ui.set_update_status("updates.installing".into());
    progress(&ui, &version, 0);
    let weak = window.as_weak();
    std::thread::spawn(move || {
        // The script's errors go to the log of tv-ui.
        let done = Command::new("bash")
            .args(["-c", SCRIPT, "update.sh", &format!("v{version}")])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .and_then(|mut script| {
                percentages(&mut script, |percent| {
                    let version = version.clone();
                    let _ = weak.upgrade_in_event_loop(move |window| {
                        progress(&window.global::<Ui>(), &version, percent);
                    });
                });
                script.wait()
            })
            .is_ok_and(|status| status.success());
        let _ = weak.upgrade_in_event_loop(move |window| {
            let ui = window.global::<Ui>();
            ui.set_update_progress("".into());
            ui.set_update_status(
                if done {
                    "updates.ready"
                } else {
                    "updates.failed"
                }
                .into(),
            );
            // Asks for the restart, or whether to try again.
            notice::show(&ui);
        });
    });
}

/// Works with the password of the installation only. Otherwise the page shows
/// the command for `system_by_hand`.
fn system(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    // Its download has no percentage.
    ui.set_update_percent(100);
    ui.set_update_status("updates.installing".into());
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let done = Command::new("sudo")
            .args(["-S", "-k", "-p", "", "bash", "-c", SYSTEM])
            .args(["update-system.sh", VERSION])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .and_then(|mut sudo| {
                if let Some(mut input) = sudo.stdin.take() {
                    let _ = writeln!(input, "{}", crate::password::DEFAULT);
                }
                sudo.wait()
            })
            .is_ok_and(|status| status.success());
        // A release without these files must not ask for one restart after
        // another.
        let done = done && !system_old(ROOT);
        let _ = weak.upgrade_in_event_loop(move |window| {
            let status = if done {
                "updates.ready"
            } else {
                "updates.system.failed"
            };
            window.global::<Ui>().set_update_status(status.into());
        });
    });
}

#[test]
fn a_restart_for_an_update_asks_first_while_files_are_copied() {
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    ui.set_update_status("updates.ready".into());
    activate(&menu);
    assert_eq!(ui.get_page(), Page::Home);
    menu.global::<Media>().set_task("Copying 10 %".into());
    activate(&menu);
    // Restart has the focus and waits for OK.
    assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, 2));
    // Asked over Files, those stay open as with Home.
    navigation::go(&ui, Page::Home, 3);
    menu.invoke_launch(3);
    assert!(crate::media::handles(&ui));
    activate(&menu);
    assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Power, 2));
    assert_eq!(slint::Model::row_data(&ui.get_active(), 0), Some(3));
}

fn installed() -> Version {
    Version::parse(VERSION).unwrap()
}

/// The newest version published, None when GitHub could not be asked.
pub fn available() -> Option<Option<Version>> {
    let refs = fetch("git")
        .or_else(|| std::env::var_os("WSL_DISTRO_NAME").and_then(|_| fetch("git.exe")));
    refs.map(|s| latest(&s))
}

fn check(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    ui.set_update_status("updates.checking".into());
    ui.set_latest("".into());
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let result = available();
        let _ = weak.upgrade_in_event_loop(move |window| {
            let ui = window.global::<Ui>();
            let status = match result {
                None => "updates.error",
                Some(None) => "updates.none",
                Some(Some(version)) => {
                    ui.set_latest(version.to_string().into());
                    if version > installed() {
                        "updates.new"
                    } else if system_old(ROOT) {
                        "updates.system"
                    } else {
                        "updates.current"
                    }
                }
            };
            ui.set_update_status(status.into());
        });
    });
}

#[test]
fn an_old_system_part_is_told_from_no_installed_system() {
    let dir = tempfile::tempdir().unwrap();
    let old = || system_old(dir.path().to_str().unwrap());
    let add = |file: &str| std::fs::write(dir.path().join(file), "").unwrap();
    assert!(!old());
    add("session.sh");
    assert!(old());
    add("update-system.sh");
    assert!(old());
    add("update-debian.sh");
    assert!(old());
    add("open-partition.sh");
    // The packages could not be downloaded, so it stopped halfway.
    assert!(old());
    add("system-version");
    assert!(!old());
}

#[test]
fn update_tags_sort_numerically_and_ignore_other_refs() {
    let tags = "a\trefs/tags/v0.1.0-alpha.2\nb\trefs/tags/v0.1.0-alpha.10\nc\trefs/tags/vbad\nd\trefs/heads/v9.0.0";
    assert_eq!(latest(tags).unwrap().to_string(), "0.1.0-alpha.10");
    assert_eq!(
        latest(&format!("{tags}\ne\trefs/tags/v0.1.0"))
            .unwrap()
            .to_string(),
        "0.1.0"
    );
    assert!(latest("").is_none());
}

/// Serves releases to the real script. Only one whose checksum fits and that
/// runs as the version asked for may replace the one in use.
#[test]
fn update_script_keeps_the_version_in_use_unless_the_new_one_works() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let shell = |script: &str, args: &[&str], releases: &str| {
        Command::new("bash")
            .args(["-c", script, "update.sh"])
            .args(args)
            .current_dir(dir.path())
            .env("XDG_DATA_HOME", &data)
            .env("PC_TV_RELEASES", releases)
            .stderr(Stdio::null())
            .output()
            .unwrap()
    };
    // Each release is a tv-ui that prints a version: the right one, another
    // one, and the right one changed after its checksum was made.
    let make = r#"for r in 1.0.0=1.0.0 2.0.0=1.9.0 3.0.0=3.0.0 4.0.0=4.0.0; do
        v=${r%=*} f=pc-tv-${r%=*}-amd64.tar.gz; mkdir -p "v$v"; cd "v$v"
        printf '#!/bin/sh\necho %s\n' "${r#*=}" > tv-ui; chmod +x tv-ui; cp tv-ui tv-service
        tar -czf "$f" tv-ui tv-service; sha256sum "$f" > "$f.sha256"; cd ..
    done; echo >> v3.0.0/pc-tv-3.0.0-amd64.tar.gz"#;
    assert!(shell(make, &[], "").status.success());
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let releases = format!("http://{}", server.server_addr());
    let files = dir.path().to_owned();
    std::thread::spawn(move || {
        for request in server.incoming_requests() {
            let file = std::fs::File::open(files.join(&request.url()[1..]));
            let _ = match file {
                Ok(file) => request.respond(tiny_http::Response::from_file(file)),
                Err(_) => request.respond(tiny_http::Response::empty(404)),
            };
        }
    });
    let in_use = || {
        let ui = data.join("pc-tv-port/current/tv-ui");
        let output = Command::new(ui).output().unwrap().stdout;
        String::from_utf8(output).unwrap().trim().to_owned()
    };
    let update = |tag: &str| shell(SCRIPT, &[tag], &releases);
    let first = update("v1.0.0");
    assert!(first.status.success());
    assert!(String::from_utf8_lossy(&first.stdout).contains("100\n"));
    assert_eq!(in_use(), "1.0.0");
    for broken in ["v2.0.0", "v3.0.0", "v9.0.0", "v1", "../v1.0.0"] {
        assert!(!update(broken).status.success(), "{broken}");
        assert_eq!(in_use(), "1.0.0", "{broken}");
    }
    assert!(update("v4.0.0").status.success());
    assert_eq!(in_use(), "4.0.0");
    // The one before stays, and nothing of the refused ones.
    let kept = std::fs::read_dir(data.join("pc-tv-port/releases")).unwrap();
    assert_eq!(kept.count(), 2);
    // 1.0.0 never proved itself, so 4.0.0 has no way back to it. Once 4.0.0
    // has, it is the way back and stays through two updates that have not.
    let file = |name: &str| data.join("pc-tv-port").join(name);
    let trial = || std::fs::read_to_string(file("trial")).unwrap();
    assert!(trial().starts_with("v4.0.0.") && trial().ends_with(" 0 \n"));
    std::fs::remove_file(file("trial")).unwrap();
    for _ in 0..2 {
        assert!(update("v1.0.0").status.success());
        let back = trial().split_whitespace().nth(2).unwrap().to_owned();
        assert!(back.starts_with("v4.0.0."));
        assert!(file("releases").join(back).join("tv-ui").exists());
    }
}

/// Anyone in the session may run this script as root, so nothing but a version
/// may reach it.
#[test]
fn system_script_takes_only_a_version() {
    for bad in ["", "v1.0.0", "1.0", "1.0.0/../x", "1.0.0;id", "1.0.0\n2"] {
        let status = Command::new("bash")
            .args(["-c", SYSTEM, "update-system.sh", bad])
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(2), "{bad:?}");
    }
}

#[test]
#[ignore = "Read version tags from the project repository"]
fn github_version_check() {
    let refs = fetch("git")
        .or_else(|| fetch("git.exe"))
        .expect("GitHub repository access");
    eprintln!("Latest release tag: {:?}", latest(&refs));
}
