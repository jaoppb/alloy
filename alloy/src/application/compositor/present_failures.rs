//! How long a failing presenter is retried (#236).

/// What to do after a present failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retry {
    /// Ask the window for a redraw, which presents the kept frame again.
    Redraw,
    /// Too many failures in a row: wait for the system to ask, or for new
    /// damage, so a permanent failure does not spin the loop.
    Wait,
}

/// Presents that failed in a row; a success starts over.
#[derive(Clone, Copy, Debug)]
pub struct PresentFailures(u8);

impl PresentFailures {
    pub const NONE: Self = Self(0);
    const REDRAWS: u8 = 3;

    pub const fn record(&mut self) -> Retry {
        self.0 = self.0.saturating_add(1);
        if self.0 > Self::REDRAWS {
            return Retry::Wait;
        }
        Retry::Redraw
    }
}
