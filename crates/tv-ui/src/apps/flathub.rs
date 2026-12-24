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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Task {
    Install,
    Update,
    Remove,
}

/// Flathub's address is only given to flatpak right before the first
/// installation. Later ones find it there and change nothing.
fn steps(task: Task, id: &str) -> Vec<Vec<&str>> {
    let app = |verb, from: &[&'static str]| {
        let mut args = vec![verb, "--user", "--assumeyes", "--app"];
        args.extend(from);
        args.push(id);
        args
    };
    match task {
        Task::Install => vec![
            vec!["remote-add", "--user", "--if-not-exists", "flathub", REMOTE],
            app("install", &["flathub"]),
        ],
        Task::Update => vec![app("update", &[])],
        Task::Remove => vec![app("uninstall", &[])],
    }
}

/// Starts the app, which ends with PC TV, as no menu would lead back from it.
pub fn start(id: &str) -> Command {
    let mut command = Command::new(FLATPAK);
    command.args(["run", "--user", "--die-with-parent", id]);
    command
}

/// The way to stop a task from another thread.
#[derive(Default)]
pub struct Stop(Mutex<(bool, Option<Pid>)>);

impl Stop {
    pub fn now(&self) {
        let mut state = self.0.lock().unwrap();
        state.0 = true;
        if let Some(pid) = state.1 {
            let _ = kill_process(pid, Signal::TERM);
        }
    }

    fn asked(&self) -> bool {
        self.0.lock().unwrap().0
    }
}

/// Runs flatpak and gives each percentage it prints to `each`.
fn call(program: &Path, args: &[&str], stop: &Stop, each: &mut dyn FnMut(u8)) -> Result<(), Fault> {
    let failed = |_| Fault::Other;
    // A file, as a full pipe that nobody reads would hold flatpak up.
    let mut errors = tempfile::tempfile().map_err(failed)?;
    let mut child = {
        let mut state = stop.0.lock().unwrap();
        if state.0 {
            return Err(Fault::Stopped);
        }
        let child = Command::new(program)
            .args(args)
            .env("LC_ALL", "C.UTF-8")
            .env_remove("LANGUAGE")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(errors.try_clone().map_err(failed)?)
            .spawn()
            .map_err(failed)?;
        state.1 = Some(Pid::from_child(&child));
        child
    };
    // Some versions end a line of progress with \r, others with \n.
    let mut line = Vec::new();
    for byte in BufReader::new(child.stdout.take().unwrap())
        .bytes()
        .map_while(Result::ok)
    {
        if !matches!(byte, b'\r' | b'\n') {
            line.push(byte);
        } else if let Some(percent) = progress(&String::from_utf8_lossy(&std::mem::take(&mut line)))
        {
            each(percent);
        }
    }
    // Before the wait, after which the number can belong to another program.
    stop.0.lock().unwrap().1 = None;
    let done = child.wait().is_ok_and(|status| status.success());
    if done {
        return Ok(());
    }
    if stop.asked() {
        return Err(Fault::Stopped);
    }
    let mut text = String::new();
    let _ = errors
        .rewind()
        .and_then(|()| errors.read_to_string(&mut text));
    // For the log of tv-ui.
    eprintln!("flatpak {}: {}", args.join(" "), text.trim());
    Err(fault(&text))
}

/// Installs, updates or removes an app. Shared parts that no app needs any more
/// go as well, also those that a stopped installation has already brought.
pub fn work(
    program: &Path,
    task: Task,
    id: &str,
    stop: &Stop,
    each: &mut dyn FnMut(u8),
) -> Result<(), Fault> {
    if !valid(id) {
        return Err(Fault::Other);
    }
    let steps = steps(task, id);
    let done = steps
        .iter()
        .try_for_each(|args| call(program, args, stop, each));
    if task == Task::Remove || (task == Task::Install && done.is_err()) {
        let unused = ["uninstall", "--user", "--assumeyes", "--unused"];
        let _ = call(program, &unused, &Stop::default(), &mut |_| {});
    }
    done
}

/// Flatpak's folder for this user.
fn folder() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .map(|path| path.join("flatpak"))
}

/// What the app needs on the disk, in MB. The shared part comes with drivers
/// and codecs of its own, which flathub.org does not count. That is a guess.
fn needed(offer: &Offer, shared: bool) -> u64 {
    offer.download + offer.installed + if shared { 0 } else { offer.shared + 700 }
}

/// How many MB the app needs if the disk has less than that.
pub fn lacking(offer: &Offer) -> Option<u64> {
    let runtime = folder().is_some_and(|dir| dir.join("runtime").join(&offer.runtime).exists());
    let home = std::env::var_os("HOME")?;
    let disk = rustix::fs::statvfs(&home).ok()?;
    let needed = needed(offer, runtime);
    (disk.f_bavail * disk.f_frsize / 1_000_000 < needed).then_some(needed)
}

pub fn size(mb: u64) -> String {
    if mb < 1000 {
        format!("{mb} MB")
    } else {
        format!("{}.{} GB", mb / 1000, mb % 1000 / 100)
    }
}

/// The picture of an installed app, if it has one that is not a drawing (SVG).
pub fn icon(id: &str) -> Option<image::RgbaImage> {
    let app = folder()?.join("app").join(id).join("current/active");
    let sizes = ["256x256", "128x128", "512x512"];
    let own = sizes.map(|size| format!("export/share/icons/hicolor/{size}/apps/{id}.png"));
    let store = format!("files/share/app-info/icons/flatpak/128x128/{id}.png");
    let file = own
        .into_iter()
        .chain([store])
        .find_map(|path| File::open(app.join(path)).ok())?;
    let mut bytes = Vec::new();
    file.take(4_000_000).read_to_end(&mut bytes).ok()?;
    crate::icons::bitmap(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_id_of_an_app_reaches_flatpak() {
        for id in [
            "org.videolan.VLC",
            "com.moonlight_stream.Moonlight",
            "org.a.b-c",
            "a.b.c.d",
        ] {
            assert!(valid(id), "{id}");
        }
        for id in [
            "",
            "VLC",
            "org.VLC",
            "--user",
            "-y.b.c",
            "org..VLC",
            ".a.b.c",
            "org.videolan.VLC ",
            "org.videolan.VLC;id",
            "org.videolan.$(id)",
            "org.1a.b",
            "../../a.b.c",
            "org.a/b.c",
            "org.a.b//stable",
            "org.a.é",
            "org.a.b\n",
        ] {
            assert!(!valid(id), "{id:?}");
            let none = Path::new("/nonexistent");
            assert_eq!(
                work(none, Task::Install, id, &Stop::default(), &mut |_| {}),
                Err(Fault::Other)
            );
        }
        assert!(!valid(&format!("org.a.{}", "b".repeat(255))));
        assert!(steps(Task::Install, "a.b.c")[1].ends_with(&["flathub", "a.b.c"]));
        for task in [Task::Update, Task::Remove] {
            assert!(
                steps(task, "a.b.c")
                    .iter()
                    .all(|args| args[0] != "remote-add")
            );
        }
    }

    #[test]
    fn the_offers_are_valid_and_described() {
        let offers = offers();
        assert!((6..=10).contains(&offers.len()));
        for offer in &offers {
            assert!(valid(&offer.id), "{}", offer.id);
            assert_eq!(
                offers.iter().filter(|other| other.id == offer.id).count(),
                1
            );
            assert_ne!(crate::t(&offer.about), offer.about);
            assert!(offer.download > 0 && offer.installed >= offer.download && offer.shared > 0);
            assert_eq!(offer.runtime.split('/').count(), 3);
        }
        let vlc = &offers[0];
        assert_eq!((needed(vlc, true), needed(vlc, false)), (208, 1894));
        assert_eq!(
            [size(58), size(999), size(1894)],
            ["58 MB", "999 MB", "1.8 GB"]
        );
    }

    #[test]
    fn installed_apps_come_from_the_list() {
        let output = "Application ID\tName\norg.videolan.VLC\tVLC\ntv.kodi.Kodi\tKodi\n\
            org.a.b\t\nnot an app\tX\norg.videolan.VLC\tVLC\norg.c.d\t\u{7}aha\n\n";
        let apps = listed(output);
        let ids: Vec<_> = apps.iter().map(|app| app.id.as_str()).collect();
        assert_eq!(
            ids,
            ["org.c.d", "tv.kodi.Kodi", "org.a.b", "org.videolan.VLC"]
        );
        assert_eq!([&*apps[0].name, &*apps[2].name], ["aha", "org.a.b"]);
        assert!(listed("").is_empty());
    }

    #[test]
    fn progress_counts_all_parts() {
        for (line, percent) in [
            (
                "Installing 1/4… ████▌                 20%  1.2 MB/s",
                Some(5),
            ),
            (
                "Installing 4/4… ████████████████████ 100%  12.0 MB/s  00:00",
                Some(100),
            ),
            ("Installing… ██████████             50%", Some(50)),
            ("Updating 2/2…   0%", Some(50)),
            ("Installing 9/4…  30%", Some(30)),
            ("Installing 1/4…", None),
            ("Info: org.a.b was skipped", None),
            ("", None),
        ] {
            assert_eq!(progress(line), percent, "{line}");
        }
    }

    #[test]
    fn a_failure_has_a_reason() {
        for (text, reason) in [
            (
                "Error: Not enough disk space to complete this operation",
                Fault::Full,
            ),
            (
                "error: Writing content object: write: No space left on device",
                Fault::Full,
            ),
            (
                "error: Unable to load summary from remote flathub: While fetching: [6] Could not resolve hostname",
                Fault::Offline,
            ),
            (
                "error: Can't load uri https://dl.flathub.org/repo/flathub.flatpakrepo: Timeout was reached",
                Fault::Offline,
            ),
            ("error: org.a.b/x86_64/stable not installed", Fault::Other),
            ("", Fault::Other),
        ] {
            assert_eq!(fault(text), reason, "{text}");
        }
    }

    /// Runs `work` with a script in the place of flatpak.
    fn with_script(script: &str, task: Task, stop: &Stop) -> (Result<(), Fault>, Vec<u8>, String) {
        let dir = tempfile::tempdir().unwrap();
        let (program, log) = (dir.path().join("flatpak"), dir.path().join("log"));
        let text = format!("#!/bin/sh\necho \"$*\" >> '{}'\n{script}\n", log.display());
        // Written by another process. A file this one had open for writing can be
        // busy, as other tests start programs meanwhile.
        let write = r#"printf %s "$1" > "$0" && chmod +x "$0""#;
        let file = Command::new("sh")
            .args(["-c", write])
            .arg(&program)
            .arg(text)
            .status();
        assert!(file.unwrap().success());
        let mut seen = Vec::new();
        let done = work(&program, task, "org.a.b", stop, &mut |percent| {
            seen.push(percent);
            // Stopped by hand at the first percentage.
            if script.contains("sleep") {
                stop.now();
            }
        });
        (done, seen, std::fs::read_to_string(log).unwrap_or_default())
    }

    #[test]
    fn an_installation_reports_progress_and_why_it_failed() {
        let script = r#"[ "$1" = install ] || exit 0
            printf 'Installing 1/2…\nInstalling 1/2…  50%%\n\rInstalling 2/2…  100%%\n'"#;
        let (done, seen, log) = with_script(script, Task::Install, &Stop::default());
        assert_eq!((done, seen), (Ok(()), vec![25, 100]));
        assert_eq!(
            log,
            format!(
                "remote-add --user --if-not-exists flathub {REMOTE}\ninstall --user --assumeyes --app flathub org.a.b\n"
            )
        );
        // Without the remote nothing is installed.
        let script =
            "[ $1 = uninstall ] || { echo 'error: Could not resolve hostname' >&2; exit 1; }";
        let (done, _, log) = with_script(script, Task::Install, &Stop::default());
        assert_eq!(done, Err(Fault::Offline));
        assert!(!log.contains("\ninstall") && log.ends_with("--unused\n"));
        let (done, _, log) = with_script("", Task::Remove, &Stop::default());
        assert_eq!(done, Ok(()));
        assert!(log.starts_with("uninstall --user --assumeyes --app org.a.b\n"));
    }

    #[test]
    fn a_stopped_installation_ends_at_once_and_clears_up() {
        let script = r#"[ "$1" = install ] || exit 0
            echo 'Installing 1/2…  10%'; exec sleep 60"#;
        let started = std::time::Instant::now();
        let (done, seen, log) = with_script(script, Task::Install, &Stop::default());
        assert_eq!((done, seen), (Err(Fault::Stopped), vec![5]));
        assert!(started.elapsed().as_secs() < 30 && log.ends_with("--unused\n"));
        // Stopped before it began, it starts nothing.
        let stop = Stop::default();
        stop.now();
        let (done, _, log) = with_script("", Task::Update, &stop);
        assert_eq!((done, log.as_str()), (Err(Fault::Stopped), ""));
    }
}
