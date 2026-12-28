//! [`Clock`] — the session's time, as a port so that what depends on it (a
//! held pointer, the age of a kept page) is testable without waiting.

use std::time::Duration;

/// Time since some fixed moment of the session.
pub trait Clock {
    fn elapsed(&self) -> Duration;
}
