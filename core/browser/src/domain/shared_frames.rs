//! The decoded pictures behind an [`ImageStore`](super::ImageStore), each kept
//! once however many images show it (#204).

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;

use graphics::Framebuffer;

use super::image_store::ImageBudgetExceeded;

/// Hash of a picture's size and pixels. It only narrows the search: equality is
/// decided by the pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Digest(u64);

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
    // Randomly keyed, so a page cannot craft pictures that share a bucket.
    hasher: RandomState,
    buckets: HashMap<Digest, Vec<Entry>>,
    bytes: usize,
}

impl SharedFrames {
    /// Takes a hold on `frame`'s picture and lets go of `replaced`, unless the
    /// bytes kept afterwards would pass `limit`; then nothing changes.
    pub(super) fn admit(
        &mut self,
        frame: Framebuffer,
        replaced: Option<&SharedFrame>,
        limit: usize,
    ) -> Result<SharedFrame, ImageBudgetExceeded> {
        let digest = Digest(self.hasher.hash_one((
            frame.size().width(),
            frame.size().height(),
            frame.as_rgba8(),
        )));
        let twin = self.twin(digest, &frame);
        let needed = twin.as_ref().map_or_else(|| frame.as_rgba8().len(), |_| 0);
        let freed = replaced.map_or(0, |old| self.freed_by_releasing(old));
        let remaining = limit.saturating_sub(self.bytes.saturating_sub(freed));
        if twin.is_none() && needed > remaining {
            return Err(ImageBudgetExceeded::new(needed, remaining));
        }
        // Held before the release, so replacing a picture by itself keeps it.
        let held = self.hold(digest, twin.unwrap_or_else(|| Arc::new(frame)));
        if let Some(old) = replaced {
            self.release(old);
        }
        Ok(held)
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

    fn release(&mut self, held: &SharedFrame) {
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
