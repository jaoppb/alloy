//! [`FetchExecutor`] on a fixed pool of `std::thread` workers (`ADR-0019`).
//!
//! Blocking I/O runs off the loop's thread and reports back over the
//! [`FetchOutbox`]; no async runtime. The pool bounds the threads, sockets and
//! response bodies a page can hold at once, whatever it references (#204).
//! There is no cancellation: a running fetch finishes and its superseded result
//! is dropped on arrival by `NavigationId`; a superseded job still queued is
//! discarded without starting.

use std::any::Any;
use std::io;
use std::iter;
use std::marker::PhantomData;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;
use std::thread;

use browser::{FetchFailure, FetchRequest, FetchResult, NavigationId, SubresourceRequest};
use network::{HttpTransport, RequestPolicy};

use super::fetch_queue::{FetchJob, SharedQueue, WorkerRole};
use super::http_fetch::HttpFetcher;
use super::png_decoder::PngImageDecoder;
use crate::application::fetch_channel::{FetchInbox, FetchOutbox, fetch_channel};
use crate::application::ports::{FetchExecutor, ImageDecoder};

/// Workers that take any fetch.
///
/// Six is the count browsers open to one host; here it is the total for all
/// hosts and pages. A busy worker can hold a wire body, its decompressed form
/// (`network::WireLimits`) and a decoded image at once.
pub const GENERAL_FETCH_WORKERS: usize = 6;

/// Workers that take only stylesheets, so slow images cannot leave a page
/// unstyled.
pub const STYLESHEET_FETCH_WORKERS: usize = 1;

/// Workers that take only documents, so leaving a page does not wait behind its
/// subresources.
///
/// At most `GENERAL_FETCH_WORKERS + STYLESHEET_FETCH_WORKERS +
/// DOCUMENT_FETCH_WORKERS` fetch threads are ever alive.
pub const DOCUMENT_FETCH_WORKERS: usize = 1;

/// Runs fetches on a fixed pool of threads over a shared [`HttpFetcher`].
pub struct ThreadFetchExecutor<T, P, D> {
    queue: Arc<SharedQueue>,
    crew: Crew,
    outbox: FetchOutbox,
    fetcher: PhantomData<Parts<T, P, D>>,
}

/// What the workers fetch with, named without owning it.
type Parts<T, P, D> = fn() -> (T, P, D);

/// Which kinds of work have at least one worker: the OS may refuse a thread.
#[derive(Clone, Copy, Debug, Default)]
struct Crew {
    general: bool,
    stylesheets: bool,
    documents: bool,
}

impl Crew {
    const fn hire(&mut self, role: WorkerRole) {
        match role {
            WorkerRole::General => self.general = true,
            WorkerRole::Stylesheets => self.stylesheets = true,
            WorkerRole::Documents => self.documents = true,
        }
    }

    const fn can_run(self, request: &FetchRequest) -> bool {
        match request {
            FetchRequest::Document(_) => self.general || self.documents,
            FetchRequest::Subresource(SubresourceRequest::Stylesheet(_)) => {
                self.general || self.stylesheets
            }
            FetchRequest::Subresource(SubresourceRequest::Image(_)) => self.general,
        }
    }
}

type WorkerBody = Box<dyn FnOnce() + Send>;

impl<T, P> ThreadFetchExecutor<T, P, PngImageDecoder>
where
    T: HttpTransport + 'static,
    P: RequestPolicy + 'static,
{
    /// An executor decoding PNGs over `transport` and `policy`, and the inbox
    /// its results arrive in.
    #[must_use]
    pub fn connected(transport: T, policy: P) -> (Self, FetchInbox) {
        let (outbox, inbox) = fetch_channel();
        let executor = Self::new(transport, policy, PngImageDecoder, outbox);
        (executor, inbox)
    }
}

impl<T, P, D> ThreadFetchExecutor<T, P, D>
where
    T: HttpTransport + 'static,
    P: RequestPolicy + 'static,
    D: ImageDecoder,
{
    /// An executor reporting on `outbox`. Its workers start now and leave when
    /// it is dropped.
    #[must_use]
    pub fn new(transport: T, policy: P, decoder: D, outbox: FetchOutbox) -> Self {
        let fetcher = HttpFetcher::new(transport, policy, decoder);
        Self::staffed(fetcher, outbox, spawn_thread)
    }

    fn staffed(
        fetcher: HttpFetcher<T, P, D>,
        outbox: FetchOutbox,
        mut spawn: impl FnMut(WorkerBody) -> io::Result<()>,
    ) -> Self {
        let fetcher = Arc::new(fetcher);
        let queue = Arc::new(SharedQueue::default());
        let mut crew = Crew::default();
        let roles = iter::repeat_n(WorkerRole::General, GENERAL_FETCH_WORKERS)
            .chain(iter::repeat_n(
                WorkerRole::Stylesheets,
                STYLESHEET_FETCH_WORKERS,
            ))
            .chain(iter::repeat_n(
                WorkerRole::Documents,
                DOCUMENT_FETCH_WORKERS,
            ));
        for role in roles {
            let queue = Arc::clone(&queue);
            let fetcher = Arc::clone(&fetcher);
            let outbox = outbox.clone();
            let body = Box::new(move || work(&queue, role, &fetcher, &outbox));
            match spawn(body) {
                Ok(()) => crew.hire(role),
                Err(error) => tracing::error!(%error, ?role, "could not start a fetch thread"),
            }
        }
        Self {
            queue,
            crew,
            outbox,
            fetcher: PhantomData,
        }
    }
}

impl<T, P, D> FetchExecutor for ThreadFetchExecutor<T, P, D> {
    fn execute(&self, request: FetchRequest, navigation: NavigationId) {
        if !self.crew.can_run(&request) {
            // No thread to run it: say so on the page instead of loading forever.
            tracing::error!(%navigation, url = %request.url(), "no fetch thread for this request");
            let payload = request.failed(page_not_loaded());
            self.outbox.send(FetchResult::new(navigation, payload));
            return;
        }
        self.queue.push(FetchJob {
            request,
            navigation,
        });
    }

    fn discard_superseded(&self, current: NavigationId) {
        self.queue.discard_superseded(current);
    }
}

impl<T, P, D> Drop for ThreadFetchExecutor<T, P, D> {
    // Not joined: a running fetch may take the whole exchange deadline.
    fn drop(&mut self) {
        self.queue.close();
    }
}

fn spawn_thread(body: WorkerBody) -> io::Result<()> {
    thread::Builder::new()
        .name("alloy-fetch".to_owned())
        .spawn(body)
        .map(drop)
}

/// One worker's life: run jobs until the queue closes.
fn work<T, P, D>(
    queue: &SharedQueue,
    role: WorkerRole,
    fetcher: &HttpFetcher<T, P, D>,
    outbox: &FetchOutbox,
) where
    T: HttpTransport,
    P: RequestPolicy,
    D: ImageDecoder,
{
    while let Some(job) = queue.next(role) {
        outbox.send(fetch_reporting_panics(
            fetcher,
            &job.request,
            job.navigation,
        ));
    }
}

/// What the error card says when the work could not run at all; the cause goes
/// to the log, where a person debugging can correlate it by navigation.
fn page_not_loaded() -> FetchFailure {
    FetchFailure::new("the page could not be loaded")
}

/// Fetches `request`, turning a panic into a failed payload.
///
/// A worker nobody joins would otherwise die silently: no result would ever
/// reach the loop, the pool would shrink and the page would stay "loading". Like
/// a trapped script panic (ADR-0004), it must never go unreported.
fn fetch_reporting_panics<T, P, D>(
    fetcher: &HttpFetcher<T, P, D>,
    request: &FetchRequest,
    navigation: NavigationId,
) -> FetchResult
where
    T: HttpTransport,
    P: RequestPolicy,
    D: ImageDecoder,
{
    let answer = panic::catch_unwind(AssertUnwindSafe(|| fetcher.fetch(request, navigation)));
    answer.unwrap_or_else(|payload| {
        let message = panic_message(&*payload);
        tracing::error!(%navigation, url = %request.url(), %message, "a fetch worker panicked");
        FetchResult::new(navigation, request.failed(page_not_loaded()))
    })
}

/// The text a panic carried, so the log says why a worker died and not only that
/// it did (the same reading as the script trap in `rhai-runtime`).
fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&'static str>() {
        return (*text).to_owned();
    }
    if let Some(text) = payload.downcast_ref::<String>() {
        return text.clone();
    }
    format!("a panic of type {:?}", payload.type_id())
}

#[cfg(test)]
mod pool_tests;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::panic;
    use std::time::{Duration, Instant};

    use browser::{
        FetchRequest, FetchResult, NavigationId, Navigations, StylesheetRequest, SubresourceRequest,
    };
    use network::{
        AllowAllPolicy, HttpRequest, HttpResponse, HttpTransport, MockTransport, NetworkError,
        RequestPolicy, Url,
    };
    use region::ContextId;

    use super::{ThreadFetchExecutor, fetch_reporting_panics, panic_message};
    use crate::application::fetch_channel::{FetchInbox, fetch_channel};
    use crate::application::ports::FetchExecutor;
    use crate::infrastructure::{HttpFetcher, PngImageDecoder};

    /// The adapter really runs on another thread, so this is the one test that
    /// has to wait for it; the loop's own tests use a synchronous executor.
    fn wait_for_result(inbox: &FetchInbox) -> FetchResult {
        let started = Instant::now();
        loop {
            if let Some(result) = inbox.next_ready() {
                return result;
            }
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "the fetch never reported"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// A stylesheet fetch and the navigation it was started for.
    fn stylesheet_fetch() -> (FetchRequest, NavigationId) {
        let mut navigations = Navigations::new(ContextId::ROOT);
        navigations.supersede();
        let sheet = StylesheetRequest::new(
            Url::parse("http://example.com/a.css").unwrap(),
            css::MediaQuery::always(),
        );
        let request = FetchRequest::Subresource(SubresourceRequest::Stylesheet(sheet));
        (request, navigations.latest())
    }

    #[test]
    fn a_result_carries_the_navigation_it_was_started_for() {
        let (executor, inbox) =
            ThreadFetchExecutor::connected(MockTransport::new(), AllowAllPolicy::new());
        let (request, navigation) = stylesheet_fetch();

        executor.execute(request, navigation);

        assert_eq!(wait_for_result(&inbox).navigation(), navigation);
    }

    struct PanickingTransport;

    impl HttpTransport for PanickingTransport {
        #[allow(clippy::panic_in_result_fn)] // panicking is the point of this fixture
        fn execute(
            &self,
            _request: &HttpRequest,
            _policy: &dyn RequestPolicy,
        ) -> Result<HttpResponse, NetworkError> {
            panic!("the transport blew up");
        }
    }

    #[test]
    fn a_panicking_fetch_is_answered_with_a_failure_shaped_like_its_request() {
        let fetcher = HttpFetcher::new(PanickingTransport, AllowAllPolicy::new(), PngImageDecoder);
        let (request, navigation) = stylesheet_fetch();

        let result = fetch_reporting_panics(&fetcher, &request, navigation);

        let printed = format!("{result:?}");
        assert!(printed.contains("Stylesheet("), "got {printed}");
        assert!(printed.contains("Err("), "got {printed}");
    }

    #[test]
    fn a_panicking_worker_still_reports_its_navigation() {
        let (outbox, inbox) = fetch_channel();
        let executor = ThreadFetchExecutor::new(
            PanickingTransport,
            AllowAllPolicy::new(),
            PngImageDecoder,
            outbox,
        );
        let (request, navigation) = stylesheet_fetch();

        executor.execute(request, navigation);

        assert_eq!(wait_for_result(&inbox).navigation(), navigation);
    }

    #[test]
    fn a_panic_message_is_read_from_a_str_or_a_string_payload() {
        let from_str = panic::catch_unwind(|| panic!("static text")).unwrap_err();
        let reason = String::from("formatted text");
        let from_string = panic::catch_unwind(|| panic!("{reason}")).unwrap_err();

        assert_eq!(panic_message(&*from_str), "static text");
        assert_eq!(panic_message(&*from_string), "formatted text");
    }

    #[test]
    fn a_panic_payload_of_another_type_still_gets_a_message() {
        let payload = panic::catch_unwind(|| panic::panic_any(42_u8)).unwrap_err();

        assert!(panic_message(&*payload).contains("panic"));
    }
}
