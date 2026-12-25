//! The check that runs by itself at start and after waking, and the notice
//! that asks over the menu. It only offers: installing and restarting both wait
//! for an answer.
use super::{debian, installed, trial};
use crate::{MenuWindow, Ui, t};
use semver::Version;
use slint::{ComponentHandle, platform::Key};
use std::cell::{Cell, RefCell};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// One check at a time, however often the TV wakes.
static CHECKING: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The version answered with Later. It is offered again after a restart.
    static LATER: RefCell<String> = const { RefCell::new(String::new()) };
    /// When the notice came up last.
    static SHOWN: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Until then an arrow or a click was meant for the page below, such as Home
/// right after Chrome. Neither may lead to the installation.
const PAUSE: Duration = Duration::from_secs(1);

pub fn shown() {
    SHOWN.set(Some(Instant::now()));
}

fn seen() -> bool {
    SHOWN.get().is_none_or(|at| at.elapsed() > PAUSE)
}

/// The seconds before each try. The network is often back only a while after
/// waking. Without it nothing is said, as nobody asked.
const TRIES: [u64; 3] = [10, 30, 120];

/// At start and after waking, unless switched off in Settings.
pub fn check(window: &MenuWindow) {
    let ui = window.global::<Ui>();
    if cfg!(test) || ui.get_demo() || !wanted(&ui) || CHECKING.swap(true, Ordering::Relaxed) {
        return;
    }
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let found = TRIES.iter().find_map(|wait| {
            std::thread::sleep(Duration::from_secs(*wait));
            published()
        });
        CHECKING.store(false, Ordering::Relaxed);
        let Some((version, notes)) = found.and_then(|json| full(&json)) else {
            return;
        };
        if version <= installed() {
            return;
        }
        let _ = weak.upgrade_in_event_loop(move |window| {
            offer(&window.global::<Ui>(), &version.to_string(), &notes);
        });
    });
}

/// Whether a check may change what Settings says: not while another one or an
/// update runs, nor once one waits for the restart.
fn wanted(ui: &Ui) -> bool {
    ui.get_auto_update()
        && !debian::busy(ui)
        && ui.get_debian_status() != "debian.ready"
        && !matches!(
            ui.get_update_status().as_str(),
            "updates.checking" | "updates.installing" | "updates.ready"
        )
}

/// GitHub's latest release, None when it could not be asked. That is never a
/// draft or a prerelease, which only the button in Settings finds, nor a tag
/// whose files are not built yet.
fn published() -> Option<Vec<u8>> {
    let latest = "https://api.github.com/repos/HackingCZE/PC_TV_port/releases/latest";
    let output = Command::new("wget")
        .args(["-q", "-T", "15", "-t", "1", "-O", "-", "--", latest])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    Some(output.stdout)
}

/// The version and the notes of a full release. A tag such as v0.3.0-rc.1 is
/// none, whatever it is marked as.
fn full(json: &[u8]) -> Option<(Version, String)> {
    let release: serde_json::Value = serde_json::from_slice(json).ok()?;
    let version = Version::parse(release["tag_name"].as_str()?.strip_prefix('v')?).ok()?;
    let notes = release["body"].as_str().unwrap_or_default().to_owned();
    (release["prerelease"] == false && version.pre.is_empty()).then_some((version, notes))
}

fn offer(ui: &Ui, version: &str, notes: &str) {
    // One that was undone is not offered again by itself. Settings still can.
    if !wanted(ui) || trial::failed().as_deref() == Some(version) {
        return;
    }
    ui.set_latest(version.into());
    ui.set_update_status("updates.new".into());
    ui.set_update_changes(changes(notes).into());
    if LATER.with_borrow(|later| later != version) {
        show(ui);
    }
}

/// The notice waits until it covers nothing that plays, see `Ui.update-notice`.
pub fn show(ui: &Ui) {
    // Later is selected, for an OK meant for the page below.
    ui.set_update_choice(1);
    ui.set_debian_asks(false);
    ui.set_update_waiting(true);
}

/// The first button does what the one in Settings does, the second nothing.
pub fn answer(window: &MenuWindow, choice: i32) {
    if choice == 0 && !seen() {
        return;
    }
    let ui = window.global::<Ui>();
    ui.set_update_waiting(false);
    if ui.get_debian_asks() {
        debian::answer(window, choice);
    } else if choice == 0 {
        super::activate(window);
    } else {
        LATER.set(ui.get_latest().into());
    }
}

/// Takes the keys while the notice or the progress of an update covers the
/// page, which must not get them unseen.
pub fn key(window: &MenuWindow, text: &str) -> bool {
    let ui = window.global::<Ui>();
    if ui.get_updating() {
        return true;
    }
    if !ui.get_update_notice() {
        return false;
    }
    let is = |keys: &[Key]| {
        let first = text.chars().next();
        keys.iter().any(|key| first == Some(char::from(*key)))
    };
    if is(&[Key::LeftArrow, Key::RightArrow, Key::Tab]) {
        if seen() {
            ui.set_update_choice(1 - ui.get_update_choice());
        }
    } else if is(&[Key::Return]) || text == " " {
        answer(window, ui.get_update_choice());
    } else if is(&[Key::Escape, Key::Backspace, Key::Home]) {
        answer(window, 1);
    }
    true
}

/// After an update that did not start, session.sh is back at the version
/// before it. Settings says so until the next update, a message at each start.
pub fn undone(window: &MenuWindow) {
    if trial::failed().is_some() {
        let status = "updates.undone";
        window.global::<Ui>().set_update_status(status.into());
        if window.get_message().is_empty() {
            window.set_message(t(status).into());
        }
    }
}

/// How much of the notes fits the notice.
const ITEMS: usize = 6;
const LENGTH: usize = 120;

/// The first list of the notes says what is new. Its items are cut to their
/// first sentence and lose their Markdown.
fn changes(notes: &str) -> String {
    let mut items = Vec::new();
    for line in notes.lines() {
        if let Some(item) = line.strip_prefix("- ") {
            items.push(format!("•  {}", plain(item)));
        } else if !items.is_empty() && !line.trim().is_empty() && !line.starts_with(' ') {
            break;
        }
    }
    items.truncate(ITEMS);
    items.join("\n")
}

fn plain(item: &str) -> String {
    let mut text = item.replace("**", "").replace('`', "");
    // [text](address) leaves the text.
    while let Some(middle) = text.find("](") {
        let start = text[..middle].rfind('[');
        let (Some(start), Some(end)) = (start, text[middle..].find(')')) else {
            break;
        };
        text.replace_range(middle..=middle + end, "");
        text.remove(start);
    }
    if let Some(end) = text.find(". ") {
        text.truncate(end + 1);
    }
    if text.chars().count() > LENGTH {
        text = text
            .chars()
            .take(LENGTH)
            .collect::<String>()
            .trim_end()
            .to_owned()
            + "…";
    }
    text
}

#[test]
fn notes_become_a_short_list_of_changes() {
    let notes = "Intro. More.\r\n\r\n**New since 0.2.3**\r\n- **Settings → Sound** chooses the [output](https://a.b/c). It can do more.\r\n  Continued.\r\n- Run `pctv`.\r\n\r\n**Update**\r\n- From 0.2.2: Settings.";
    assert_eq!(
        changes(notes),
        "•  Settings → Sound chooses the output.\n•  Run pctv."
    );
    assert_eq!(changes("Only a sentence."), "");
    assert_eq!(changes(&"- a\n".repeat(20)).lines().count(), ITEMS);
    let long = plain(&"ž".repeat(500));
    assert_eq!(long.chars().count(), LENGTH + 1);
    for odd in ["](", "[a](b", "a](b)"] {
        assert_eq!(plain(odd), odd);
    }
}

#[test]
fn only_a_full_release_is_offered_by_itself() {
    let found = |tag: &str, prerelease: bool| {
        let release = serde_json::json!({"tag_name": tag, "prerelease": prerelease, "body": "- a"});
        full(release.to_string().as_bytes()).map(|(version, notes)| (version.to_string(), notes))
    };
    assert_eq!(found("v0.3.0", false), Some(("0.3.0".into(), "- a".into())));
    assert_eq!(found("v0.3.0", true), None);
    assert_eq!(found("v0.3.0-rc.1", false), None);
    assert_eq!(full(b"{}"), None);
}

#[test]
fn notice_waits_for_the_menu_and_installs_nothing_by_itself() {
    use crate::Page;
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    let press = |pressed: Key| {
        let text: slint::SharedString = pressed.into();
        key(&menu, &text)
    };
    // A video, Chrome and a form being filled in are not covered.
    for page in [Page::Video, Page::Browser, Page::Favorite, Page::Setup] {
        ui.set_page(page);
        offer(&ui, "99.0.0", "- Faster.");
        assert!(!ui.get_update_notice() && !press(Key::Return));
    }
    ui.set_page(Page::Home);
    assert!(ui.get_update_notice());
    assert_eq!(ui.get_update_changes(), "•  Faster.");
    // OK meant for the page below answers Later, and that holds.
    assert!(press(Key::Return));
    assert!(!ui.get_update_notice() && !ui.get_updating());
    offer(&ui, "99.0.0", "");
    assert!(!ui.get_update_notice());
    offer(&ui, "99.0.1", "");
    assert!(ui.get_update_notice());
    press(Key::RightArrow);
    assert_eq!(ui.get_update_choice(), 0);
    // Right after it comes up, arrows and clicks do not reach the installation.
    answer(&menu, 1);
    offer(&ui, "99.0.2", "");
    ui.invoke_update_shown();
    assert!(press(Key::LeftArrow) && ui.get_update_choice() == 1);
    ui.invoke_answer_update(0);
    assert!(ui.get_update_notice() && !ui.get_updating());
    assert!(press(Key::Return) && !ui.get_update_notice());
    ui.set_latest("99.0.1".into());
    // While it installs, every key is taken and nothing else is offered.
    ui.set_update_status("updates.installing".into());
    assert!(press(Key::Escape) && ui.get_updating());
    offer(&ui, "99.0.2", "");
    assert_eq!(ui.get_latest(), "99.0.1");
    ui.set_update_status("updates.new".into());
    ui.set_auto_update(false);
    offer(&ui, "99.0.2", "");
    assert_eq!(ui.get_latest(), "99.0.1");
}

#[test]
fn switch_is_the_last_row_with_and_without_developer() {
    use crate::{Page, Section, navigation};
    i_slint_backend_testing::init_no_event_loop();
    let menu = crate::dashboard(false).unwrap();
    let ui = menu.global::<Ui>();
    ui.set_section(Section::Updates);
    let down: slint::SharedString = Key::DownArrow.into();
    for (developer, row) in [(false, 12), (true, 13)] {
        ui.set_developer(developer);
        navigation::go(&ui, Page::Settings, 11);
        navigation::key(&menu, &down);
        assert_eq!(ui.get_focus_id(), row);
    }
}
