//! The button for Debian's own packages and Google Chrome in Settings →
//! Updates. Nothing here runs by itself: the button looks for updates, and a
//! question with their number and size comes before the installation. It shares
//! the progress screen and the notice with the updates of PC TV.
use super::{notice, percentages, restart};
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
    match ui.get_debian_status().as_str() {
        "debian.checking" | "debian.new" | "debian.installing" => {}
        "debian.ready" => restart(window),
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
