//! Explicit checks only. Git handles private repositories through its credential helper.
use crate::{MenuWindow, Ui};
use semver::Version;
use slint::ComponentHandle;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

const ORIGIN: &str = "https://github.com/HackingCZE/PC_TV_port.git";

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

pub fn check(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    if ui.get_update_status() == "updates.checking" {
        return;
    }
    ui.set_update_status("updates.checking".into());
    ui.set_latest("".into());
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let refs = fetch("git")
            .or_else(|| std::env::var_os("WSL_DISTRO_NAME").and_then(|_| fetch("git.exe")));
        let result = refs.map(|s| latest(&s));
        let _ = weak.upgrade_in_event_loop(move |window| {
            let ui = window.global::<Ui>();
            let status = match result {
                None => "updates.error",
                Some(None) => "updates.none",
                Some(Some(version)) => {
                    ui.set_latest(version.to_string().into());
                    if version > Version::parse(env!("CARGO_PKG_VERSION")).unwrap() {
                        "updates.new"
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

#[test]
#[ignore = "Read version tags from the project repository"]
fn github_version_check() {
    let refs = fetch("git")
        .or_else(|| fetch("git.exe"))
        .expect("GitHub repository access");
    eprintln!("Latest release tag: {:?}", latest(&refs));
}
