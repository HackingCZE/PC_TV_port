//! Changing the password of the user this program runs as, without root,
//! from the wizard's Password step and from Settings.
use crate::entry::{self, FIELD};
use crate::{MenuWindow, Ui, i18n};
use slint::ComponentHandle;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

/// The password the installation gives the user: `passwd/user-password` in
/// image/preseed.cfg. Change both together.
pub const DEFAULT: &str = "pctv";

/// The Password row of Settings' Security section, which opens the Change
/// password view: the current password and the new one typed twice in the
/// fields of `entry`, its keys, and Change password, `CHANGE`, under them.
pub const ROW: i32 = 10;
const CHANGE: i32 = entry::LAST + 1;

/// Opens the view, its fields empty and the current password selected.
pub fn open(ui: &Ui) {
    entry::open(ui, 3);
    ui.set_setup_password(0);
    ui.set_password_view(true);
    ui.set_focus_id(FIELD);
}

/// Closes the view, if it is open, and forgets what was typed.
pub fn close(ui: &Ui) {
    if ui.get_password_view() {
        entry::open(ui, 0);
        ui.set_password_view(false);
    }
}

/// OK in the view on a field, a key or Change password.
pub fn activate(window: &MenuWindow, id: i32) {
    let ui = window.global::<Ui>();
    if id == CHANGE {
        let [current, new, again] = entry::take(&ui);
        submit(window, current, new, again);
        // The fields are empty now; the next try starts at the first one.
        ui.set_field(FIELD);
        ui.set_focus_id(FIELD);
    } else {
        entry::activate(&ui, id);
    }
}

pub fn navigate(id: i32, dx: i32, dy: i32) -> i32 {
    entry::navigate(id, dx, dy, &[FIELD, FIELD + 1, FIELD + 2], &[CHANGE])
}

// One change at a time, also after the page has given up waiting for it.
static CHANGING: AtomicBool = AtomicBool::new(false);

/// Set password and Change password: checks what was typed, then changes the
/// password on a thread. `Ui.setup-password` follows it: 1 changing, 2
/// changed, 3 refused with `Ui.setup-note` saying why.
pub fn submit(window: &MenuWindow, current: String, new: String, again: String) {
    let ui = window.global::<Ui>();
    // Waiting again, as on a view opened anew, for the change still running.
    if CHANGING.load(Ordering::Relaxed) {
        return ui.set_setup_password(1);
    }
    let refusal = match check(&new, &again) {
        _ if current.is_empty() => "password.current.empty",
        // Sign-in is only offered with an own password.
        _ if new == DEFAULT && ui.get_sign_in() > 0 => "signin.own",
        Err(id) => id,
        // passwd is the system's, which neither the preview nor WSL may change.
        Ok(()) if ui.get_demo() || window.global::<crate::Net>().get_host() => "password.none",
        Ok(()) => {
            CHANGING.store(true, Ordering::Relaxed);
            ui.set_setup_password(1);
            let weak = window.as_weak();
            std::thread::spawn(move || {
                let result = change(&current, &new);
                CHANGING.store(false, Ordering::Relaxed);
                let _ = weak.upgrade_in_event_loop(move |window| {
                    let ui = window.global::<Ui>();
                    // A page that was left or has given up waiting keeps what it says.
                    match result {
                        _ if ui.get_setup_password() != 1 => {}
                        Ok(()) => ui.set_setup_password(2),
                        Err(reason) => refuse(&ui, explain(&reason)),
                    }
                });
            });
            return;
        }
    };
    refuse(&ui, i18n::t(refusal));
}

/// Shows a refusal in place of the view's subtitle.
pub fn refuse(ui: &Ui, why: &str) {
    ui.set_setup_note(why.into());
    ui.set_setup_password(3);
}

/// What the page says about passwd's reason: a wrong current password in
/// plain words, a failure where passwd gave no reason, otherwise the reason.
fn explain(reason: &str) -> &str {
    match reason {
        "" => i18n::t("password.failed"),
        "Authentication token manipulation error" => i18n::t("password.wrong"),
        _ => reason,
    }
}

/// What is wrong with a new password typed twice, as a text id.
pub fn check(new: &str, again: &str) -> Result<(), &'static str> {
    if new.is_empty() {
        Err("password.empty")
    } else if new != again {
        Err("password.mismatch")
    } else {
        Ok(())
    }
}

/// Changes the password with `passwd`, which without a terminal reads the
/// current password and then the new one twice from its input, and refuses a
/// wrong current one. It waits for passwd, so call it off the UI thread. The
/// error is passwd's own reason, empty when it gave none.
pub fn change(current: &str, new: &str) -> Result<(), String> {
    let mut child = Command::new("passwd")
        // Its reasons are matched in English, see `explain`.
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    // passwd may refuse before it has read everything, so a failed write is
    // no error of its own.
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(format!("{current}\n{new}\n{new}\n").as_bytes());
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(reason(&String::from_utf8_lossy(&output.stderr)).to_owned())
    }
}

/// The first line passwd wrote, without the prompts in front of it, which
/// each end in ": ".
fn reason(errors: &str) -> &str {
    let line = errors.lines().map(str::trim).find(|line| !line.is_empty());
    line.and_then(|line| line.rsplit(": ").next())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_password_must_be_typed_twice_alike() {
        assert_eq!(check("", ""), Err("password.empty"));
        assert_eq!(check("tv1", "tv2"), Err("password.mismatch"));
        assert_eq!(check("tv1", "tv1"), Ok(()));
    }

    #[test]
    fn passwd_reason_leaves_out_its_prompts() {
        let errors = "Current password: New password: Retype new password: \
            You must choose a longer password.\n\
            passwd: Authentication token manipulation error\n\
            passwd: password unchanged\n";
        assert_eq!(reason(errors), "You must choose a longer password.");
        assert_eq!(
            reason("passwd: Authentication token manipulation error\n"),
            "Authentication token manipulation error"
        );
        assert_eq!(reason("\n"), "");
    }

    #[test]
    fn a_wrong_current_password_is_named() {
        let wrong = "Authentication token manipulation error";
        assert_eq!(explain(wrong), i18n::t("password.wrong"));
        assert_eq!(explain(""), i18n::t("password.failed"));
        let short = "You must choose a longer password.";
        assert_eq!(explain(short), short);
    }
}
