use std::time::{Duration, Instant};

const COUNTDOWN: Duration = Duration::from_secs(30);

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
