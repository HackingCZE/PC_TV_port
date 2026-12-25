//! A tap is meant for what the TV showed when it was made. One that got stuck,
//! on the phone, in the network or behind a busy menu, is dropped when it is too
//! old. Those that arrive together are carried out one after another.
use crate::{MenuWindow, Ui};
use slint::ComponentHandle;
use std::{
    sync::{LazyLock, Mutex, mpsc},
    time::{Duration, Instant},
};

/// An older tap is dropped. `page` gives the phone the same limit.
pub(super) const LIMIT: Duration = Duration::from_millis(500);
/// From one tap to the next, about the pace of an arrow that is held.
const GAP: Duration = Duration::from_millis(100);

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

/// The TV's own milliseconds, which wrap. The phone learns them from the answers
/// and converts the moment of a tap, so nobody's time of day matters. Never zero.
pub(super) fn clock() -> u32 {
    (START.elapsed().as_millis() as u32).max(1)
}

/// When a tap was made, on the TV's clock.
#[derive(Clone, Copy)]
pub(super) struct Tap(u32);

impl Tap {
    pub(super) fn new(made: u32) -> Self {
        Self::received(made, clock())
    }
    /// Zero comes from a phone that does not know the clock, such as a page opened
    /// before an update. A moment still to come is from before the TV restarted or
    /// slept. Both count from their arrival.
    fn received(made: u32, now: u32) -> Self {
        let ahead = made.wrapping_sub(now) as i32 > 0;
        Self(if made == 0 || ahead { now } else { made })
    }
    fn age(self, now: u32) -> Duration {
        Duration::from_millis(now.wrapping_sub(self.0).into())
    }
}

/// The path without the moment of the tap, and the tap if it is one. Text and
/// its deletions are never dropped.
pub(super) fn split(url: &str) -> (&str, Option<Tap>) {
    let (path, made) = url.split_once("?at=").unwrap_or((url, ""));
    let key = path.strip_prefix("/key/").is_some_and(|k| k != "delete");
    let tap = key || path == "/pointer/click";
    (path, tap.then(|| Tap::new(made.parse().unwrap_or(0))))
}

/// Lets the menu carry out a tap, once the one before has been seen, and waits
/// until it has. False when the menu is gone.
pub(super) fn carry_out(
    menu: &slint::Weak<MenuWindow>,
    tap: Tap,
    action: impl FnOnce(&MenuWindow) + Send + 'static,
) -> bool {
    let mut posted = true;
    in_turn(&LAST, || {
        let (send, done) = mpsc::sync_channel(1);
        posted = menu
            .upgrade_in_event_loop(move |menu| {
                let age = tap.age(clock());
                let fresh = age <= LIMIT;
                if fresh {
                    action(&menu);
                } else {
                    eprintln!("Phone tap dropped, {} ms old", age.as_millis());
                    // Someone is there all the same.
                    menu.global::<Ui>().invoke_activity();
                }
                let _ = send.send(fresh);
            })
            .is_ok();
        // A busy menu drops the tap itself after this time.
        posted && done.recv_timeout(LIMIT).unwrap_or(true)
    });
    posted
}

/// Runs one at a time, at least `GAP` after the last one that said it did something.
fn in_turn(last: &Mutex<Option<Instant>>, run: impl FnOnce() -> bool) {
    let mut last = last.lock().unwrap();
    if let Some(at) = *last {
        std::thread::sleep(GAP.saturating_sub(at.elapsed()));
    }
    if run() {
        *last = Some(Instant::now());
    }
}

#[test]
fn a_taps_age_survives_unknown_and_restarted_clocks() {
    let age = |made, arrived, now| Tap::received(made, arrived).age(now).as_millis();
    assert_eq!(age(1000, 1400, 1450), 450);
    // An older page sends no moment, so only the wait on the TV counts.
    assert_eq!(age(0, 1400, 1450), 50);
    // The TV restarted: its clock is behind the one that the phone knew.
    assert_eq!(age(90_000, 1400, 1450), 50);
    // The clock wraps after 49 days, and a tap can be from before it started.
    assert_eq!(age(u32::MAX - 99, 100, 200), 300);
    assert!(clock() > 0);
}

#[test]
fn only_taps_are_dropped_and_never_typing() {
    let tap = |url| split(url).1.is_some();
    for url in "/key/up /key/ok?at=12 /key/back?at=x /pointer/click?at=9".split(' ') {
        assert!(tap(url), "{url}");
    }
    for url in "/text /key/delete /key/delete?at=1 /pointer/move?x=1&y=2".split(' ') {
        assert!(!tap(url), "{url}");
    }
    assert_eq!(split("/key/ok?at=12").0, "/key/ok");
    assert_eq!(split("/pointer/scroll?y=2").0, "/pointer/scroll?y=2");
}

#[test]
fn taps_that_arrive_together_are_carried_out_apart() {
    let last = Mutex::new(None);
    let mut times = Vec::new();
    for fresh in [true, false, true, true] {
        in_turn(&last, || {
            if fresh {
                times.push(Instant::now());
            }
            fresh
        });
    }
    assert_eq!(times.len(), 3);
    for pair in times.windows(2) {
        assert!(pair[1] - pair[0] >= GAP);
    }
    // A dropped tap takes no turn of its own.
    *last.lock().unwrap() = Instant::now().checked_sub(GAP);
    let start = Instant::now();
    in_turn(&last, || false);
    in_turn(&last, || true);
    assert!(start.elapsed() < GAP);
}
