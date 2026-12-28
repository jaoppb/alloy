//! The bounds of the fetch pool (#204), observed through a transport that
//! holds every exchange until the test lets go. No test sleeps.

// Guards live across `Condvar` waits on purpose.
#![allow(
    clippy::unwrap_used,
    clippy::significant_drop_tightening,
    clippy::arithmetic_side_effects
)]

use std::collections::HashSet;
use std::io;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

use browser::{
    DocumentRequest, FetchRequest, FetchResult, ImageRequest, NavigationId, Navigations,
    StylesheetRequest, SubresourceRequest,
};
use graphics::ImageId;
use network::{
    AllowAllPolicy, HttpRequest, HttpResponse, HttpTransport, MockTransport, NetworkError,
    RequestPolicy, Url,
};
use region::ContextId;

use super::{
    DOCUMENT_FETCH_WORKERS, GENERAL_FETCH_WORKERS, STYLESHEET_FETCH_WORKERS, ThreadFetchExecutor,
    WorkerBody, spawn_thread,
};
use crate::application::fetch_channel::{FetchInbox, fetch_channel};
use crate::application::ports::FetchExecutor;
use crate::infrastructure::{HttpFetcher, PngImageDecoder};

const PATIENCE: Duration = Duration::from_secs(30);

const ALL_WORKERS: usize =
    GENERAL_FETCH_WORKERS + STYLESHEET_FETCH_WORKERS + DOCUMENT_FETCH_WORKERS;

/// What the transport has seen.
#[derive(Default)]
struct Seen {
    open: bool,
    started: Vec<String>,
    active: usize,
    peak: usize,
    threads: HashSet<ThreadId>,
}

#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<Seen>, Condvar)>);

impl Gate {
    fn open(&self) {
        self.0.0.lock().unwrap().open = true;
        self.0.1.notify_all();
    }

    fn wait_for_started(&self, count: usize) {
        let seen = self.0.0.lock().unwrap();
        let (_seen, waited) = self
            .0
            .1
            .wait_timeout_while(seen, PATIENCE, |seen| seen.started.len() < count)
            .unwrap();
        assert!(!waited.timed_out(), "{count} fetches never started");
    }

    fn started(&self) -> Vec<String> {
        self.0.0.lock().unwrap().started.clone()
    }
}

impl HttpTransport for Gate {
    fn execute(
        &self,
        request: &HttpRequest,
        policy: &dyn RequestPolicy,
    ) -> Result<HttpResponse, NetworkError> {
        let mut seen = self.0.0.lock().unwrap();
        seen.started.push(request.url().to_string());
        seen.active += 1;
        seen.peak = seen.peak.max(seen.active);
        seen.threads.insert(thread::current().id());
        self.0.1.notify_all();
        let mut seen = self.0.1.wait_while(seen, |seen| !seen.open).unwrap();
        seen.active -= 1;
        drop(seen);
        MockTransport::new().execute(request, policy)
    }
}

fn gated() -> (
    ThreadFetchExecutor<Gate, AllowAllPolicy, PngImageDecoder>,
    FetchInbox,
    Gate,
) {
    let gate = Gate::default();
    let (executor, inbox) = ThreadFetchExecutor::connected(gate.clone(), AllowAllPolicy::new());
    (executor, inbox, gate)
}

fn url(path: &str) -> Url {
    Url::parse(&format!("http://example.com/{path}")).unwrap()
}

fn image(path: &str) -> FetchRequest {
    let image = ImageRequest::new(ImageId::new(1), url(path));
    FetchRequest::Subresource(SubresourceRequest::Image(image))
}

fn document(path: &str) -> FetchRequest {
    FetchRequest::Document(DocumentRequest::get(url(path)))
}

fn stylesheet(path: &str) -> FetchRequest {
    let sheet = StylesheetRequest::new(url(path), css::MediaQuery::always());
    FetchRequest::Subresource(SubresourceRequest::Stylesheet(sheet))
}

fn next_navigation(navigations: &mut Navigations) -> NavigationId {
    navigations.supersede();
    navigations.latest()
}

fn navigation() -> NavigationId {
    next_navigation(&mut Navigations::new(ContextId::ROOT))
}

fn results(inbox: &FetchInbox, count: usize) -> Vec<FetchResult> {
    let started = Instant::now();
    let mut results = Vec::new();
    while results.len() < count {
        assert!(
            started.elapsed() < PATIENCE,
            "only {} results",
            results.len()
        );
        match inbox.next_ready() {
            Some(result) => results.push(result),
            None => thread::yield_now(),
        }
    }
    results
}

#[test]
fn ten_thousand_images_share_the_general_workers_and_all_report() {
    let (executor, inbox, gate) = gated();
    let navigation = navigation();
    for index in 0..10_000 {
        executor.execute(image(&format!("{index}.png")), navigation);
    }
    gate.wait_for_started(GENERAL_FETCH_WORKERS);
    gate.open();

    assert_eq!(results(&inbox, 10_000).len(), 10_000);
    let seen = gate.0.0.lock().unwrap();
    assert_eq!(seen.peak, GENERAL_FETCH_WORKERS);
    assert!(seen.threads.len() <= GENERAL_FETCH_WORKERS);
}

#[test]
fn a_new_document_starts_while_every_general_worker_is_blocked() {
    let (executor, _inbox, gate) = gated();
    let mut navigations = Navigations::new(ContextId::ROOT);
    let old = next_navigation(&mut navigations);
    for index in 0..GENERAL_FETCH_WORKERS {
        executor.execute(image(&format!("old-{index}.png")), old);
    }
    gate.wait_for_started(GENERAL_FETCH_WORKERS);

    executor.execute(document("next.html"), next_navigation(&mut navigations));

    gate.wait_for_started(GENERAL_FETCH_WORKERS + DOCUMENT_FETCH_WORKERS);
    assert_eq!(gate.started().last(), Some(&url("next.html").to_string()));
    gate.open();
}

#[test]
fn a_stylesheet_starts_while_slow_images_hold_every_general_worker() {
    let (executor, _inbox, gate) = gated();
    let navigation = navigation();
    for index in 0..GENERAL_FETCH_WORKERS * 2 {
        executor.execute(image(&format!("{index}.png")), navigation);
    }
    gate.wait_for_started(GENERAL_FETCH_WORKERS);

    executor.execute(stylesheet("page.css"), navigation);

    gate.wait_for_started(GENERAL_FETCH_WORKERS + STYLESHEET_FETCH_WORKERS);
    assert_eq!(gate.started().last(), Some(&url("page.css").to_string()));
    gate.open();
}

#[test]
fn a_slow_stylesheet_never_holds_the_document_worker() {
    let (executor, _inbox, gate) = gated();
    let mut navigations = Navigations::new(ContextId::ROOT);
    let old = next_navigation(&mut navigations);
    for index in 0..GENERAL_FETCH_WORKERS {
        executor.execute(image(&format!("{index}.png")), old);
    }
    gate.wait_for_started(GENERAL_FETCH_WORKERS);
    executor.execute(stylesheet("old.css"), old);
    gate.wait_for_started(GENERAL_FETCH_WORKERS + STYLESHEET_FETCH_WORKERS);

    executor.execute(document("next.html"), next_navigation(&mut navigations));

    gate.wait_for_started(ALL_WORKERS);
    assert_eq!(gate.started().last(), Some(&url("next.html").to_string()));
    gate.open();
}

/// A new image must reach a worker allowed to take it: waking only one could
/// wake a reserved worker, which goes back to sleep, and strand the image.
#[test]
fn images_sent_one_at_a_time_are_all_answered() {
    let (executor, inbox) =
        ThreadFetchExecutor::connected(MockTransport::new(), AllowAllPolicy::new());
    let navigation = navigation();
    for index in 0..200 {
        executor.execute(image(&format!("{index}.png")), navigation);
        assert_eq!(results(&inbox, 1).len(), 1);
    }
}

/// Dropped with the last worker, which closes the channel.
struct Alive(#[allow(dead_code)] mpsc::Sender<()>);

impl HttpTransport for Alive {
    fn execute(
        &self,
        request: &HttpRequest,
        policy: &dyn RequestPolicy,
    ) -> Result<HttpResponse, NetworkError> {
        MockTransport::new().execute(request, policy)
    }
}

#[test]
fn the_workers_leave_when_the_executor_is_dropped() {
    let (sender, receiver) = mpsc::channel();
    let (executor, _inbox) = ThreadFetchExecutor::connected(Alive(sender), AllowAllPolicy::new());

    drop(executor);

    assert_eq!(
        receiver.recv_timeout(PATIENCE),
        Err(RecvTimeoutError::Disconnected)
    );
}

#[test]
fn queued_jobs_of_a_superseded_navigation_never_reach_the_transport() {
    let (executor, inbox, gate) = gated();
    let mut navigations = Navigations::new(ContextId::ROOT);
    let old = next_navigation(&mut navigations);
    for index in 0..GENERAL_FETCH_WORKERS {
        executor.execute(image(&format!("running-{index}.png")), old);
    }
    gate.wait_for_started(GENERAL_FETCH_WORKERS);
    for index in 0..100 {
        executor.execute(image(&format!("queued-{index}.png")), old);
    }

    let new = next_navigation(&mut navigations);
    executor.execute(document("next.html"), new);
    executor.execute(image("next.png"), new);
    gate.open();

    let delivered = results(&inbox, GENERAL_FETCH_WORKERS + 2);
    let current = delivered.iter().filter(|result| result.navigation() == new);
    assert_eq!(current.count(), 2);
    assert!(!gate.started().iter().any(|path| path.contains("queued-")));
}

#[test]
fn a_discard_keeps_the_queued_jobs_off_the_transport_but_not_later_ones() {
    let (executor, inbox, gate) = gated();
    let mut navigations = Navigations::new(ContextId::ROOT);
    let old = next_navigation(&mut navigations);
    for index in 0..GENERAL_FETCH_WORKERS {
        executor.execute(image(&format!("running-{index}.png")), old);
    }
    gate.wait_for_started(GENERAL_FETCH_WORKERS);
    for index in 0..54 {
        executor.execute(image(&format!("queued-{index}.png")), old);
    }

    let new = next_navigation(&mut navigations);
    executor.discard_superseded(new);
    executor.execute(image("asked-again.png"), new);
    gate.open();

    let delivered = results(&inbox, GENERAL_FETCH_WORKERS + 1);
    assert!(delivered.iter().any(|result| result.navigation() == new));
    assert_eq!(gate.started().len(), GENERAL_FETCH_WORKERS + 1);
}

struct Panics;

impl HttpTransport for Panics {
    #[allow(clippy::panic, clippy::panic_in_result_fn)]
    fn execute(
        &self,
        _request: &HttpRequest,
        _policy: &dyn RequestPolicy,
    ) -> Result<HttpResponse, NetworkError> {
        panic!("the transport blew up");
    }
}

#[test]
fn a_panic_does_not_cost_the_pool_a_worker() {
    let (executor, inbox) = ThreadFetchExecutor::connected(Panics, AllowAllPolicy::new());
    let navigation = navigation();
    for index in 0..GENERAL_FETCH_WORKERS * 3 {
        executor.execute(image(&format!("{index}.png")), navigation);
    }

    assert_eq!(
        results(&inbox, GENERAL_FETCH_WORKERS * 3).len(),
        GENERAL_FETCH_WORKERS * 3
    );
}

/// An executor whose first `refused` threads the OS will not start.
fn short_staffed(
    refused: usize,
) -> (
    ThreadFetchExecutor<MockTransport, AllowAllPolicy, PngImageDecoder>,
    FetchInbox,
    usize,
) {
    let (outbox, inbox) = fetch_channel();
    let fetcher = HttpFetcher::new(MockTransport::new(), AllowAllPolicy::new(), PngImageDecoder);
    let mut asked = 0;
    let executor = ThreadFetchExecutor::staffed(fetcher, outbox, |body: WorkerBody| {
        asked += 1;
        if asked <= refused {
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        }
        spawn_thread(body)
    });
    (executor, inbox, asked)
}

#[test]
fn the_pool_starts_exactly_its_configured_threads() {
    let (_executor, _inbox, asked) = short_staffed(0);

    assert_eq!(asked, ALL_WORKERS);
}

#[test]
fn a_request_no_thread_can_run_is_answered_with_a_failure() {
    let (executor, inbox, _) = short_staffed(ALL_WORKERS);

    executor.execute(document("a.html"), navigation());

    let answer = inbox.next_ready().unwrap().navigation();
    assert_eq!(answer, navigation());
}

#[test]
fn with_only_the_reserved_workers_an_image_fails_instead_of_waiting() {
    let (executor, inbox, _) = short_staffed(GENERAL_FETCH_WORKERS);

    executor.execute(image("a.png"), navigation());

    assert!(inbox.next_ready().is_some());
}
