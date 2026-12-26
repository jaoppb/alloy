//! The decoded pictures behind an [`ImageStore`](super::ImageStore), each kept
//! once however many images show it (#204).

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::sync::{Arc, LazyLock};

use graphics::Framebuffer;

use super::image_store::ImageBudgetExceeded;

/// Hash of a picture's size and pixels. It only narrows the search: equality is
/// decided by the pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Digest(u64);

/// Keys every digest of the process. Random, so a page cannot craft pictures
/// that share a bucket; shared, so a fetch worker's digest means the same to
/// the store that receives it.
static HASHER: LazyLock<RandomState> = LazyLock::new(RandomState::new);

/// A decoded picture and its digest.
///
/// Building one reads every pixel (about 20 ms for 4096x4096), so it is built
/// where the picture is decoded, off the thread that runs the browser (#480).
#[derive(Clone, Debug)]
pub struct DecodedPicture {
    digest: Digest,
    frame: Arc<Framebuffer>,
}

impl DecodedPicture {
    /// Holds `twin`, an equal picture already in memory, instead of its own.
    pub(crate) fn adopt(&mut self, twin: Arc<Framebuffer>) {
        self.frame = twin;
    }
}

impl From<Framebuffer> for DecodedPicture {
    fn from(frame: Framebuffer) -> Self {
        let size = frame.size();
        let digest = Digest(HASHER.hash_one((size.width(), size.height(), frame.as_rgba8())));
        let frame = Arc::new(frame);
        Self { digest, frame }
    }
}

/// One image's hold on a picture in [`SharedFrames`].
#[derive(Clone, Debug)]
pub(super) struct SharedFrame {
    digest: Digest,
    frame: Arc<Framebuffer>,
}

impl SharedFrame {
    pub(super) const fn frame(&self) -> &Arc<Framebuffer> {
        &self.frame
    }
}

#[derive(Clone, Debug)]
struct Entry {
    frame: Arc<Framebuffer>,
    users: usize,
}

/// The distinct pictures, bucketed by [`Digest`] so a new one is compared only
/// with its likely twins, and the bytes they hold.
#[derive(Clone, Debug, Default)]
pub(super) struct SharedFrames {
    buckets: HashMap<Digest, Vec<Entry>>,
    bytes: usize,
}

impl SharedFrames {
    /// Takes a hold on `frame`'s picture and lets go of `replaced`, unless the
    /// bytes kept afterwards would pass `limit`; then nothing changes.
    pub(super) fn admit(
        &mut self,
        picture: DecodedPicture,
        replaced: Option<&SharedFrame>,
        limit: usize,
    ) -> Result<SharedFrame, ImageBudgetExceeded> {
        let DecodedPicture { digest, frame } = picture;
        let twin = self.twin(digest, &frame);
        let needed = twin.as_ref().map_or_else(|| frame.as_rgba8().len(), |_| 0);
        let freed = replaced.map_or(0, |old| self.freed_by_releasing(old));
        let remaining = limit.saturating_sub(self.bytes.saturating_sub(freed));
        if twin.is_none() && needed > remaining {
            return Err(ImageBudgetExceeded::new(needed, remaining));
        }
        // Held before the release, so replacing a picture by itself keeps it.
        let held = self.hold(digest, twin.unwrap_or(frame));
        if let Some(old) = replaced {
            self.release(old);
        }
        Ok(held)
    }

    /// The held picture equal to `picture`, if any.
    pub(super) fn twin_of(&self, picture: &DecodedPicture) -> Option<Arc<Framebuffer>> {
        self.twin(picture.digest, &picture.frame)
    }

    /// Each picture held, once.
    pub(super) fn pictures(&self) -> impl Iterator<Item = &Arc<Framebuffer>> {
        self.buckets.values().flatten().map(|entry| &entry.frame)
    }

    fn twin(&self, digest: Digest, frame: &Framebuffer) -> Option<Arc<Framebuffer>> {
        let bucket = self.buckets.get(&digest)?;
        let entry = bucket.iter().find(|entry| *entry.frame == *frame)?;
        Some(Arc::clone(&entry.frame))
    }

    fn freed_by_releasing(&self, held: &SharedFrame) -> usize {
        let last = self.buckets.get(&held.digest).is_some_and(|bucket| {
            bucket
                .iter()
                .any(|entry| entry.users == 1 && Arc::ptr_eq(&entry.frame, &held.frame))
        });
        if last {
            return held.frame.as_rgba8().len();
        }
        0
    }

    fn hold(&mut self, digest: Digest, frame: Arc<Framebuffer>) -> SharedFrame {
        let held = SharedFrame { digest, frame };
        let bucket = self.buckets.entry(digest).or_default();
        if let Some(entry) = bucket
            .iter_mut()
            .find(|entry| Arc::ptr_eq(&entry.frame, &held.frame))
        {
            entry.users = entry.users.saturating_add(1);
            return held;
        }
        self.bytes = self.bytes.saturating_add(held.frame.as_rgba8().len());
        bucket.push(Entry {
            frame: Arc::clone(&held.frame),
            users: 1,
        });
        held
    }

    pub(super) fn release(&mut self, held: &SharedFrame) {
        self.bytes = self.bytes.saturating_sub(self.freed_by_releasing(held));
        let Some(bucket) = self.buckets.get_mut(&held.digest) else {
            return;
        };
        for entry in bucket.iter_mut() {
            if Arc::ptr_eq(&entry.frame, &held.frame) {
                entry.users = entry.users.saturating_sub(1);
            }
        }
        bucket.retain(|entry| entry.users > 0);
        if bucket.is_empty() {
            self.buckets.remove(&held.digest);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use graphics::{Color, Framebuffer, SurfaceSize};

    use super::{Digest, SharedFrames};

    fn pixel(color: Color) -> Framebuffer {
        Framebuffer::filled(SurfaceSize::new(1, 1).expect("a surface"), color).expect("a pixel")
    }

    #[test]
    fn pictures_that_share_a_digest_are_told_apart_by_their_pixels() {
        let red = pixel(Color::rgb(255, 0, 0));
        let mut frames = SharedFrames::default();
        frames.hold(Digest(0), Arc::new(red.clone()));

        assert!(frames.twin(Digest(0), &pixel(Color::WHITE)).is_none());
        assert!(frames.twin(Digest(0), &red).is_some());
    }
}
