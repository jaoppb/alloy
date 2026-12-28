//! Applying a finished fetch to the context.

use css::StyleSheetSet;
use graphics::ImageId;

use super::BrowsingContext;
use crate::application::{
    SubresourceDiscoverer, document_base_url, document_title, error_page, parse_author_stylesheet,
};
use crate::domain::{
    Accepted, BrowserEffect, DecodedPicture, Document, DocumentTitle, Effects, FetchFailure,
    FetchPayload, FetchRequest, FetchResult, LoadedDocument, NavigationId, ResponseHeaders,
    Retention, ScrollPosition, StylesheetRequest, Subresources,
};

impl<D: SubresourceDiscoverer> BrowsingContext<D> {
    /// Applies a finished fetch — but only if it belongs to the latest
    /// navigation. A fetch cannot be cancelled, so a result from a page the
    /// user left or stopped is dropped here instead; that includes an
    /// `ImageId`, a DOM node index every document reuses, naming an `<img>` of
    /// the new page.
    pub fn complete(&mut self, result: FetchResult) -> Effects {
        let navigation = result.navigation();
        if !self.accepts(navigation) {
            tracing::debug!(%navigation, latest = %self.navigations.latest(), "dropping a superseded result");
            return Effects::none();
        }
        let (payload, headers) = result.into_parts();
        match payload {
            FetchPayload::Document(Ok(loaded)) => self.load_document(loaded, &headers, navigation),
            FetchPayload::Document(Err(failure)) => {
                self.show_navigation_error(&failure, navigation)
            }
            FetchPayload::Stylesheet(request, Ok(text)) => {
                self.absorb_stylesheet(&request, &text, &headers)
            }
            FetchPayload::Stylesheet(request, Err(failure)) => {
                self.reject_stylesheet(&request, &failure)
            }
            FetchPayload::Image(id, Ok(picture)) => self.accept_image(id, picture, &headers),
            FetchPayload::Image(id, Err(failure)) => self.reject_image(id, &failure),
        }
    }

    fn accepts(&self, navigation: NavigationId) -> bool {
        self.navigations.is_latest(navigation)
    }

    fn reject_stylesheet(
        &mut self,
        request: &StylesheetRequest,
        failure: &FetchFailure,
    ) -> Effects {
        if let Some(document) = self.document_to_update("stylesheet") {
            document.record_sheet_failure(request);
        }
        log_failed("stylesheet", failure)
    }

    /// Installs a freshly navigated document under its effective base URL
    /// (`<base href>` applied) and asks for what it references.
    fn load_document(
        &mut self,
        loaded: LoadedDocument,
        headers: &ResponseHeaders,
        navigation: NavigationId,
    ) -> Effects {
        let (tree, navigation_url, markup_bytes) = loaded.into_parts();
        let snapshot = css::snapshot(&tree, tree.document());
        let base_url = document_base_url(&snapshot, &navigation_url);
        tracing::info!(url = %navigation_url, base = %base_url, "navigation complete");
        let found = self.discoverer.discover(&snapshot, &base_url);
        let title =
            document_title(&snapshot).unwrap_or_else(|| DocumentTitle::from_url(&navigation_url));
        let left = self.shown_key();
        let position = self.commit_loaded(&navigation_url, &title);
        let mut document = Document::loaded(tree, navigation_url.clone(), base_url)
            .answered_with(markup_bytes, self.policy.document(headers));
        document.await_subresources(&found);
        let mut effects = fetches_for(found, navigation);
        self.install(document, navigation, position, left);
        self.stats.record(Accepted::Navigation);
        effects.push(BrowserEffect::DocumentLoaded(self.id, navigation_url));
        effects.push(BrowserEffect::TitleChanged(self.id, title));
        effects.push(self.content_damaged());
        effects
    }

    /// Replaces the page with a visible error document — a failed navigation
    /// must be seen, not just logged.
    fn show_navigation_error(
        &mut self,
        failure: &FetchFailure,
        navigation: NavigationId,
    ) -> Effects {
        tracing::error!(error = %failure, "navigation failed");
        self.stats.record(Accepted::NavigationError);
        let tree = match error_page(&failure.to_string()) {
            Ok(tree) => tree,
            Err(error) => {
                tracing::error!(%error, "the error page could not be built");
                return Effects::none();
            }
        };
        // The embedded template always has a `<title>` (pinned by the
        // browsing-context tests); without one the window keeps its name.
        let title = document_title(&css::snapshot(&tree, tree.document()));
        let document = Document::generated(tree);
        let left = self.shown_key();
        self.commit_failed();
        self.install(document, navigation, ScrollPosition::default(), left);
        let mut effects = Effects::none();
        if let Some(title) = title {
            effects.push(BrowserEffect::TitleChanged(self.id, title));
        }
        effects.push(self.content_damaged());
        effects
    }

    fn absorb_stylesheet(
        &mut self,
        request: &StylesheetRequest,
        text: &str,
        headers: &ResponseHeaders,
    ) -> Effects {
        let retention = self.policy.subresource(headers);
        let parsed = parse_author_stylesheet(text, request.media());
        let Some(document) = self.document_to_update("stylesheet") else {
            return Effects::none();
        };
        let sheet = match parsed {
            Ok(sheet) => sheet,
            Err(rejected) => {
                tracing::debug!(%rejected, bytes = text.len(), "stylesheet not absorbed");
                // Answered all the same, so it is not asked for again.
                document.add_sheet(request, StyleSheetSet::new(), 0, Retention::Keep);
                return Effects::none();
            }
        };
        document.add_sheet(request, sheet, text.len(), retention);
        self.stats.record(Accepted::Stylesheet);
        Effects::from_iter([self.content_damaged()])
    }

    fn accept_image(
        &mut self,
        id: ImageId,
        mut picture: DecodedPicture,
        headers: &ResponseHeaders,
    ) -> Effects {
        let retention = self.policy.subresource(headers);
        if let Some(twin) = self.cache.twin(&picture) {
            picture.adopt(twin);
        }
        let Some(document) = self.document_to_update("image") else {
            return Effects::none();
        };
        if let Err(refused) = document.insert_image(id, picture, retention) {
            return self.reject_image(id, &FetchFailure::new(refused.to_string()));
        }
        self.stats.record(Accepted::Image);
        Effects::from_iter([self.content_damaged()])
    }

    /// A failed image is remembered as such, and the page laid out again: its
    /// `<img>` stops waiting and may show its `alt` text (issue #83).
    fn reject_image(&mut self, id: ImageId, failure: &FetchFailure) -> Effects {
        log_failed("image", failure);
        let Some(document) = self.document_to_update("image") else {
            return Effects::none();
        };
        document.record_image_failure(id);
        Effects::from_iter([self.content_damaged()])
    }

    /// The document a subresource of `kind` may be added to; none yet means the
    /// result arrived with no page to belong to, which is logged, not applied.
    fn document_to_update(&mut self, kind: &str) -> Option<&mut Document> {
        if self.document.is_none() {
            tracing::debug!(kind, "subresource arrived before any document; dropped");
        }
        self.document.as_mut()
    }
}

/// One fetch per discovered subresource, all under the navigation that found them.
pub(super) fn fetches_for(found: Subresources, navigation: NavigationId) -> Effects {
    found
        .into_iter()
        .inspect(|request| tracing::debug!(?request, "subresource discovered"))
        .map(|request| BrowserEffect::Fetch(FetchRequest::Subresource(request), navigation))
        .collect()
}

fn log_failed(kind: &str, failure: &FetchFailure) -> Effects {
    tracing::warn!(error = %failure, kind, "subresource fetch failed");
    Effects::none()
}
