//! What a press on a scrollbar asks the page to do.

use graphics::{AU_PER_PX, Au};
use region::ScrollAxis;

/// One press of an arrow button, as far as one press of an arrow key.
pub const ARROW_STEP: Au = Au::from_raw(40 * AU_PER_PX);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarAction {
    /// Scroll `axis` by a distance, positive further right or down.
    ScrollBy { axis: ScrollAxis, distance: Au },
    /// Put `axis` at an offset.
    ScrollTo { axis: ScrollAxis, offset: Au },
}
