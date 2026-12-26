//! The optional sign-in, off by default: the menu starts, and if chosen also
//! wakes, behind a screen that asks for the password of the user this program
//! runs as. `Ui.locked` is the gate. While it is set, main.rs passes every key
//! and click to this file, menu.slint draws the screen over all others, and
//! remote.rs, developer/commands.rs and chrome.rs turn everything away.
//! docs/usage.md says what this protects against and what not.
use crate::entry::{self, FIELD};
use crate::i18n::t;
use crate::{MenuWindow, Net, Page, Ui, config_dir, navigation, password};
use slint::{CloseRequestResponse, ComponentHandle, ModelRc, platform::Key};
use std::cell::RefCell;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use std::{fs, thread};

/// The row of Settings' Security section that opens the view to choose when to
/// ask, and the buttons under the keys: Sign in, or one for each choice.
pub const ROW: i32 = 11;
const BUTTON: i32 = entry::LAST + 1;

/// The buttons of the power button's question over the sign-in screen.
const RESTART: i32 = 0;
const POWER_OFF: i32 = 1;
const CANCEL: i32 = 2;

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

/// How long the helper may take, which needs well under a second. The screen
/// would wait for good for one that hangs.
const PATIENCE: Duration = Duration::from_secs(20);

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
            ask(helper, &password, PATIENCE)
        }
        None => Verdict::Broken,
    };
    entry::wipe(password);
    verdict
}

fn ask(mut helper: Command, password: &str, patience: Duration) -> Verdict {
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
    let start = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) if start.elapsed() < patience => thread::sleep(Duration::from_millis(20)),
            _ => {
                if child.kill().is_ok() {
                    let _ = child.wait();
                }
                break None;
            }
        }
    };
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

/// Files in the configuration folder. The choice has one of its own, so that
/// damaged preferences do not switch it off. Tests keep nothing.
fn kept(file: &str) -> Option<PathBuf> {
    config_dir()
        .filter(|_| !cfg!(test))
        .map(|dir| dir.join(file))
}
const CHOICE: &str = "sign-in";
const FAILED: &str = "sign-in-failures";

/// Without the file sign-in is off. One that cannot be read or understood
/// asks at every occasion.
fn read(path: &Path) -> i32 {
    match fs::read(path) {
        Ok(text) if text.trim_ascii() == b"start" => START,
        Err(error) if error.kind() == io::ErrorKind::NotFound => OFF,
        _ => BOTH,
    }
}

fn write(path: &Path, choice: i32) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::NotFound)?;
    if choice == OFF {
        fs::remove_file(path)?;
    } else {
        let text = ["start", "start and wake"][usize::from(choice == BOTH)];
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        writeln!(file, "{text}")?;
        file.as_file().sync_all()?;
        file.persist(path)?;
    }
    // The folder too, or a power cut could bring the old choice back.
    fs::File::open(dir)?.sync_all()
}

/// The count of the last start. One that cannot be read or understood waits as
/// after three wrong passwords.
fn failures(path: &Path) -> u32 {
    match fs::read_to_string(path) {
        Ok(text) => text.trim().parse().unwrap_or(3),
        Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
        Err(_) => 3,
    }
}

/// Keeps the count for the next start. It is raised before the password is
/// checked, so that ending the program meanwhile does not save a try.
fn remember(failed: u32) {
    if let Some(path) = kept(FAILED) {
        let _ = if failed == 0 {
            fs::remove_file(path)
        } else {
            fs::write(path, failed.to_string())
        };
    }
}

pub fn attach(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    let weak = window.as_weak();
    ui.on_sign_in_tick(move || tick(&weak.unwrap()));
    // Alt+F4 would restart the session, and the console in between can be
    // interrupted.
    let weak = window.as_weak();
    window.window().on_close_requested(move || {
        if weak.unwrap().global::<Ui>().get_locked() {
            CloseRequestResponse::KeepWindowShown
        } else {
            CloseRequestResponse::HideWindow
        }
    });
    if ui.get_demo() {
        return;
    }
    if let Some(path) = kept(CHOICE) {
        ui.set_sign_in(read(&path));
        LOCKED.store(ui.get_sign_in() != OFF, Ordering::Relaxed);
    }
    let failed = kept(FAILED).map_or(0, |path| failures(&path));
    TRIES.with_borrow_mut(|tries| tries.count(failed, Instant::now()));
}

/// At the start, once the first page is chosen and before the window shows.
pub fn start(window: &MenuWindow) {
    if window.global::<Ui>().get_sign_in() != OFF {
        lock(window);
    }
}

/// The box goes to sleep, or has slept without PC TV's doing. What was open is
/// left as Home leaves it, and nothing of its own window stays over the menu.
pub fn slept(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    if !ui.get_locked() {
        if ui.get_sign_in() != BOTH {
            return;
        }
        crate::developer::close_programs(window);
        if ui.get_page() == Page::Setup {
            // A Wi-Fi connection still running would take the fields away.
            ui.set_setup_view(crate::setup::wifi::OVERVIEW);
        }
        navigation::leave(window);
        navigation::go(&ui, Page::Home, 3);
    }
    lock(window);
}

fn lock(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    TRIES.with_borrow_mut(|tries| {
        tries.round += 1;
        if !ui.get_locked() {
            tries.focus = ui.get_focus_id();
        }
    });
    ui.set_locked(true);
    ui.set_locked_power(false);
    LOCKED.store(true, Ordering::Relaxed);
    ui.set_moving(-1);
    ui.set_held(ModelRc::default());
    ask_for(window);
}

/// The focus of a page opened under the sign-in screen, such as Home once the
/// terminal has ended. It waits there until someone has signed in.
pub fn keep_focus(id: i32) {
    TRIES.with_borrow_mut(|tries| tries.focus = id);
}

fn unlock(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    entry::open(&ui, 0);
    ui.set_focus_id(TRIES.with_borrow(|tries| tries.focus));
    ui.set_locked(false);
    ui.set_locked_power(false);
    LOCKED.store(false, Ordering::Relaxed);
}

/// The laptop's power button on the sign-in screen asks here, as the Power
/// page is under this one. What was typed stays, and Cancel is selected for an
/// OK that was meant for it.
pub fn ask_power(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    if !ui.get_locked_power() {
        ui.set_locked_power(true);
        ui.set_focus_id(CANCEL);
    }
}

/// Every answer leads back to the password, also while the laptop turns off.
fn answer_power(window: &MenuWindow, id: i32) {
    let ui = window.global::<Ui>();
    ui.set_locked_power(false);
    ui.set_focus_id(FIELD);
    match id {
        RESTART => crate::sleep::request(window, "reboot", "power.failed"),
        POWER_OFF => crate::sleep::request(window, "poweroff", "power.failed"),
        _ => {}
    }
}

/// Shows the empty field, or how long to wait for it.
fn ask_for(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    entry::open(&ui, 1);
    ui.set_focus_id(FIELD);
    ui.set_sign_in_note("".into());
    tick(window);
}

fn tick(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    let left = TRIES.with_borrow(|tries| tries.left(Instant::now()));
    if left > 0 {
        let text = t("signin.wait").replace("{seconds}", &left.to_string());
        ui.set_sign_in_note(text.into());
    } else if ui.get_sign_in_wait() > 0 {
        ui.set_sign_in_note("".into());
    }
    ui.set_sign_in_wait(left);
}

/// The view in Settings, in place of the Security section.
pub fn open(window: &MenuWindow) {
    window.global::<Ui>().set_sign_in_view(true);
    ask_for(window);
}

pub fn close(ui: &Ui) {
    if ui.get_sign_in_view() {
        entry::open(ui, 0);
        ui.set_sign_in_view(false);
    }
}

/// OK in the view on the field, a key or one of the choices.
pub fn choose(window: &MenuWindow, id: i32) {
    if (BUTTON..=BUTTON + BOTH).contains(&id) {
        submit(window, Purpose::Choose(id - BUTTON));
    } else {
        entry::activate(&window.global::<Ui>(), id);
    }
}

pub fn navigate(id: i32, dx: i32, dy: i32) -> i32 {
    let choices = [BUTTON + OFF, BUTTON + START, BUTTON + BOTH];
    entry::navigate(id, dx, dy, &[FIELD], &choices)
}

/// OK or a click on the sign-in screen. Enter on the field signs in as well,
/// because typing on a keyboard leaves the focus there.
pub fn activate(window: &MenuWindow, id: i32) {
    let ui = window.global::<Ui>();
    if ui.get_locked_power() {
        if (RESTART..=CANCEL).contains(&id) {
            answer_power(window, id);
        }
        return;
    }
    if id == BUTTON || id == FIELD && entry::length(&ui) > 0 {
        submit(window, Purpose::Enter);
    } else {
        entry::activate(&ui, id);
    }
}

/// A key on the sign-in screen, which has no way back or home. The keys on the
/// screen do not light up: the whole room could read the password there.
pub fn key(window: &MenuWindow, text: &str) {
    let ui = window.global::<Ui>();
    let is = |key: Key| text.starts_with(char::from(key));
    let asked = ui.get_locked_power();
    if asked && (is(Key::Escape) || is(Key::Backspace) || is(Key::Home)) {
        return answer_power(window, CANCEL);
    }
    // Typing goes nowhere while the question covers the field.
    if !asked && entry::typed(&ui, text) {
        return;
    }
    if is(Key::Return) {
        return ui.invoke_activate(ui.get_focus_id());
    }
    let dx = i32::from(is(Key::RightArrow)) - i32::from(is(Key::LeftArrow));
    let dy = i32::from(is(Key::DownArrow)) - i32::from(is(Key::UpArrow));
    if (dx, dy) != (0, 0) {
        let dx = if ui.get_rtl() { -dx } else { dx };
        let id = ui.get_focus_id();
        ui.set_focus_id(if asked {
            (id + dx).clamp(RESTART, CANCEL)
        } else {
            entry::navigate(id, dx, dy, &[FIELD], &[BUTTON])
        });
    }
}

/// What the password was typed for.
#[derive(Clone, Copy)]
enum Purpose {
    Enter,
    Choose(i32),
}

fn submit(window: &MenuWindow, purpose: Purpose) {
    let ui = window.global::<Ui>();
    let [password, ..] = entry::take(&ui);
    ui.set_focus_id(FIELD);
    let choosing = matches!(purpose, Purpose::Choose(_));
    // The system's password is none of the preview's or WSL's business.
    if choosing && (ui.get_demo() || window.global::<Net>().get_host()) {
        ui.set_sign_in_note(t("password.none").into());
        return entry::wipe(password);
    }
    tick(window);
    if password.is_empty() || ui.get_sign_in_busy() || ui.get_sign_in_wait() > 0 {
        return entry::wipe(password);
    }
    ui.set_sign_in_busy(true);
    let own = password != password::DEFAULT;
    let round = TRIES.with_borrow(|tries| {
        remember(tries.failed.saturating_add(1));
        tries.round
    });
    let weak = window.as_weak();
    thread::spawn(move || {
        let verdict = check(password);
        let _ = weak.upgrade_in_event_loop(move |window| {
            finish(&window, purpose, own, round, verdict);
        });
    });
}

/// `own` says that the password is not the one from the installation, `round`
/// when it was typed, see `Tries`.
fn finish(window: &MenuWindow, purpose: Purpose, own: bool, round: u32, verdict: Verdict) {
    let ui = window.global::<Ui>();
    ui.set_sign_in_busy(false);
    let (failed, current) = TRIES.with_borrow_mut(|tries| {
        match verdict {
            Verdict::Right => tries.count(0, Instant::now()),
            Verdict::Wrong => tries.count(tries.failed.saturating_add(1), Instant::now()),
            Verdict::Broken => {}
        }
        (tries.failed, tries.round)
    });
    remember(failed);
    let note = match (verdict, purpose) {
        (Verdict::Broken, _) => "signin.broken",
        (Verdict::Wrong, _) => "password.wrong",
        (Verdict::Right, Purpose::Enter) => {
            if ui.get_locked() && round == current {
                unlock(window);
            }
            return;
        }
        (Verdict::Right, Purpose::Choose(choice)) if choice != OFF && !own => "signin.own",
        (Verdict::Right, Purpose::Choose(choice)) => {
            let same = choice == ui.get_sign_in();
            if same || kept(CHOICE).map_or(cfg!(test), |path| write(&path, choice).is_ok()) {
                ui.set_sign_in(choice);
                if ui.get_sign_in_view() {
                    close(&ui);
                    ui.set_focus_id(ROW);
                }
                return;
            }
            "settings.save_error"
        }
    };
    ui.set_sign_in_note(t(note).into());
    tick(window);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Section, remote::input};
    use slint::platform::{PointerEventButton, WindowEvent};
    use slint::{LogicalPosition, LogicalSize, Model};

    #[test]
    fn only_the_helpers_yes_is_a_yes() {
        assert_eq!(verdict(Some(0)), Verdict::Right);
        assert_eq!(verdict(Some(7)), Verdict::Wrong);
        // Refused, unavailable, no such program, ended by a signal.
        for code in [Some(4), Some(9), Some(127), None] {
            assert_eq!(verdict(code), Verdict::Broken);
        }
        let missing = Command::new("/nonexistent/unix_chkpwd");
        assert_eq!(ask(missing, "a", PATIENCE), Verdict::Broken);
        // One that hangs is ended.
        let mut hanging = Command::new("sleep");
        hanging.arg("60");
        let start = Instant::now();
        let verdict = ask(hanging, "a", Duration::from_millis(100));
        assert_eq!(verdict, Verdict::Broken);
        assert!(start.elapsed() < Duration::from_secs(30));
        // The password arrives on the pipe, whole and ended by a zero byte.
        let shell = |password| {
            let mut shell = Command::new("sh");
            shell.args(["-c", r#"test "$(tr '\0' '|')" = "tajné 1|" || exit 7"#]);
            ask(shell, password, PATIENCE)
        };
        assert_eq!(shell("tajné 1"), Verdict::Right);
        assert_eq!(shell("tajné"), Verdict::Wrong);
    }

    #[test]
    fn the_session_user_is_found_by_number() {
        let accounts = "root:x:0:0:root:/root:/bin/bash\n\nbroken\ntv:x:1000:1000:PC TV,,,:/home/tv:/bin/bash\n";
        assert_eq!(name(accounts, 1000).as_deref(), Some("tv"));
        assert_eq!(name(accounts, 100), None);
    }

    #[test]
    fn the_delay_grows_to_a_minute() {
        let pauses = [0, 1, 2, 3, 4, 5, 6, 7, 8, u32::MAX].map(|n| pause(n).as_secs());
        assert_eq!(pauses, [0, 0, 0, 5, 10, 20, 40, 60, 60, 60]);
        let now = Instant::now();
        let mut tries = Tries::default();
        assert_eq!(tries.left(now), 0);
        tries.count(3, now);
        assert_eq!(tries.left(now), 5);
        assert_eq!(tries.left(now + Duration::from_millis(4100)), 1);
        assert_eq!(tries.left(now + Duration::from_secs(5)), 0);
    }

    #[test]
    fn a_damaged_choice_does_not_switch_sign_in_off() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pc-tv-port").join(CHOICE);
        assert_eq!(read(&path), OFF);
        for choice in [START, BOTH] {
            write(&path, choice).unwrap();
            assert_eq!(read(&path), choice);
        }
        fs::write(&path, "").unwrap();
        assert_eq!(read(&path), BOTH);
        write(&path, OFF).unwrap();
        assert_eq!(read(&path), OFF);
        fs::create_dir(&path).unwrap();
        assert_eq!(read(&path), BOTH);
    }

    #[test]
    fn a_damaged_count_still_waits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FAILED);
        assert_eq!(failures(&path), 0);
        fs::write(&path, "7").unwrap();
        assert_eq!(failures(&path), 7);
        let damaged = [&b""[..], b"-1", b"4294967296", b"\xff"];
        for text in damaged {
            fs::write(&path, text).unwrap();
            assert_eq!(failures(&path), 3);
        }
    }

    #[test]
    fn a_page_opened_underneath_leaves_the_screen_its_focus() {
        let menu = menu(START);
        let ui = menu.global::<Ui>();
        start(&menu);
        // As when the terminal ends that covered the menu.
        navigation::go(&ui, Page::Home, 4);
        assert_eq!(ui.get_focus_id(), FIELD);
        press(&menu, "a");
        assert_eq!(ui.get_masks().row_data(0).unwrap(), "•");
        // The longest count does not start again at none.
        TRIES.with_borrow_mut(|tries| tries.failed = u32::MAX);
        answer(&menu, Purpose::Enter, Verdict::Wrong);
        assert_eq!(ui.get_sign_in_wait(), 60);
        answer(&menu, Purpose::Enter, Verdict::Right);
        assert_eq!((ui.get_locked(), ui.get_focus_id()), (false, 4));
    }

    #[test]
    fn signing_in_takes_the_question_of_the_power_button_along() {
        let menu = menu(START);
        let ui = menu.global::<Ui>();
        start(&menu);
        // The answer to a password sent just before the button was pressed.
        ask_power(&menu);
        answer(&menu, Purpose::Enter, Verdict::Wrong);
        assert!(ui.get_locked() && ui.get_locked_power());
        answer(&menu, Purpose::Enter, Verdict::Right);
        assert!(!ui.get_locked() && !ui.get_locked_power());
        assert_eq!((ui.get_page(), ui.get_focus_id()), (Page::Home, 3));
    }

    /// A menu with sign-in as chosen, and what the helper would have said.
    fn menu(choice: i32) -> MenuWindow {
        i_slint_backend_testing::init_no_event_loop();
        let menu = crate::dashboard(false).unwrap();
        menu.global::<Ui>().set_sign_in(choice);
        menu
    }
    fn answer(menu: &MenuWindow, purpose: Purpose, verdict: Verdict) {
        let round = TRIES.with_borrow(|tries| tries.round);
        finish(menu, purpose, true, round, verdict);
    }
    fn press(menu: &MenuWindow, text: impl Into<slint::SharedString>) {
        let text = text.into();
        let window = menu.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
    }

    #[test]
    fn nothing_but_the_password_gets_past_the_screen() {
        let menu = menu(START);
        let ui = menu.global::<Ui>();
        ui.set_developer(true);
        start(&menu);
        menu.window().set_size(LogicalSize::new(1920., 1080.));
        menu.show().unwrap();
        // The Settings button of the home screen, which is under this one.
        let click = || {
            let position = LogicalPosition::new(700., 100.);
            let button = PointerEventButton::Left;
            let window = menu.window();
            window.dispatch_event(WindowEvent::PointerMoved { position });
            window.dispatch_event(WindowEvent::PointerPressed { position, button });
            window.dispatch_event(WindowEvent::PointerReleased { position, button });
        };
        let typed = || ui.get_masks().row_data(0).unwrap_or_default();
        click();
        for key in [Key::Escape, Key::Home, Key::F8, Key::UpArrow, Key::Return] {
            press(&menu, key);
        }
        // Ids of the home screen, its apps and a held site.
        for id in [0, 1, 2, 3, 4, 6, 7, 12] {
            ui.invoke_activate(id);
        }
        menu.invoke_launch(3);
        ui.invoke_hold(true);
        // The phone, which cannot type here either.
        for url in ["/key/home", "/key/right", "/key/ok", "/pointer/click"] {
            input(&menu, url, "");
        }
        input(&menu, "/text", "a");
        let set = r#"["set","accent","1"]"#;
        let favorite = r#"["favorite","remove","x"]"#;
        for command in [set, r#"["key","ok"]"#, r#"["restart"]"#, favorite] {
            assert_eq!(ui.invoke_control(command.into()), "Sign in on the TV first");
        }
        assert_eq!((ui.get_page(), ui.get_locked()), (Page::Home, true));
        assert_eq!((typed().as_str(), ui.get_moving()), ("", -1));
        assert!(!ui.get_sign_in_busy() && !ui.get_chrome_paused());
        // The keyboard types, and lights no key that could be read.
        press(&menu, "q");
        assert_eq!((typed().as_str(), ui.get_held().row_count()), ("•", 0));

        answer(&menu, Purpose::Enter, Verdict::Right);
        assert_eq!((ui.get_locked(), ui.get_focus_id()), (false, 3));
        assert!(!entry::is_open());
        click();
        assert_eq!(ui.get_page(), Page::Settings);
        menu.hide().unwrap();
    }

    #[test]
    fn a_broken_helper_or_a_late_answer_opens_nothing() {
        let menu = menu(BOTH);
        let ui = menu.global::<Ui>();
        start(&menu);
        answer(&menu, Purpose::Enter, Verdict::Broken);
        assert!(ui.get_locked());
        assert_eq!(ui.get_sign_in_note(), t("signin.broken"));
        // Not held against whoever typed.
        assert_eq!(TRIES.with_borrow(|tries| tries.failed), 0);
        // The right password, but the box went to sleep before the answer.
        let round = TRIES.with_borrow(|tries| tries.round);
        crate::sleep::start(&menu);
        finish(&menu, Purpose::Enter, true, round, Verdict::Right);
        assert!(ui.get_locked());
    }

    #[test]
    fn the_delay_outlasts_the_screen_that_caused_it() {
        let menu = menu(BOTH);
        let ui = menu.global::<Ui>();
        ui.set_section(Section::Security);
        navigation::go(&ui, Page::Settings, ROW);
        ui.invoke_activate(ROW);
        assert!(ui.get_sign_in_view());
        for _ in 0..3 {
            answer(&menu, Purpose::Choose(OFF), Verdict::Wrong);
        }
        let waits = || (1..=5).contains(&ui.get_sign_in_wait());
        assert!(waits());
        assert_eq!(ui.get_sign_in(), BOTH);
        // Out of the view and back, then to the sign-in screen by way of sleep.
        press(&menu, Key::Escape);
        assert_eq!((ui.get_sign_in_view(), ui.get_focus_id()), (false, ROW));
        ui.invoke_activate(ROW);
        assert!(waits());
        crate::sleep::start(&menu);
        ui.invoke_activity();
        assert!(ui.get_locked() && waits());
        // Meanwhile nothing is checked, and what was typed is gone.
        press(&menu, "a");
        press(&menu, Key::Return);
        assert!(!ui.get_sign_in_busy());
        assert!(ui.get_masks().iter().all(|mask| mask.is_empty()));
        assert_ne!(ui.get_sign_in_note(), "");
        // Only the right password starts the count again.
        answer(&menu, Purpose::Enter, Verdict::Right);
        assert_eq!(TRIES.with_borrow(|tries| tries.failed), 0);
    }

    #[test]
    fn waking_asks_only_if_chosen_and_shows_nothing_that_was_open() {
        let menu = menu(START);
        let ui = menu.global::<Ui>();
        navigation::go(&ui, Page::Settings, 10);
        crate::sleep::start(&menu);
        ui.invoke_activity();
        assert_eq!((ui.get_locked(), ui.get_page()), (false, Page::Settings));
        ui.set_sign_in(BOTH);
        menu.invoke_launch(3);
        assert_eq!(ui.get_page(), Page::Files);
        crate::sleep::start(&menu);
        assert_eq!((ui.get_locked(), ui.get_page()), (true, Page::Home));
        // A phone turns the screen on, and that is all.
        input(&menu, "/key/ok", "");
        assert_eq!((ui.get_asleep(), ui.get_locked()), (false, true));
    }

    #[test]
    fn no_warning_or_notice_comes_before_the_password() {
        let menu = menu(START);
        let (ui, low) = (menu.global::<Ui>(), menu.global::<crate::Low>());
        menu.show().unwrap();
        ui.set_update_status("updates.new".into());
        ui.set_update_waiting(true);
        assert!(ui.get_update_notice());
        ui.set_chrome_paused(true);
        low.invoke_reading(1000, 200);
        assert_eq!(low.get_left(), 30);
        start(&menu);
        assert!(!ui.get_update_notice());
        // Until the next reading takes the warning away, it gets no key.
        press(&menu, "q");
        press(&menu, Key::RightArrow);
        press(&menu, Key::Escape);
        input(&menu, "/text", " ");
        assert_eq!((low.get_left(), low.get_focus()), (30, 0));
        assert_eq!(ui.get_masks().row_data(0).unwrap(), "•");
        low.invoke_reading(1000, 200);
        assert_eq!((low.get_left(), ui.get_locked()), (0, true));
        // An update that still runs takes no key from the password either.
        ui.set_update_status("updates.installing".into());
        press(&menu, "q");
        assert_eq!(ui.get_masks().row_data(0).unwrap(), "••");
        ui.set_update_status("updates.new".into());
        answer(&menu, Purpose::Enter, Verdict::Right);
        assert!(ui.get_update_notice());
        menu.hide().unwrap();
    }

    #[test]
    fn sleep_leaves_files_open_even_under_an_update() {
        let menu = menu(BOTH);
        let ui = menu.global::<Ui>();
        menu.invoke_launch(3);
        ui.set_update_status("updates.installing".into());
        slept(&menu);
        assert_eq!((ui.get_locked(), ui.get_page()), (true, Page::Home));
        assert_eq!(ui.get_active().iter().collect::<Vec<_>>(), [3]);
    }

    #[test]
    fn sign_in_needs_an_own_password_and_the_current_one() {
        let menu = menu(OFF);
        let ui = menu.global::<Ui>();
        let round = TRIES.with_borrow(|tries| tries.round);
        let choose = |own, verdict| {
            finish(&menu, Purpose::Choose(START), own, round, verdict);
            ui.get_sign_in()
        };
        assert_eq!(choose(false, Verdict::Right), OFF);
        assert_eq!(ui.get_sign_in_note(), t("signin.own"));
        assert_eq!(choose(true, Verdict::Wrong), OFF);
        assert_eq!(choose(true, Verdict::Broken), OFF);
        assert_eq!(choose(true, Verdict::Right), START);
        answer(&menu, Purpose::Choose(OFF), Verdict::Wrong);
        assert_eq!(ui.get_sign_in(), START);
        answer(&menu, Purpose::Choose(OFF), Verdict::Right);
        assert_eq!(ui.get_sign_in(), OFF);
        // And then the default password cannot come back.
        ui.set_sign_in(START);
        let default = || password::DEFAULT.to_owned();
        password::submit(&menu, "a".into(), default(), default());
        assert_eq!(ui.get_setup_note(), t("signin.own"));
    }
}
