//! Clock trait. The engine gets the time through it, so tests can use a fake clock.

use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// A source of the monotonic time and the wall-clock time.
pub trait Clock: Send + 'static {
    /// Returns the monotonic time. The scheduler uses it.
    fn now(&self) -> Instant;

    /// Returns the wall-clock time in nanoseconds since the Unix epoch.
    ///
    /// On Linux this is `CLOCK_REALTIME`, the clock of the kernel receive timestamps.
    fn realtime_ns(&self) -> u64;

    /// Returns the wall-clock time in milliseconds since the Unix epoch.
    fn realtime_ms(&self) -> u64 {
        self.realtime_ns() / 1_000_000
    }
}

/// The clock of the operating system.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn realtime_ns(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64)
    }
}

#[cfg(any(test, feature = "test-util"))]
pub use fake::FakeClock;

#[cfg(any(test, feature = "test-util"))]
mod fake {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use super::Clock;

    /// A clock that moves only when a test calls [`FakeClock::advance`].
    ///
    /// All clones show the same time.
    #[derive(Clone, Debug)]
    pub struct FakeClock {
        base: Instant,
        offset_ns: Arc<AtomicU64>,
    }

    impl Default for FakeClock {
        fn default() -> Self {
            Self::new()
        }
    }

    impl FakeClock {
        /// Wall-clock time of a new fake clock, in nanoseconds since the Unix epoch.
        pub const START_REALTIME_NS: u64 = 1_800_000_000_000_000_000;

        /// Returns a clock that shows its start time.
        pub fn new() -> Self {
            Self {
                base: Instant::now(),
                offset_ns: Arc::new(AtomicU64::new(0)),
            }
        }

        /// Moves the monotonic time and the wall-clock time forward.
        pub fn advance(&self, by: Duration) {
            self.offset_ns
                .fetch_add(by.as_nanos() as u64, Ordering::SeqCst);
        }

        fn offset(&self) -> u64 {
            self.offset_ns.load(Ordering::SeqCst)
        }
    }

    impl Clock for FakeClock {
        fn now(&self) -> Instant {
            self.base + Duration::from_nanos(self.offset())
        }

        fn realtime_ns(&self) -> u64 {
            Self::START_REALTIME_NS + self.offset()
        }
    }

    #[cfg(test)]
    #[test]
    fn fake_clock_moves_only_on_advance() {
        let clock = FakeClock::new();
        let other = clock.clone();
        let start = clock.now();
        assert_eq!(clock.now(), start);
        other.advance(Duration::from_millis(1500));
        assert_eq!(clock.now() - start, Duration::from_millis(1500));
        assert_eq!(
            clock.realtime_ns(),
            FakeClock::START_REALTIME_NS + 1_500_000_000
        );
        assert_eq!(clock.realtime_ms(), 1_800_000_001_500);
    }
}
