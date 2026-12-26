//! The images a live page currently knows about: loading, decoded, or failed
//! (moved from `alloy` by #111, extended by #83).

use std::collections::HashMap;
use std::sync::Arc;

use css::SnapshotId;
use graphics::{Color, Framebuffer, GraphicsError, ImageId, ImageProvider, SurfaceSize};

use super::shared_frames::{DecodedPicture, SharedFrame, SharedFrames};

/// The [`ImageId`] of the `<img>` at `node`: its node's index. The one place
/// the key is made — the discoverer requests under it, layout's natural-size
/// lookup and the painter look it up (issue #83).
#[must_use]
pub fn image_id_of(node: SnapshotId) -> ImageId {
    ImageId::new(u32::try_from(node.index()).unwrap_or(u32::MAX))
}

/// How many bytes of decoded pixels one page may keep (#204).
///
/// The wire and PNG limits bound one image; this bounds their sum. Identical pictures share one
/// frame and count once. Images are admitted as they arrive, so which one is
/// refused on a page over budget can differ between loads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageBudget(usize);

impl ImageBudget {
    /// 256 MiB.
    pub const DEFAULT: Self = Self::of_bytes(256 * 1024 * 1024);

    /// A budget of `bytes` bytes.
    #[must_use]
    pub const fn of_bytes(bytes: usize) -> Self {
        Self(bytes)
    }
}

impl Default for ImageBudget {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A decoded image the page's [`ImageBudget`] has no room for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("image needs {needed} bytes and the page's image budget has {remaining} left")]
pub struct ImageBudgetExceeded {
    needed: usize,
    remaining: usize,
}

impl ImageBudgetExceeded {
    pub(super) const fn new(needed: usize, remaining: usize) -> Self {
        Self { needed, remaining }
    }
}

/// The images a page references, by [`ImageId`]: still loading, decoded —
/// shared by pointer so a relayout snapshots them without copying pixel
/// buffers — or failed (issue #83).
///
/// Wraps the map so no caller manipulates the backing collection
/// directly (CLAUDE.md: first-class collections, no naked primitives).
#[derive(Clone, Debug, Default)]
pub struct ImageStore {
    images: HashMap<ImageId, StoredImage>,
    budget: ImageBudget,
    frames: SharedFrames,
}

/// One image's entry.
#[derive(Clone, Debug)]
enum StoredImage {
    Loading,
    Decoded(SharedFrame),
    Failed,
}

/// What has become of one image a page references — what layout needs to
/// size an `<img>` and decide whether it shows its `alt` text (issue #83).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageState {
    /// Discovered and requested; no answer yet.
    Loading,
    /// Decoded, with the image's pixel size.
    Decoded(SurfaceSize),
    /// The fetch or the decode failed; it will not be retried.
    Failed,
}

impl StoredImage {
    fn state(&self) -> ImageState {
        match self {
            Self::Loading => ImageState::Loading,
            Self::Decoded(shared) => ImageState::Decoded(shared.frame().size()),
            Self::Failed => ImageState::Failed,
        }
    }

    const fn shared(&self) -> Option<&SharedFrame> {
        match self {
            Self::Decoded(shared) => Some(shared),
            Self::Loading | Self::Failed => None,
        }
    }

    fn frame(&self) -> Option<Arc<Framebuffer>> {
        match self {
            Self::Decoded(shared) => Some(Arc::clone(shared.frame())),
            Self::Loading | Self::Failed => None,
        }
    }
}

impl ImageStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty store holding at most `budget` of decoded pixels.
    #[must_use]
    pub fn with_budget(budget: ImageBudget) -> Self {
        Self {
            budget,
            ..Self::default()
        }
    }

    /// Records the decoded pixels for `id`, whatever was known before.
    ///
    /// # Errors
    ///
    /// [`ImageBudgetExceeded`] when the pixels do not fit in what is left of
    /// the budget; nothing about `id` changes.
    pub fn insert(
        &mut self,
        id: ImageId,
        picture: impl Into<DecodedPicture>,
    ) -> Result<(), ImageBudgetExceeded> {
        let replaced = self.images.get(&id).and_then(StoredImage::shared);
        let shared = self.frames.admit(picture.into(), replaced, self.budget.0)?;
        self.images.insert(id, StoredImage::Decoded(shared));
        Ok(())
    }

    /// Marks `id` as loading unless anything is already known about it, so
    /// layout tells a requested image from an unavailable one: it waits for the
    /// first instead of showing its `alt` text.
    pub fn mark_loading(&mut self, id: ImageId) {
        self.images.entry(id).or_insert(StoredImage::Loading);
    }

    /// Records that `id` will never be decoded: its fetch or its decode
    /// failed. Decoded pixels are never thrown away for it.
    pub fn mark_failed(&mut self, id: ImageId) {
        let entry = self.images.entry(id).or_insert(StoredImage::Failed);
        if matches!(entry, StoredImage::Decoded(_)) {
            return;
        }
        *entry = StoredImage::Failed;
    }

    /// Whether some image is still on its way.
    #[must_use]
    pub fn is_loading(&self) -> bool {
        self.images
            .values()
            .any(|stored| matches!(stored, StoredImage::Loading))
    }

    /// Gives up every image on its way: each counts as failed.
    pub fn fail_loading(&mut self) {
        for stored in self.images.values_mut() {
            if matches!(stored, StoredImage::Loading) {
                *stored = StoredImage::Failed;
            }
        }
    }

    /// Forgets `id`, letting go of its pixels.
    pub fn forget(&mut self, id: ImageId) {
        let removed = self.images.remove(&id);
        if let Some(shared) = removed.as_ref().and_then(StoredImage::shared) {
            self.frames.release(shared);
        }
    }

    /// The decoded pictures, each once however many images show it.
    pub fn pictures(&self) -> impl Iterator<Item = &Arc<Framebuffer>> {
        self.frames.pictures()
    }

    /// The picture held that is equal to `picture`, if any.
    pub(crate) fn twin(&self, picture: &DecodedPicture) -> Option<Arc<Framebuffer>> {
        self.frames.twin_of(picture)
    }

    /// Forgets every image (a new navigation starts from nothing).
    pub fn clear(&mut self) {
        self.images.clear();
        self.frames = SharedFrames::default();
    }

    /// What has become of `id`, or `None` for an image this page never
    /// referenced.
    #[must_use]
    pub fn state(&self, id: ImageId) -> Option<ImageState> {
        self.images.get(&id).map(StoredImage::state)
    }

    /// An immutable [`ImageProvider`] over the decoded images; every other id
    /// resolves to the placeholder.
    #[must_use]
    pub fn snapshot(&self) -> StoreSnapshot {
        let frames = self
            .images
            .iter()
            .filter_map(|(id, stored)| stored.frame().map(|frame| (*id, frame)))
            .collect();
        StoreSnapshot {
            frames,
            placeholder: Arc::new(placeholder_framebuffer()),
        }
    }
}

/// A point-in-time [`ImageProvider`] built by [`ImageStore::snapshot`]; an id
/// with no entry resolves to the transparent placeholder, never an error.
#[derive(Clone, Debug)]
pub struct StoreSnapshot {
    frames: HashMap<ImageId, Arc<Framebuffer>>,
    placeholder: Arc<Framebuffer>,
}

impl ImageProvider for StoreSnapshot {
    fn get(&self, image: ImageId) -> Result<Arc<Framebuffer>, GraphicsError> {
        let frame = self.frames.get(&image).unwrap_or(&self.placeholder);
        Ok(Arc::clone(frame))
    }
}

/// A 1×1, fully transparent placeholder.
///
/// The painter emits a `DrawImage` command only for a decoded image, but a
/// backend resolves ids against a snapshot taken at another moment than the
/// display list was built: any id must resolve to *something*, never an
/// error, or one late or superseded image would fail the whole frame.
// "genuinely impossible state" `.expect()` carve-out CLAUDE.md documents:
// 1x1 is a compile-time-known-valid, non-zero surface size (same pattern as
// core/css/src/infrastructure/ua_sheet.rs). Private: an impossible-state
// `.expect()` is only defensible for a module's own callers.
#[allow(clippy::expect_used)]
#[must_use]
fn placeholder_framebuffer() -> Framebuffer {
    let size = SurfaceSize::new(1, 1).expect("1×1 is always a valid, non-zero surface size");
    Framebuffer::filled(size, Color::TRANSPARENT)
        .expect("a freshly built 1×1 framebuffer always fits its own pixel buffer")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use graphics::{Color, Framebuffer, ImageId, ImageProvider, SurfaceSize};

    use super::{ImageBudget, ImageState, ImageStore};

    fn red_pixel() -> Framebuffer {
        let size = SurfaceSize::new(1, 1).unwrap();
        Framebuffer::filled(size, Color::rgb(255, 0, 0)).unwrap()
    }

    #[test]
    fn marking_loading_never_overwrites_a_decoded_frame() {
        let id = ImageId::new(7);
        let mut store = ImageStore::new();
        store.insert(id, red_pixel()).unwrap();
        store.mark_loading(id);
        let frame = store.snapshot().get(id).unwrap();
        assert_eq!(frame.as_rgba8(), red_pixel().as_rgba8());
    }

    #[test]
    fn an_unknown_id_resolves_to_the_placeholder_instead_of_failing() {
        let snapshot = ImageStore::new().snapshot();
        assert!(snapshot.get(ImageId::new(1)).is_ok());
    }

    #[test]
    fn a_reserved_image_is_loading_until_decoded() {
        let id = ImageId::new(2);
        let mut store = ImageStore::new();
        store.mark_loading(id);
        assert_eq!(store.state(id), Some(ImageState::Loading));
        store.insert(id, red_pixel()).unwrap();
        let size = SurfaceSize::new(1, 1).unwrap();
        assert_eq!(store.state(id), Some(ImageState::Decoded(size)));
    }

    #[test]
    fn a_failed_image_is_failed_and_paints_the_placeholder() {
        let id = ImageId::new(4);
        let mut store = ImageStore::new();
        store.mark_loading(id);
        store.mark_failed(id);
        assert_eq!(store.state(id), Some(ImageState::Failed));
        let frame = store.snapshot().get(id).unwrap();
        assert_eq!(frame.size(), SurfaceSize::new(1, 1).unwrap());
    }

    #[test]
    fn a_failure_never_discards_decoded_pixels() {
        let id = ImageId::new(5);
        let mut store = ImageStore::new();
        store.insert(id, red_pixel()).unwrap();
        store.mark_failed(id);
        assert!(matches!(store.state(id), Some(ImageState::Decoded(_))));
    }

    #[test]
    fn an_image_the_page_never_referenced_has_no_state() {
        assert_eq!(ImageStore::new().state(ImageId::new(9)), None);
    }

    #[test]
    fn clear_forgets_every_image() {
        let id = ImageId::new(3);
        let mut store = ImageStore::new();
        store.mark_loading(id);
        store.clear();
        assert_eq!(store.state(id), None);
    }

    #[test]
    fn marking_loading_never_overwrites_a_failed_entry() {
        let id = ImageId::new(8);
        let mut store = ImageStore::new();
        store.mark_failed(id);
        store.mark_loading(id);
        assert_eq!(store.state(id), Some(ImageState::Failed));
    }

    #[test]
    fn a_failed_image_can_still_be_decoded_later() {
        let id = ImageId::new(10);
        let mut store = ImageStore::new();
        store.mark_failed(id);
        store.insert(id, red_pixel()).unwrap();
        let size = SurfaceSize::new(1, 1).unwrap();
        assert_eq!(store.state(id), Some(ImageState::Decoded(size)));
    }

    #[test]
    fn an_image_over_the_remaining_budget_is_refused_and_not_stored() {
        let mut store = ImageStore::with_budget(ImageBudget::of_bytes(4));
        store.insert(ImageId::new(1), red_pixel()).unwrap();
        let refused = ImageId::new(2);
        store.mark_loading(refused);

        assert!(store.insert(refused, pixel(Color::WHITE)).is_err());
        assert_eq!(store.state(refused), Some(ImageState::Loading));
    }

    #[test]
    fn replacing_an_image_and_clearing_give_its_bytes_back() {
        let id = ImageId::new(1);
        let mut store = ImageStore::with_budget(ImageBudget::of_bytes(4));
        store.insert(id, red_pixel()).unwrap();

        assert!(store.insert(id, red_pixel()).is_ok());
        store.clear();
        assert!(store.insert(ImageId::new(2), red_pixel()).is_ok());
    }

    fn pixel(color: Color) -> Framebuffer {
        Framebuffer::filled(SurfaceSize::new(1, 1).unwrap(), color).unwrap()
    }

    #[test]
    fn a_repeated_picture_is_kept_once_and_counted_once() {
        let mut store = ImageStore::with_budget(ImageBudget::of_bytes(4));
        for index in 0..70 {
            store.insert(ImageId::new(index), red_pixel()).unwrap();
        }

        let snapshot = store.snapshot();
        let first = snapshot.get(ImageId::new(0)).unwrap();
        let last = snapshot.get(ImageId::new(69)).unwrap();
        assert!(std::sync::Arc::ptr_eq(&first, &last));
    }

    #[test]
    fn the_same_bytes_in_another_shape_are_another_picture() {
        let wide = Framebuffer::filled(SurfaceSize::new(2, 1).unwrap(), Color::WHITE).unwrap();
        let tall = Framebuffer::filled(SurfaceSize::new(1, 2).unwrap(), Color::WHITE).unwrap();
        let mut store = ImageStore::with_budget(ImageBudget::of_bytes(8));
        store.insert(ImageId::new(1), wide).unwrap();

        assert!(store.insert(ImageId::new(2), tall).is_err());
    }

    #[test]
    fn a_shared_pictures_bytes_come_back_only_with_its_last_user() {
        let (first, second) = (ImageId::new(1), ImageId::new(2));
        let third = ImageId::new(3);
        let mut store = ImageStore::with_budget(ImageBudget::of_bytes(8));
        store.insert(first, red_pixel()).unwrap();
        store.insert(second, red_pixel()).unwrap();
        store.insert(first, pixel(Color::WHITE)).unwrap();

        assert!(store.insert(third, pixel(Color::TRANSPARENT)).is_err());
        store.insert(second, pixel(Color::WHITE)).unwrap();
        assert!(store.insert(third, pixel(Color::TRANSPARENT)).is_ok());
    }

    #[test]
    fn a_full_store_takes_a_replacement_that_frees_its_own_room() {
        let id = ImageId::new(1);
        let mut store = ImageStore::with_budget(ImageBudget::of_bytes(4));
        store.insert(id, red_pixel()).unwrap();

        assert!(store.insert(id, pixel(Color::WHITE)).is_ok());
    }
}
