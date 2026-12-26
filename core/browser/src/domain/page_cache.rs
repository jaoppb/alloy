//! The pages left behind, held for back and forward (#500).
//!
//! Least recently shown first. A kept page has no layout and no link regions:
//! both are made again when it returns.

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use graphics::Framebuffer;

use crate::domain::{DecodedPicture, Document, DocumentKey};

/// How many pages are kept besides the one shown.
pub const KEPT_PAGES_LIMIT: usize = 6;

/// How many bytes those pages may hold: decoded pictures plus HTML and CSS
/// source. A picture they share, or share with the page shown, counts once.
pub const KEPT_BYTES_LIMIT: usize = 256 * 1024 * 1024;

#[derive(Clone, Copy, Debug)]
pub struct CacheLimits {
    pub pages: usize,
    pub bytes: usize,
}

impl Default for CacheLimits {
    fn default() -> Self {
        Self {
            pages: KEPT_PAGES_LIMIT,
            bytes: KEPT_BYTES_LIMIT,
        }
    }
}

#[derive(Debug)]
struct KeptPage {
    key: DocumentKey,
    document: Document,
    left_at: Duration,
}

#[derive(Debug, Default)]
pub struct PageCache {
    pages: VecDeque<KeptPage>,
    limits: CacheLimits,
}

impl PageCache {
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.pages.len()
    }

    #[cfg(test)]
    pub(crate) const fn limit_to(&mut self, limits: CacheLimits) {
        self.limits = limits;
    }

    /// Holds `document`, unless it alone is over the byte limit. The limits are
    /// applied by [`Self::enforce`].
    pub(crate) fn keep(&mut self, key: DocumentKey, document: Document, left_at: Duration) {
        self.remove(key);
        let alone = bytes_of(std::iter::once(&document), &HashSet::new());
        if alone > self.limits.bytes {
            tracing::debug!(bytes = alone, "page too large to keep");
            return;
        }
        self.pages.push_back(KeptPage {
            key,
            document,
            left_at,
        });
    }

    /// Drops the least recently shown pages until both limits hold. `shown`
    /// costs nothing, nor do the pictures it holds.
    pub(crate) fn enforce(&mut self, shown: Option<&Document>) {
        let held: HashSet<_> = shown.into_iter().flat_map(pictures_of).collect();
        while self.pages.len() > self.limits.pages || self.bytes(&held) > self.limits.bytes {
            if self.pages.pop_front().is_none() {
                return;
            }
        }
    }

    fn bytes(&self, held: &HashSet<usize>) -> usize {
        bytes_of(self.pages.iter().map(|page| &page.document), held)
    }

    /// When the page of `key` was left, if it is kept.
    pub(crate) fn left_at(&self, key: DocumentKey) -> Option<Duration> {
        self.pages
            .iter()
            .find(|page| page.key == key)
            .map(|page| page.left_at)
    }

    pub(crate) fn take(&mut self, key: DocumentKey) -> Option<Document> {
        let at = self.pages.iter().position(|page| page.key == key)?;
        self.pages.remove(at).map(|page| page.document)
    }

    pub(crate) fn remove(&mut self, key: DocumentKey) {
        self.pages.retain(|page| page.key != key);
    }

    /// Drops the pages no history entry can reach any more.
    pub(crate) fn retain(&mut self, reachable: &[DocumentKey]) {
        self.pages.retain(|page| reachable.contains(&page.key));
    }

    /// The kept copy of the pixels of `picture`, so that they are held once.
    pub(crate) fn twin(&self, picture: &DecodedPicture) -> Option<Arc<Framebuffer>> {
        self.pages
            .iter()
            .find_map(|page| page.document.images().twin(picture))
    }
}

fn pictures_of(document: &Document) -> impl Iterator<Item = usize> + '_ {
    document
        .images()
        .pictures()
        .map(|frame| Arc::as_ptr(frame).addr())
}

fn bytes_of<'a>(documents: impl Iterator<Item = &'a Document>, held: &HashSet<usize>) -> usize {
    let mut counted = held.clone();
    let mut bytes = 0_usize;
    for document in documents {
        bytes = bytes.saturating_add(document.source_bytes());
        for frame in document.images().pictures() {
            if counted.insert(Arc::as_ptr(frame).addr()) {
                bytes = bytes.saturating_add(frame.as_rgba8().len());
            }
        }
    }
    bytes
}
