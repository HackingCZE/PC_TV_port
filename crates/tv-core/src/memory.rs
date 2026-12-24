use crate::protocol::App;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const COUNTDOWN: Duration = Duration::from_secs(30);
/// No new warning for this long after Cancel, or after a round that closed all
/// it could.
const PAUSE: Duration = Duration::from_secs(300);
/// How long an app may take to close before the next one is asked. One that
/// waits for an answer, such as whether to leave a page, stays open.
const CLOSING: Duration = Duration::from_secs(15);
/// The kernel counts the memory as free a moment after the app has ended.
const SETTLE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    total_kib: u64,
    available_kib: u64,
}

impl Memory {
    pub fn from_kib(total: u64, available: u64) -> Option<Self> {
        (total > 0 && available <= total).then_some(Self {
            total_kib: total,
            available_kib: available,
        })
    }

    pub fn total_kib(self) -> u64 {
        self.total_kib
    }

    pub fn available_kib(self) -> u64 {
        self.available_kib
    }

    pub fn used_percent(self) -> f64 {
        (self.total_kib - self.available_kib) as f64 * 100.0 / self.total_kib as f64
    }

    pub fn above_limit(self) -> bool {
        u128::from(self.available_kib) * 4 < u128::from(self.total_kib)
    }
}

#[derive(Default)]
pub struct MemoryWatch {
    deadline: Option<Instant>,
}

impl MemoryWatch {
    /// None means normal usage. Zero means the warning period has expired.
    pub fn observe(&mut self, memory: Memory, now: Instant) -> Option<Duration> {
        if !memory.above_limit() {
            self.deadline = None;
            return None;
        }
        let deadline = self.deadline.get_or_insert(now + COUNTDOWN);
        Some(deadline.saturating_duration_since(now))
    }
}

/// An app left open in the background, and since when. A busy one, such as
/// with a file transfer, is never closed by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Idle {
    pub app: App,
    pub since: Instant,
    pub busy: bool,
}

/// The apps that may close by themselves, the least recently used first.
pub fn closable(idle: &[Idle]) -> Vec<Idle> {
    let mut apps: Vec<_> = idle.iter().copied().filter(|app| !app.busy).collect();
    apps.sort_by_key(|app| app.since);
    apps
}

/// What the menu has to do after a reading.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Show no warning.
    Rest,
    /// Show the warning with the time left.
    Warn(Duration),
    /// The time is up. Ask this app to close.
    Close(App),
}

/// Warns about low memory, then closes the apps of the warning one by one for
/// as long as memory stays low. It knows only apps in the background, so the
/// one on the screen, with what it plays, is never among them.
#[derive(Default)]
pub struct MemoryGuard {
    watch: MemoryWatch,
    paused_until: Option<Instant>,
    /// The apps of the warning still to close, once its time is up.
    round: Option<VecDeque<Idle>>,
    /// The app asked to close, and when to go on without waiting for it.
    closing: Option<(App, Instant)>,
}

impl MemoryGuard {
    /// Takes a reading, none when it is unknown or nobody could see a warning.
    pub fn observe(&mut self, memory: Option<Memory>, idle: &[Idle], now: Instant) -> Step {
        let Some(memory) = memory.filter(|memory| memory.above_limit()) else {
            self.reset();
            return Step::Rest;
        };
        if let Some((app, until)) = &mut self.closing {
            if !idle.iter().any(|i| i.app == *app) {
                *until = (*until).min(now + SETTLE);
            }
            if now < *until {
                return Step::Rest;
            }
            self.closing = None;
        }
        if self.round.is_none() {
            if self.paused_until.is_some_and(|until| now < until) {
                return Step::Rest;
            }
            let apps = closable(idle);
            // The first app left open gets a whole countdown.
            if apps.is_empty() {
                self.reset();
                return Step::Rest;
            }
            match self.watch.observe(memory, now) {
                Some(Duration::ZERO) => self.round = Some(apps.into()),
                Some(left) => return Step::Warn(left),
                None => return Step::Rest,
            }
        }
        while let Some(next) = self.round.as_mut().and_then(VecDeque::pop_front) {
            // One opened again or busy since the warning is left alone.
            if idle.contains(&next) {
                self.closing = Some((next.app, now + CLOSING));
                return Step::Close(next.app);
            }
        }
        self.pause(now);
        Step::Rest
    }

    /// The user keeps the apps or takes over: no warning for five minutes.
    pub fn pause(&mut self, now: Instant) {
        self.reset();
        self.paused_until = Some(now + PAUSE);
    }

    fn reset(&mut self) {
        self.watch = MemoryWatch::default();
        self.round = None;
        self.closing = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(available: u64) -> Memory {
        Memory::from_kib(1000, available).unwrap()
    }

    #[test]
    fn rejects_invalid_samples() {
        assert_eq!(Memory::from_kib(0, 0), None);
        assert_eq!(Memory::from_kib(1000, 1001), None);
        assert_eq!(sample(250).used_percent(), 75.0);
    }

    #[test]
    fn only_above_75_percent_starts_a_countdown() {
        let mut watch = MemoryWatch::default();
        let now = Instant::now();
        assert_eq!(watch.observe(sample(251), now), None);
        assert_eq!(watch.observe(sample(250), now), None);
        assert_eq!(
            watch.observe(sample(249), now),
            Some(Duration::from_secs(30))
        );
        assert_eq!(
            watch.observe(sample(200), now + Duration::from_secs(29)),
            Some(Duration::from_secs(1))
        );
        assert_eq!(
            watch.observe(sample(200), now + Duration::from_secs(30)),
            Some(Duration::ZERO)
        );
    }

    #[test]
    fn recovery_cancels_the_old_deadline() {
        let mut watch = MemoryWatch::default();
        let now = Instant::now();
        watch.observe(sample(200), now);
        assert_eq!(
            watch.observe(sample(250), now + Duration::from_secs(20)),
            None
        );
        assert_eq!(
            watch.observe(sample(249), now + Duration::from_secs(31)),
            Some(COUNTDOWN)
        );
    }
}
