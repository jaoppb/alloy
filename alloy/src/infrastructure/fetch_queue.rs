//! The fetches waiting for a worker (`ADR-0019`, #204).
//!
//! [`FetchQueue`] is the ordering rule, with no thread and no lock;
//! [`SharedQueue`] is what the workers block on.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use browser::{FetchRequest, NavigationId, SubresourceRequest};

/// One fetch waiting to start.
#[derive(Debug)]
pub(super) struct FetchJob {
    pub(super) request: FetchRequest,
    pub(super) navigation: NavigationId,
}

/// What a worker is allowed to take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WorkerRole {
    /// Documents first, then stylesheets, then images.
    General,
    /// Stylesheets only, so slow images cannot leave a page unstyled.
    Stylesheets,
    /// Documents only, so a new page starts while every other worker is busy.
    Documents,
}

/// The jobs not yet started. A document starts a navigation, so queuing one
/// discards everything still waiting for the context's earlier navigations: the
/// browsing context would drop their results anyway.
#[derive(Debug, Default)]
struct FetchQueue {
    documents: VecDeque<FetchJob>,
    stylesheets: VecDeque<FetchJob>,
    images: VecDeque<FetchJob>,
}

impl FetchQueue {
    fn push(&mut self, job: FetchJob) {
        match &job.request {
            FetchRequest::Document(_) => {
                self.drop_superseded(job.navigation);
                self.documents.push_back(job);
            }
            FetchRequest::Subresource(SubresourceRequest::Stylesheet(_)) => {
                self.stylesheets.push_back(job);
            }
            FetchRequest::Subresource(SubresourceRequest::Image(_)) => self.images.push_back(job),
        }
    }

    fn drop_superseded(&mut self, latest: NavigationId) {
        let waiting = self.len();
        let current = |job: &FetchJob| {
            job.navigation == latest || job.navigation.context() != latest.context()
        };
        self.documents.retain(current);
        self.stylesheets.retain(current);
        self.images.retain(current);
        let dropped = waiting.saturating_sub(self.len());
        if dropped > 0 {
            tracing::debug!(dropped, navigation = %latest, "discarded superseded fetches");
        }
    }

    fn pop(&mut self, role: WorkerRole) -> Option<FetchJob> {
        match role {
            WorkerRole::Documents => self.documents.pop_front(),
            WorkerRole::Stylesheets => self.stylesheets.pop_front(),
            WorkerRole::General => self
                .documents
                .pop_front()
                .or_else(|| self.stylesheets.pop_front())
                .or_else(|| self.images.pop_front()),
        }
    }

    fn len(&self) -> usize {
        let pages = self.documents.len();
        pages
            .saturating_add(self.stylesheets.len())
            .saturating_add(self.images.len())
    }
}

/// A [`FetchQueue`] the workers sleep on until there is a job or it closes.
#[derive(Debug, Default)]
pub(super) struct SharedQueue {
    state: Mutex<QueueState>,
    ready: Condvar,
}

#[derive(Debug, Default)]
struct QueueState {
    queue: FetchQueue,
    closed: bool,
}

impl SharedQueue {
    pub(super) fn push(&self, job: FetchJob) {
        self.lock().queue.push(job);
        // Every worker, because only some may take what arrived.
        self.ready.notify_all();
    }

    pub(super) fn discard_superseded(&self, current: NavigationId) {
        self.lock().queue.drop_superseded(current);
    }

    /// The next job for `role`, waiting for one; `None` once the queue closed.
    // The guard lives across the loop: `Condvar::wait` takes it and hands it back.
    #[allow(clippy::significant_drop_tightening)]
    pub(super) fn next(&self, role: WorkerRole) -> Option<FetchJob> {
        let mut state = self.lock();
        while !state.closed {
            if let Some(job) = state.queue.pop(role) {
                return Some(job);
            }
            state = self
                .ready
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        None
    }

    /// Sends the workers home; jobs still waiting are never started.
    pub(super) fn close(&self) {
        self.lock().closed = true;
        self.ready.notify_all();
    }

    // Nothing that can panic runs under this lock, so a poisoned state is whole.
    fn lock(&self) -> MutexGuard<'_, QueueState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use browser::{
        DocumentRequest, FetchRequest, ImageRequest, NavigationId, Navigations, StylesheetRequest,
        SubresourceRequest,
    };
    use graphics::ImageId;
    use network::Url;
    use region::ContextId;

    use super::{FetchJob, FetchQueue, WorkerRole};

    fn url() -> Url {
        Url::parse("http://example.com/a").unwrap()
    }

    fn document(navigation: NavigationId) -> FetchJob {
        let request = FetchRequest::Document(DocumentRequest::get(url()));
        FetchJob {
            request,
            navigation,
        }
    }

    fn image(navigation: NavigationId) -> FetchJob {
        let image = ImageRequest::new(ImageId::new(1), url());
        let request = FetchRequest::Subresource(SubresourceRequest::Image(image));
        FetchJob {
            request,
            navigation,
        }
    }

    fn stylesheet(navigation: NavigationId) -> FetchJob {
        let sheet = StylesheetRequest::new(url(), css::MediaQuery::always());
        let request = FetchRequest::Subresource(SubresourceRequest::Stylesheet(sheet));
        FetchJob {
            request,
            navigation,
        }
    }

    fn two_navigations() -> (NavigationId, NavigationId) {
        let mut navigations = Navigations::new(ContextId::ROOT);
        navigations.supersede();
        let first = navigations.latest();
        navigations.supersede();
        (first, navigations.latest())
    }

    fn drain(queue: &mut FetchQueue, role: WorkerRole) -> Vec<(bool, NavigationId)> {
        std::iter::from_fn(|| queue.pop(role))
            .map(|job| {
                (
                    matches!(job.request, FetchRequest::Document(_)),
                    job.navigation,
                )
            })
            .collect()
    }

    #[test]
    fn a_new_document_discards_the_jobs_of_the_navigation_it_supersedes() {
        let (old, new) = two_navigations();
        let mut queue = FetchQueue::default();
        queue.push(document(old));
        queue.push(image(old));
        queue.push(document(new));
        queue.push(image(new));

        assert_eq!(
            drain(&mut queue, WorkerRole::General),
            [(true, new), (false, new)]
        );
    }

    #[test]
    fn a_general_worker_takes_a_document_before_earlier_subresources() {
        let (navigation, _) = two_navigations();
        let mut queue = FetchQueue::default();
        queue.push(image(navigation));
        queue.push(document(navigation));

        assert_eq!(
            drain(&mut queue, WorkerRole::General),
            [(true, navigation), (false, navigation)]
        );
    }

    #[test]
    fn a_general_worker_takes_a_stylesheet_before_earlier_images() {
        let (navigation, _) = two_navigations();
        let mut queue = FetchQueue::default();
        queue.push(image(navigation));
        queue.push(stylesheet(navigation));

        let first = queue.pop(WorkerRole::General).unwrap();

        assert!(matches!(
            first.request,
            FetchRequest::Subresource(SubresourceRequest::Stylesheet(_))
        ));
    }

    #[test]
    fn the_reserved_workers_take_only_their_own_kind() {
        let (navigation, _) = two_navigations();
        let mut queue = FetchQueue::default();
        queue.push(image(navigation));

        assert!(queue.pop(WorkerRole::Documents).is_none());
        assert!(queue.pop(WorkerRole::Stylesheets).is_none());
        queue.push(stylesheet(navigation));
        assert!(queue.pop(WorkerRole::Documents).is_none());
        assert!(queue.pop(WorkerRole::Stylesheets).is_some());
    }

    #[test]
    fn a_new_document_discards_queued_stylesheets_too() {
        let (old, new) = two_navigations();
        let mut queue = FetchQueue::default();
        queue.push(stylesheet(old));
        queue.push(document(new));

        assert!(queue.pop(WorkerRole::Stylesheets).is_none());
    }
}
