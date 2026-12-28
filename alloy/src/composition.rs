//! What the composition root decides before the loop starts.

use std::num::NonZeroU32;

use window::{SurfaceSize, WindowAttributes, WindowTitle};

use crate::application::pipeline::RenderOptions;
use crate::error::AlloyError;

/// The narrowest the window asks to be: the navigation buttons and a usable
/// address bar (#499).
const MINIMUM_WINDOW_WIDTH: NonZeroU32 = NonZeroU32::MIN.saturating_add(319);

/// The window `alloy <url>` and the e2e golden test both open.
///
/// One shared definition so the caller and the loop's viewport-tracking agree
/// on the starting size.
///
/// # Errors
///
/// [`AlloyError::InvalidDimensions`] only if [`RenderOptions`]'s own defaults
/// were ever changed to zero — not reachable with the values in this crate.
pub fn initial_window_attributes() -> Result<WindowAttributes, AlloyError> {
    let size = SurfaceSize::new(RenderOptions::DEFAULT_WIDTH, RenderOptions::DEFAULT_HEIGHT)
        .ok_or(AlloyError::InvalidDimensions)?;
    let attributes = WindowAttributes::new(WindowTitle::from("alloy"), size);
    Ok(attributes.with_minimum_width(MINIMUM_WINDOW_WIDTH))
}
