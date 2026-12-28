//! [`SessionClock`] — the [`Clock`] adapter over the system's monotonic time.

use std::time::{Duration, Instant};

use crate::application::clock::Clock;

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
