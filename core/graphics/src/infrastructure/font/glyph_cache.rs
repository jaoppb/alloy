//! [`GlyphCache`] — rasterized glyph bitmaps, bounded by coverage bytes (#235).
//!
//! A pure memo: a glyph's bitmap depends only on its face, its size and its
//! index, so a hit is byte-identical to rasterizing
//! again. When the next bitmap would not fit, the whole cache is emptied: a
//! page of one script never gets near [`CAPACITY_BYTES`], so tracking what was
//! used least recently would not pay for itself.
//!
//! Glyph bounds are memoized beside the bitmaps (#436): a backend asks for them
//! for every glyph of a page, visible or not, and reading an outline each time
//! costs far more than a lookup. A page chooses its sizes, so their number is
//! limited too: at [`MAXIMUM_BOUNDS`] they are emptied, like the bitmaps.

use std::collections::BTreeMap;

use crate::domain::font::{FontId, FontSize, GlyphBitmap, GlyphId};
use crate::domain::geometry::Rect;

/// How many coverage bytes are kept — about 20,000 glyphs at 16px.
pub(super) const CAPACITY_BYTES: usize = 4 * 1024 * 1024;

/// How many glyph bounds are kept.
pub(super) const MAXIMUM_BOUNDS: usize = 65_536;

/// One glyph of one face at one size.
pub(super) type GlyphKey = (FontId, FontSize, GlyphId);

pub(super) struct GlyphCache {
    bitmaps: BTreeMap<GlyphKey, GlyphBitmap>,
    bounds: BTreeMap<GlyphKey, Option<Rect>>,
    held_bytes: usize,
    capacity_bytes: usize,
    rasterized: u64,
}

impl Default for GlyphCache {
    fn default() -> Self {
        Self::with_capacity(CAPACITY_BYTES)
    }
}

impl GlyphCache {
    const fn with_capacity(capacity_bytes: usize) -> Self {
        Self {
            bitmaps: BTreeMap::new(),
            bounds: BTreeMap::new(),
            held_bytes: 0,
            capacity_bytes,
            rasterized: 0,
        }
    }

    pub(super) fn get(&self, key: GlyphKey) -> Option<GlyphBitmap> {
        self.bitmaps.get(&key).cloned()
    }

    /// Records a freshly rasterized bitmap. One larger than the whole capacity
    /// is counted but not kept.
    pub(super) fn insert(&mut self, key: GlyphKey, bitmap: &GlyphBitmap) {
        self.rasterized = self.rasterized.saturating_add(1);
        let bytes = bitmap.byte_len();
        if bytes > self.capacity_bytes {
            return;
        }
        if self.held_bytes.saturating_add(bytes) > self.capacity_bytes {
            self.clear();
        }
        let replaced = self.bitmaps.insert(key, bitmap.clone());
        let released = replaced.map_or(0, |old| old.byte_len());
        self.held_bytes = self
            .held_bytes
            .saturating_sub(released)
            .saturating_add(bytes);
    }

    /// The bounds of `glyph`, calling `measure` only the first time. `None` is
    /// a glyph that paints nothing, and is remembered like any other answer.
    pub(super) fn bounds_or_measure(
        &mut self,
        key: GlyphKey,
        measure: impl FnOnce() -> Option<Rect>,
    ) -> Option<Rect> {
        if self.bounds.len() >= MAXIMUM_BOUNDS && !self.bounds.contains_key(&key) {
            self.bounds.clear();
        }
        *self.bounds.entry(key).or_insert_with(measure)
    }

    pub(super) fn clear(&mut self) {
        self.bounds.clear();
        self.bitmaps.clear();
        self.held_bytes = 0;
    }

    /// How many bitmaps have been rasterized and offered to this cache.
    pub(super) const fn rasterized(&self) -> u64 {
        self.rasterized
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::{FontId, FontSize, GlyphBitmap, GlyphCache, GlyphId, GlyphKey, MAXIMUM_BOUNDS};
    use crate::domain::geometry::Point;
    use crate::domain::unit::Au;

    const FONT: FontId = FontId::new(1);
    const SIZE: FontSize = FontSize::new(Au::from_raw(1024));

    const fn key(glyph: u16) -> GlyphKey {
        (FONT, SIZE, GlyphId::new(glyph))
    }

    fn bitmap(side: u32) -> GlyphBitmap {
        let cells = usize::try_from(side.saturating_mul(side)).expect("small");
        GlyphBitmap::new(side, side, vec![7; cells], Point::ORIGIN).expect("sized to fit")
    }

    #[test]
    fn a_bitmap_is_returned_as_inserted() {
        let mut cache = GlyphCache::with_capacity(64);
        cache.insert(key(1), &bitmap(4));
        assert_eq!(cache.get(key(1)), Some(bitmap(4)));
        assert_eq!(cache.get(key(2)), None);
        assert_eq!(cache.get((FontId::new(2), SIZE, GlyphId::new(1))), None);
        assert_eq!(cache.get((FONT, FontSize::ZERO, GlyphId::new(1))), None);
    }

    #[test]
    fn overflowing_the_capacity_empties_the_cache_before_inserting() {
        let mut cache = GlyphCache::with_capacity(32);
        cache.insert(key(1), &bitmap(4));
        cache.insert(key(2), &bitmap(4));
        assert!(cache.get(key(1)).is_some(), "32 bytes fit");

        cache.insert(key(3), &bitmap(4));

        assert_eq!(cache.get(key(1)), None);
        assert_eq!(cache.get(key(2)), None);
        assert_eq!(cache.get(key(3)), Some(bitmap(4)));
        assert_eq!(cache.held_bytes, 16);
    }

    #[test]
    fn a_bitmap_larger_than_the_capacity_is_not_kept_and_evicts_nothing() {
        let mut cache = GlyphCache::with_capacity(32);
        cache.insert(key(1), &bitmap(4));
        cache.insert(key(2), &bitmap(8));
        assert!(cache.get(key(1)).is_some());
        assert_eq!(cache.get(key(2)), None);
        assert_eq!(cache.rasterized(), 2);
    }

    #[test]
    fn replacing_an_entry_does_not_count_its_bytes_twice() {
        let mut cache = GlyphCache::with_capacity(32);
        cache.insert(key(1), &bitmap(4));
        cache.insert(key(1), &bitmap(4));
        assert_eq!(cache.held_bytes, 16);
    }

    #[test]
    fn the_bounds_of_many_sizes_stay_within_their_limit() {
        let mut cache = GlyphCache::with_capacity(32);
        for raw in 1..=100_000 {
            let size = FontSize::new(Au::from_raw(raw));
            cache.bounds_or_measure((FONT, size, GlyphId::new(1)), || None);
            assert!(cache.bounds.len() <= MAXIMUM_BOUNDS);
        }
    }
}
