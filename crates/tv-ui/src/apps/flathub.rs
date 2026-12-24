//! Apps from Flathub through Debian's `flatpak`, for this user alone and
//! without root. Every program gets its arguments as a list, no shell reads
//! them, and only what `valid` lets through is passed as an app.
use rustix::process::{Pid, Signal, kill_process};
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

pub const FLATPAK: &str = "/usr/bin/flatpak";
const REMOTE: &str = "https://dl.flathub.org/repo/flathub.flatpakrepo";

/// An app that PC TV offers. The list ships with it as catalog.json. The sizes
/// are in MB, as flathub.org gave them in December 2026. `shared` is the
/// runtime, which apps with the same one have in common.
#[derive(serde::Deserialize)]
pub struct Offer {
    pub id: String,
    pub name: String,
    /// The ID of its description among the translations.
    pub about: String,
    pub download: u64,
    pub installed: u64,
    pub runtime: String,
    pub shared: u64,
}

pub fn offers() -> Vec<Offer> {
    serde_json::from_str(include_str!("catalog.json")).expect("catalog.json is part of PC TV")
}

/// Whether this is the ID of an app as Flatpak defines it: at least three parts
/// with dots between them, each of letters, digits, `_` and `-` and none
/// starting with a digit or a `-`. So it is never an option or a path.
pub fn valid(id: &str) -> bool {
    let part = |part: &str| {
        part.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
    };
    id.len() <= 255 && id.split('.').count() >= 3 && id.split('.').all(part)
}

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
}

pub const LIST: [&str; 4] = ["list", "--user", "--app", "--columns=application,name"];

/// The apps in the output of `flatpak list`, which has a tab between columns.
/// Anything else in it, such as a heading, has no valid ID.
pub fn listed(output: &str) -> Vec<App> {
    let mut apps: Vec<App> = output
        .lines()
        .filter_map(|line| {
            let (id, name) = line.split_once('\t').unwrap_or((line, ""));
            let (id, name) = (id.trim(), name.trim());
            let name: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
            valid(id).then(|| App {
                name: if name.is_empty() { id.into() } else { name },
                id: id.into(),
            })
        })
        .collect();
    apps.sort_by_key(|app| app.name.to_lowercase());
    // One that is installed in two versions starts as one.
    apps.dedup_by(|a, b| a.id == b.id);
    apps
}

/// The percentage of the whole in a line of progress such as
/// `Installing 2/3… ██████  45%  1.2 MB/s`. Each part, the shared ones and the
/// app, counts the same. Without parts there is only one.
pub fn progress(line: &str) -> Option<u8> {
    let number = |text: &str| -> Option<u32> { text.parse().ok() };
    let words = || line.split_whitespace();
    let percent = words()
        .find_map(|word| number(word.strip_suffix('%')?))?
        .min(100);
    let digits = |text: &str| {
        text.trim_end_matches(|c: char| !c.is_ascii_digit())
            .to_owned()
    };
    let (part, parts) = words()
        .find_map(|word| {
            let (part, parts) = word.split_once('/')?;
            Some((number(part)?, number(&digits(parts))?))
        })
        .filter(|(part, parts)| (1..=*parts).contains(part))
        .unwrap_or((1, 1));
    Some((((part - 1) * 100 + percent) / parts) as u8)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fault {
    Offline,
    Full,
    Stopped,
    Other,
}

/// Why flatpak failed, from its English messages.
pub fn fault(errors: &str) -> Fault {
    let errors = errors.to_lowercase();
    let has = |signs: &[&str]| signs.iter().any(|sign| errors.contains(sign));
    if has(&["not enough disk space", "no space left", "min-free-space"]) {
        Fault::Full
    } else if has(&[
        "could not resolve",
        "couldn't resolve",
        "could not connect",
        "couldn't connect",
        "failed to connect",
        "network is unreachable",
        "timeout was reached",
        "timed out",
        "unable to load summary",
        "can't load uri",
    ]) {
        Fault::Offline
    } else {
        Fault::Other
    }
}
