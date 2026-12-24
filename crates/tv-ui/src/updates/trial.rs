//! A new version is on trial until its menu has run for a while. Until then
//! image/session.sh counts its starts and goes back to the version before it.
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Longer than a menu that cannot work here lasts, and short enough that a
/// crash minutes later has nothing to do with the update.
const TRIAL: Duration = Duration::from_secs(30);

fn base() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .map(|p| p.join("pc-tv-port"))
}

/// Called when the window is shown. The timer needs the event loop, so a menu
/// that hangs stays on trial.
pub fn start() {
    slint::Timer::single_shot(TRIAL, end);
}

/// Also called when the user restarts or powers off from the menu, which then
/// works. Three quick restarts would otherwise count as failed starts.
pub fn end() {
    let exe = std::env::current_exe().ok();
    let release = exe
        .as_deref()
        .and_then(|exe| exe.parent()?.file_name()?.to_str());
    if let (Some(base), Some(release)) = (base(), release) {
        passed(&base, release);
    }
}

/// Ends the trial of `release`, the folder this program runs from. A version
/// installed meanwhile keeps its own.
fn passed(base: &Path, release: &str) {
    let file = base.join("trial");
    let trial = std::fs::read_to_string(&file).unwrap_or_default();
    if trial.split_whitespace().next() == Some(release)
        && let Err(error) = std::fs::remove_file(file)
    {
        eprintln!("PC TV could not end the trial of {release}: {error}");
    }
}

/// The version that did not start here, if the last update was undone.
pub fn failed() -> Option<String> {
    version(&std::fs::read_to_string(base()?.join("failed")).ok()?)
}

/// `0.2.5` out of the folder name `v0.2.5.x7Kp2mQa`.
fn version(release: &str) -> Option<String> {
    let (version, _) = release.trim().strip_prefix('v')?.rsplit_once('.')?;
    Some(version.to_owned())
}

#[test]
fn failed_version_is_read_from_its_folder() {
    assert_eq!(version("v0.2.5.x7Kp2mQa\n").as_deref(), Some("0.2.5"));
    let test = version("v0.3.0-rc.1.x7Kp2mQa");
    assert_eq!(test.as_deref(), Some("0.3.0-rc.1"));
    assert_eq!(version(""), None);
}

/// Starts the real session script with programs that only say which version
/// they are, and gives what ran.
#[cfg(test)]
struct Session(tempfile::TempDir);

#[cfg(test)]
impl Session {
    fn new(trial: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let setup = r#"mkdir bin && touch pctv.env
            for tool in xrandr xset openbox; do echo '#!/bin/sh' > bin/$tool; done
            for v in old new; do
                mkdir -p "pc-tv-port/releases/$v"
                printf '#!/bin/sh\necho %s\n' "$v" | tee "pc-tv-port/releases/$v/tv-ui" > "pc-tv-port/releases/$v/tv-service"
            done
            chmod +x bin/* pc-tv-port/releases/*/*
            ln -s "$PWD/pc-tv-port/releases/new" pc-tv-port/current
            echo "$1" > pc-tv-port/trial"#;
        let done = std::process::Command::new("bash")
            .args(["-c", setup, "setup", trial])
            .current_dir(dir.path())
            .status();
        assert!(done.unwrap().success());
        Self(dir)
    }

    fn base(&self) -> PathBuf {
        self.0.path().join("pc-tv-port")
    }

    fn start(&self) -> String {
        let path = std::env::var("PATH").unwrap();
        let status = std::process::Command::new("sh")
            .args(["-c", include_str!("../../../../image/session.sh")])
            .env("HOME", self.0.path())
            .env("XDG_DATA_HOME", self.0.path())
            .env("PATH", format!("{}/bin:{path}", self.0.path().display()))
            .stdout(std::process::Stdio::null())
            .status();
        assert!(status.unwrap().success());
        let log = std::fs::read_to_string(self.0.path().join("tv-ui.log"));
        log.unwrap().trim().to_owned()
    }
}

#[test]
fn version_that_does_not_start_gives_way_to_the_one_before_once() {
    let session = Session::new("new 0 old");
    let ran: Vec<_> = (0..8).map(|_| session.start()).collect();
    assert_eq!(
        ran,
        ["new", "new", "new", "old", "old", "old", "old", "old"]
    );
    let failed = std::fs::read_to_string(session.base().join("failed"));
    assert_eq!(failed.unwrap(), "new\n");
    assert!(!session.base().join("trial").exists());
    // The files of both are still there.
    assert!(session.base().join("releases/new/tv-ui").exists());
}

/// A full disk takes no new file and no new link. The folder refuses both here,
/// or, where the test runs as root, a folder in the way refuses the link.
#[test]
fn version_before_runs_even_if_the_disk_takes_no_new_link() {
    use std::os::unix::fs::PermissionsExt;
    let session = Session::new("new 0 old");
    std::fs::create_dir_all(session.base().join("current.new/full")).unwrap();
    let mode = |mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(session.base(), mode).unwrap();
    };
    mode(0o555);
    let ran: Vec<_> = (0..6).map(|_| session.start()).collect();
    mode(0o755);
    assert_eq!(ran, ["new", "new", "new", "old", "old", "old"]);
    // Once there is room, the next start finishes it.
    std::fs::remove_dir_all(session.base().join("current.new")).unwrap();
    assert_eq!(session.start(), "old");
    assert!(!session.base().join("trial").exists());
    let current = std::fs::read_link(session.base().join("current"));
    assert!(current.unwrap().ends_with("releases/old"));
}

#[test]
fn version_that_ran_for_a_while_stays_however_often_it_ends_later() {
    let session = Session::new("new 0 old");
    session.start();
    session.start();
    // Another version's trial is not this one's to end.
    passed(&session.base(), "old");
    assert!(session.base().join("trial").exists());
    passed(&session.base(), "new");
    assert!((0..6).all(|_| session.start() == "new"));
    assert!(!session.base().join("failed").exists());
}

#[test]
fn damaged_trial_or_one_of_another_version_changes_nothing() {
    for trial in ["", "new", "new x old", "new -1 old", "old 3 new"] {
        let session = Session::new(trial);
        assert!((0..5).all(|_| session.start() == "new"), "{trial}");
    }
}
