//! [`Clock`] — the session's time, as a port so that what depends on it (a
//! held pointer, the age of a kept page) is testable without waiting.

use std::time::{Duration, Instant};

/// Time since some fixed moment of the session.
pub trait Clock {
    fn elapsed(&self) -> Duration;
}

/// The monotonic clock, counting from its creation.
#[derive(Debug)]
pub struct SessionClock(Instant);

impl Default for SessionClock {
    fn default() -> Self {
        Self(Instant::now())
    }
}

impl Clock for SessionClock {
    fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }
}
