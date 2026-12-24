//! The optional sign-in, off by default: the menu starts, and if chosen also
//! wakes, behind a screen that asks for the password of the user this program
//! runs as. `Ui.locked` is the gate. While it is set, main.rs passes every key
//! and click to this file, menu.slint draws the screen over all others, and
//! remote.rs, developer/commands.rs and chrome.rs turn everything away.
//! docs/usage.md says what this protects against and what not.
use crate::entry::{self, FIELD};
use crate::i18n::t;
use crate::{MenuWindow, Net, Page, Ui, Web, config_dir, navigation, password};
use slint::{CloseRequestResponse, ComponentHandle, ModelRc, platform::Key};
use std::cell::RefCell;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use std::{fs, thread};

/// The row of Settings' Power section that opens the view to choose when to
/// ask, and the buttons under the keys: Sign in, or one for each choice.
pub const ROW: i32 = 16;
const BUTTON: i32 = entry::LAST + 1;

/// `Ui.sign-in`: when the password is asked for.
const OFF: i32 = 0;
const START: i32 = 1;
const BOTH: i32 = 2;

/// Whether the box is locked, for the phone's requests, which are answered on
/// other threads. Everything on the UI thread asks `Ui.locked`.
pub static LOCKED: AtomicBool = AtomicBool::new(false);

/// PAM's own helper. pam_unix runs it for a program that is not root, because
/// only it may read the password's hash. It takes the password from a pipe,
/// ended by a zero byte, and checks only the user who runs it.
const HELPER: &str = "/usr/sbin/unix_chkpwd";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Verdict {
    Right,
    Wrong,
    /// The helper is missing or gave no answer. That lets nobody in and is
    /// not held against whoever typed.
    Broken,
}

/// The helper's exit code: PAM_SUCCESS, PAM_AUTH_ERR, or something went wrong.
fn verdict(code: Option<i32>) -> Verdict {
    match code {
        Some(0) => Verdict::Right,
        Some(7) => Verdict::Wrong,
        _ => Verdict::Broken,
    }
}

/// The name of the user `uid` in the text of /etc/passwd.
fn name(accounts: &str, uid: u32) -> Option<String> {
    let uid = uid.to_string();
    accounts.lines().find_map(|line| {
        let mut fields = line.split(':');
        let name = fields.next()?;
        (fields.nth(1)? == uid).then(|| name.to_owned())
    })
}

/// Checks a password. It waits for the helper, so call it off the UI thread.
fn check(password: String) -> Verdict {
    let accounts = fs::read("/etc/passwd").unwrap_or_default();
    let uid = rustix::process::getuid().as_raw();
    let verdict = match name(&String::from_utf8_lossy(&accounts), uid) {
        Some(user) => {
            let mut helper = Command::new(HELPER);
            // An account without a password must not open with an empty one.
            helper.args([user.as_str(), "nonull"]);
            ask(helper, &password)
        }
        None => Verdict::Broken,
    };
    entry::wipe(password);
    verdict
}

fn ask(mut helper: Command, password: &str) -> Verdict {
    let Ok(mut child) = helper
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Verdict::Broken;
    };
    let mut line = String::with_capacity(password.len() + 1);
    line.push_str(password);
    line.push('\0');
    let sent = child
        .stdin
        .take()
        .is_some_and(|mut pipe| pipe.write_all(line.as_bytes()).is_ok());
    entry::wipe(line);
    let code = child.wait().ok().and_then(|status| status.code());
    // A helper that did not take the password cannot have checked it.
    if sent { verdict(code) } else { Verdict::Broken }
}

/// How long to wait after so many wrong passwords in a row: two are free, then
/// 5, 10, 20 and 40 seconds and from there on a minute.
fn pause(failed: u32) -> Duration {
    Duration::from_secs(match failed {
        0..=2 => 0,
        _ => (5u64 << (failed - 3).min(4)).min(60),
    })
}

/// The wrong passwords in a row, on the sign-in screen and in Settings alike.
/// Neither leaving a screen nor a restart starts the count again.
#[derive(Default)]
struct Tries {
    failed: u32,
    until: Option<Instant>,
    // Counts the times the box was locked, so that an answer that arrives
    // after it went to sleep again does not open it.
    round: u32,
    // The focus of the page under the sign-in screen.
    focus: i32,
}

impl Tries {
    fn count(&mut self, failed: u32, now: Instant) {
        self.failed = failed;
        self.until = Some(now + pause(failed));
    }

    /// Whole seconds left to wait, 0 when the next try is free.
    fn left(&self, now: Instant) -> i32 {
        let left = self.until.map(|until| until.saturating_duration_since(now));
        left.unwrap_or_default().as_secs_f32().ceil() as i32
    }
}

thread_local! {
    static TRIES: RefCell<Tries> = RefCell::default();
}

