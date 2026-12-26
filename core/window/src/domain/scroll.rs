//! [`ScrollDelta`] — how far one wheel or touchpad-pan gesture asks to move,
//! and in which unit.

/// One scroll movement, in the unit the backend reported it in.
///
/// Positive `y` is further down the page and positive `x` is further right, in
/// both units, so a consumer adds the delta to its scroll offset. How many
/// pixels a line is worth is the consumer's choice; this port does not say.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum ScrollDelta {
    /// Wheel steps or text lines, possibly fractional: what the platform reports
    /// when it gives no pixel distance. Windows and X11 report touchpads this
    /// way too.
    Lines(ScrollMovement),
    /// Physical pixels, as a touchpad or high-resolution wheel reports them.
    Pixels(ScrollMovement),
}

/// The signed movement on both axes. Always finite, so a consumer that adds it
/// to an offset cannot poison that offset with `NaN` or an infinity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollMovement {
    x: f64,
    y: f64,
}

impl ScrollMovement {
    /// Builds an offset, or `None` when either axis is not finite.
    #[must_use]
    pub const fn new(x: f64, y: f64) -> Option<Self> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        Some(Self { x, y })
    }

    #[must_use]
    pub const fn x(self) -> f64 {
        self.x
    }

    #[must_use]
    pub const fn y(self) -> f64 {
        self.y
    }
}
