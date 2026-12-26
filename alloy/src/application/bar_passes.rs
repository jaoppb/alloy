//! Making room for the scrollbars (#468): a bar narrows the page, which can
//! call for the other one, so the page is laid out until the bars it needs are
//! the bars it has. A bar is never taken back, so that ends within three passes,
//! and a page that needs none is laid out once.

use browser::{ScrollBars, ScrollLocks};
use graphics::{AU_PER_PX, Au, Size, SurfaceSize};
use region::ScrollAxis;

/// The surface a page is shown on, and what a scrollbar strip would take of it.
#[derive(Clone, Copy)]
pub struct Gutter {
    surface: SurfaceSize,
    /// In whole pixels; zero where there are no scrollbars.
    thickness: u32,
}

/// A surface that is never given scrollbars.
impl From<SurfaceSize> for Gutter {
    fn from(surface: SurfaceSize) -> Self {
        Self {
            surface,
            thickness: 0,
        }
    }
}

impl Gutter {
    pub fn new(surface: SurfaceSize, thickness: Au) -> Self {
        Self {
            surface,
            thickness: u32::try_from(thickness.raw() / AU_PER_PX).unwrap_or(0),
        }
    }

    pub const fn surface(self) -> SurfaceSize {
        self.surface
    }

    /// What is left for the page beside `bars`.
    pub fn beside(self, bars: ScrollBars) -> SurfaceSize {
        let taken = |axis| {
            if bars.contains(axis) {
                self.thickness
            } else {
                0
            }
        };
        let width = self
            .surface
            .width()
            .saturating_sub(taken(ScrollAxis::Vertical));
        let height = self
            .surface
            .height()
            .saturating_sub(taken(ScrollAxis::Horizontal));
        SurfaceSize::new(width, height).unwrap_or(self.surface)
    }

    /// The bars a `page` in `viewport` calls for, among those the surface can
    /// hold: a strip must leave the page something.
    pub fn bars_for(self, page: Size, viewport: Size, locks: ScrollLocks) -> ScrollBars {
        let thickness = self.thickness;
        if thickness == 0 || self.surface.width() <= thickness || self.surface.height() <= thickness
        {
            return ScrollBars::NONE;
        }
        ScrollBars::needed(page, viewport, locks)
    }
}

/// Lays out with more bars until `lay_out` calls for no other, and returns that
/// pass and the bars it was given.
pub fn settle<T, E>(
    mut lay_out: impl FnMut(ScrollBars) -> Result<(T, ScrollBars), E>,
) -> Result<(T, ScrollBars), E> {
    let mut bars = ScrollBars::NONE;
    loop {
        let (drawn, needed) = lay_out(bars)?;
        let with_them = bars.union(needed);
        if with_them == bars {
            return Ok((drawn, bars));
        }
        bars = with_them;
    }
}

#[cfg(test)]
mod tests {
    use core::convert::Infallible;

    use browser::ScrollBars;
    use region::ScrollAxis::{Horizontal, Vertical};

    use super::settle;

    /// The passes taken when each pass calls for what `needed` says of the bars
    /// it was given.
    fn passes(needed: impl Fn(ScrollBars) -> ScrollBars) -> (usize, ScrollBars) {
        let mut count = 0_usize;
        let settled = settle(|bars| {
            count = count.saturating_add(1);
            Ok::<_, Infallible>(((), needed(bars)))
        });
        (count, settled.map_or(ScrollBars::NONE, |((), bars)| bars))
    }

    #[test]
    fn a_page_that_fits_is_laid_out_once() {
        assert_eq!(passes(|_| ScrollBars::NONE), (1, ScrollBars::NONE));
    }

    #[test]
    fn a_bar_that_calls_for_the_other_takes_three_passes() {
        let both = ScrollBars::NONE.with(Vertical).with(Horizontal);

        let taken = passes(|bars| {
            if bars.contains(Vertical) {
                both
            } else {
                ScrollBars::NONE.with(Vertical)
            }
        });

        assert_eq!(taken, (3, both));
    }

    #[test]
    fn a_bar_the_narrower_page_no_longer_needs_stays() {
        let vertical = ScrollBars::NONE.with(Vertical);

        let taken = passes(|bars| {
            if bars == ScrollBars::NONE {
                vertical
            } else {
                ScrollBars::NONE
            }
        });

        assert_eq!(taken, (2, vertical));
    }
}
