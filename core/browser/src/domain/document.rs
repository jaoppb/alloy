//! The document a context currently shows, with the sheets fetched and the
//! images requested for it.

use std::cell::OnceCell;

use css::StyleSheetSet;
use dom::DomTree;
use graphics::ImageId;
use network::Url;

use crate::domain::{
    DecodedPicture, ImageBudgetExceeded, ImageRequest, ImageState, ImageStore, Retention,
    StylesheetRequest, StylesheetSlots, SubresourceRequest, Subresources,
};

/// A DOM tree, the base URL its relative references resolve against, and the
/// sheets fetched and images requested for it. A new document starts from none
/// of them.
#[derive(Debug)]
pub struct Document {
    tree: DomTree,
    url: Option<Url>,
    base_url: Option<Url>,
    /// The sheets that arrived, composed from `stylesheets` when next read, so
    /// that answering many of them composes once.
    sheets: OnceCell<StyleSheetSet>,
    stylesheets: StylesheetSlots,
    images: ImageStore,
    requested_images: Vec<ImageRequest>,
    /// Images not to be kept once the page is left.
    unkept_images: Vec<ImageId>,
    markup_bytes: usize,
    retention: Retention,
}

impl Document {
    /// A page loaded from the network, resolving relative references against
    /// its effective `base_url` (`<base href>` already applied).
    #[must_use]
    pub fn loaded(tree: DomTree, url: Url, base_url: Url) -> Self {
        Self::with_base(tree, Some(url), Some(base_url))
    }

    /// A generated page with no URL of its own, such as the error page.
    #[must_use]
    pub fn generated(tree: DomTree) -> Self {
        Self::with_base(tree, None, None)
    }

    fn with_base(tree: DomTree, url: Option<Url>, base_url: Option<Url>) -> Self {
        Self {
            tree,
            url,
            base_url,
            sheets: OnceCell::new(),
            stylesheets: StylesheetSlots::default(),
            images: ImageStore::new(),
            requested_images: Vec::new(),
            unkept_images: Vec::new(),
            markup_bytes: 0,
            retention: Retention::Keep,
        }
    }

    /// The parsed markup.
    #[must_use]
    pub const fn tree(&self) -> &DomTree {
        &self.tree
    }

    /// The document's own address; `<base href>` does not move it. `None` for
    /// a generated page.
    #[must_use]
    pub const fn url(&self) -> Option<&Url> {
        self.url.as_ref()
    }

    /// The same document at another of its own addresses (a section jump).
    pub fn move_to(&mut self, url: Url) {
        self.url = Some(url);
    }

    /// Where relative references resolve; `None` for a generated page.
    #[must_use]
    pub const fn base_url(&self) -> Option<&Url> {
        self.base_url.as_ref()
    }

    /// The external stylesheets absorbed so far, at author precedence.
    #[must_use]
    pub fn sheets(&self) -> &StyleSheetSet {
        self.sheets.get_or_init(|| self.stylesheets.composed())
    }

    /// The images this document requested, with what became of each.
    #[must_use]
    pub const fn images(&self) -> &ImageStore {
        &self.images
    }

    /// The size of the markup this was parsed from, and whether the page may
    /// be kept at all.
    #[must_use]
    pub const fn answered_with(mut self, markup_bytes: usize, retention: Retention) -> Self {
        self.markup_bytes = markup_bytes;
        self.retention = retention;
        self
    }

    /// Whether the page may be kept: a generated one never is.
    #[must_use]
    pub fn is_keepable(&self) -> bool {
        self.url.is_some() && self.retention == Retention::Keep
    }

    /// Notes what `found` references, and marks every image as loading until
    /// its pixels arrive, so layout waits for it instead of showing its `alt`
    /// text (see [`ImageStore::mark_loading`]).
    pub fn await_subresources(&mut self, found: &Subresources) {
        for request in found {
            match request {
                SubresourceRequest::Stylesheet(sheet) => {
                    self.stylesheets.await_answer(sheet.clone());
                }
                SubresourceRequest::Image(image) => {
                    self.images.mark_loading(image.id());
                    self.requested_images.push(image.clone());
                }
            }
        }
    }

    /// Records `id`'s decoded pixels.
    ///
    /// # Errors
    ///
    /// [`ImageBudgetExceeded`] when the page's images have no room for them.
    pub fn insert_image(
        &mut self,
        id: ImageId,
        picture: DecodedPicture,
        retention: Retention,
    ) -> Result<(), ImageBudgetExceeded> {
        self.images.insert(id, picture)?;
        if retention == Retention::Discard {
            self.unkept_images.push(id);
        }
        Ok(())
    }

    /// Records that `id` will never be decoded (issue #83): its `<img>` may
    /// then show its `alt` text.
    pub fn record_image_failure(&mut self, id: ImageId) {
        self.images.mark_failed(id);
    }

    /// Records that the sheet `request` asked for is not coming.
    pub fn record_sheet_failure(&mut self, request: &StylesheetRequest) {
        self.stylesheets.fail(request);
    }

    /// Whether some sheet or image is still on its way.
    #[must_use]
    pub fn is_loading(&self) -> bool {
        self.stylesheets.awaited().next().is_some() || self.images.is_loading()
    }

    /// The sheets and images still on their way.
    #[must_use]
    pub fn outstanding(&self) -> Subresources {
        let mut outstanding = Subresources::default();
        for sheet in self.stylesheets.awaited() {
            outstanding.push(SubresourceRequest::Stylesheet(sheet.clone()));
        }
        for image in &self.requested_images {
            if self.images.state(image.id()) == Some(ImageState::Loading) {
                outstanding.push(SubresourceRequest::Image(image.clone()));
            }
        }
        outstanding
    }

    /// Gives up what is still on its way: its images may show their `alt`
    /// text, and all of it is asked for again if the page is returned to.
    pub fn stop_loading(&mut self) {
        self.stylesheets.stop();
        self.images.fail_loading();
    }

    /// Adds the parsed author `sheet`, `bytes` of source, that answered
    /// `request`.
    pub fn add_sheet(
        &mut self,
        request: &StylesheetRequest,
        sheet: StyleSheetSet,
        bytes: usize,
        retention: Retention,
    ) {
        self.stylesheets.answer(request, sheet, bytes, retention);
        self.sheets.take();
    }

    /// The bytes of HTML and CSS source behind the page.
    #[must_use]
    pub fn source_bytes(&self) -> usize {
        self.markup_bytes
            .saturating_add(self.stylesheets.source_bytes())
    }

    /// Lets go of what is not to be kept, as the page is left.
    pub fn discard_unkept(&mut self) {
        self.stylesheets.discard_unkept();
        self.sheets.take();
        for id in self.unkept_images.drain(..) {
            self.images.forget(id);
        }
    }

    /// What a kept page still lacks: sheets and images that are unanswered,
    /// failed or were discarded. Its images are marked loading again.
    pub fn request_missing(&mut self) -> Subresources {
        let mut missing = Subresources::default();
        for sheet in self.stylesheets.unanswered() {
            missing.push(SubresourceRequest::Stylesheet(sheet.clone()));
        }
        for image in &self.requested_images {
            if matches!(self.images.state(image.id()), Some(ImageState::Decoded(_))) {
                continue;
            }
            self.images.forget(image.id());
            self.images.mark_loading(image.id());
            missing.push(SubresourceRequest::Image(image.clone()));
        }
        self.stylesheets.ask_again();
        missing
    }
}
