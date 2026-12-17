//! Changing the password of the user this program runs as, without root.
//! The wizard uses it, and Settings can later.
use std::io::Write;
use std::process::{Command, Stdio};

/// The password the installation gives the user: `passwd/user-password` in
/// image/preseed.cfg. Change both together.
pub const DEFAULT: &str = "pctv";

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
}
