//! The page cache, driven by commands and results alone (#500).

use std::time::Duration;

use graphics::{Color, Framebuffer, ImageId, SurfaceSize};
use network::{HeaderMap, HeaderName, HeaderValue, Url};

use super::BrowsingContext;
use crate::domain::{
    BrowserEffect, CacheLimits, CachePolicy, DefaultCachePolicy, Effects, FetchFailure,
    FetchPayload, FetchRequest, FetchResult, ImageState, LayoutReport, LinkTargets, LoadedDocument,
    NavigationId, PageLayout, ResponseHeaders, Retention, Return, SubresourceRequest,
};
use crate::infrastructure::MarkupDiscoverer;

pub(super) type TestContext = BrowsingContext<MarkupDiscoverer>;

pub(super) const STYLED: &str = r#"<title>styled</title><link rel="stylesheet" href="one.css"><link rel="stylesheet" href="two.css"><img src="p.png">"#;

pub(super) fn context() -> TestContext {
    BrowsingContext::new(MarkupDiscoverer)
}

pub(super) fn page(path: &str) -> Url {
    Url::parse(&format!("http://example.com/{path}")).unwrap()
}

pub(super) fn no_store() -> ResponseHeaders {
    let mut headers = HeaderMap::new();
    headers.set(
        HeaderName::new("cache-control").unwrap(),
        HeaderValue::from_text("no-store").unwrap(),
    );
    ResponseHeaders::new(headers)
}

pub(super) fn requests(effects: &Effects) -> Vec<(FetchRequest, NavigationId)> {
    effects
        .as_slice()
        .iter()
        .filter_map(|effect| match effect {
            BrowserEffect::Fetch(request, navigation) => Some((request.clone(), *navigation)),
            _ => None,
        })
        .collect()
}

pub(super) fn asked(effects: &Effects) -> Vec<String> {
    requests(effects)
        .iter()
        .map(|(request, _)| request.url().path().to_string())
        .collect()
}

/// Answers the document fetch in `effects` with `markup`; returns what the page
/// asks for.
pub(super) fn land(
    context: &mut TestContext,
    effects: &Effects,
    markup: &str,
    headers: ResponseHeaders,
) -> Effects {
    let (request, navigation) = requests(effects).remove(0);
    let tree = dom::parse(markup).unwrap().into_tree();
    let loaded = LoadedDocument::new(tree, request.url().clone()).with_markup_bytes(markup.len());
    let result = FetchResult::new(navigation, FetchPayload::Document(Ok(loaded)));
    context.complete(result.with_headers(headers))
}

pub(super) fn visit(context: &mut TestContext, path: &str, markup: &str) -> Effects {
    let effects = context.navigate(page(path));
    land(context, &effects, markup, ResponseHeaders::default())
}

fn picture(side: u32) -> Framebuffer {
    let square = SurfaceSize::new(side, side).unwrap();
    Framebuffer::filled(square, Color::rgb(255, 0, 0)).unwrap()
}

/// The answer to one subresource request: a sheet of one rule, or a picture.
pub(super) fn answer(
    context: &mut TestContext,
    (request, navigation): &(FetchRequest, NavigationId),
    headers: ResponseHeaders,
) {
    let payload = match request {
        FetchRequest::Subresource(SubresourceRequest::Stylesheet(sheet)) => {
            let text = format!("{} {{ color: red }}", "p");
            FetchPayload::Stylesheet(sheet.clone(), Ok(text))
        }
        FetchRequest::Subresource(SubresourceRequest::Image(image)) => {
            FetchPayload::Image(image.id(), Ok(picture(1).into()))
        }
        FetchRequest::Document(_) => panic!("not a subresource"),
    };
    let result = FetchResult::new(*navigation, payload);
    context.complete(result.with_headers(headers));
}

pub(super) fn answer_all(context: &mut TestContext, effects: &Effects) {
    for request in requests(effects) {
        answer(context, &request, ResponseHeaders::default());
    }
}

pub(super) fn image_of(effects: &Effects) -> ImageId {
    requests(effects)
        .iter()
        .find_map(|(request, _)| match request {
            FetchRequest::Subresource(SubresourceRequest::Image(image)) => Some(image.id()),
            _ => None,
        })
        .expect("the page has an image")
}

#[test]
fn a_complete_page_returns_without_a_request_with_its_offset_and_title() {
    let mut context = context();
    let found = visit(&mut context, "a", STYLED);
    answer_all(&mut context, &found);
    visit(&mut context, "b", "<title>b</title>");

    let back = context.go_back();

    assert!(requests(&back).is_empty(), "{back:?}");
    assert_eq!(context.history().current_index(), Some(0));
    let document = context.document().unwrap();
    assert_eq!(document.url(), Some(&page("a")));
    assert_eq!(document.sheets().rules().count(), 2);
    assert!(back.as_slice().iter().any(|effect| matches!(
        effect,
        BrowserEffect::TitleChanged(_, title) if title.clone().into_string() == "styled"
    )));
    let forward = context.go_forward();
    assert!(requests(&forward).is_empty());
}

#[test]
fn a_page_left_while_loading_asks_only_for_what_is_missing() {
    let mut context = context();
    let found = visit(&mut context, "a", STYLED);
    let sent = requests(&found);
    answer(&mut context, &sent[1], ResponseHeaders::default());
    visit(&mut context, "b", "");

    let back = context.go_back();

    assert_eq!(asked(&back), ["/one.css", "/p.png"]);
    for request in &sent {
        answer(&mut context, request, ResponseHeaders::default());
    }
    assert_eq!(
        context.document().unwrap().sheets().rules().count(),
        1,
        "an answer to the old navigation is ignored"
    );
    answer_all(&mut context, &back);
    assert_eq!(context.document().unwrap().sheets().rules().count(), 2);
}

#[test]
fn a_failed_subresource_is_asked_for_again() {
    let mut context = context();
    let found = visit(&mut context, "a", r#"<img src="p.png">"#);
    let (request, navigation) = requests(&found).remove(0);
    let failed = request.failed(FetchFailure::new("404"));
    context.complete(FetchResult::new(navigation, failed));
    visit(&mut context, "b", "");

    let back = context.go_back();

    assert_eq!(asked(&back), ["/p.png"]);
    let images = context.document().unwrap().images();
    assert_eq!(images.state(image_of(&found)), Some(ImageState::Loading));
}

#[test]
fn a_no_store_document_is_fetched_again() {
    let mut context = context();
    let effects = context.navigate(page("a"));
    land(&mut context, &effects, "", no_store());
    visit(&mut context, "b", "");

    let back = context.go_back();

    assert_eq!(asked(&back), ["/a"]);
}

#[test]
fn a_no_store_sheet_and_image_are_dropped_and_asked_for_again() {
    let mut context = context();
    let found = visit(&mut context, "a", STYLED);
    let sent = requests(&found);
    answer(&mut context, &sent[0], no_store());
    answer(&mut context, &sent[1], ResponseHeaders::default());
    answer(&mut context, &sent[2], no_store());
    visit(&mut context, "b", "");

    let back = context.go_back();

    assert_eq!(asked(&back), ["/one.css", "/p.png"]);
    let document = context.document().unwrap();
    assert_eq!(document.sheets().rules().count(), 1);
    assert_eq!(document.images().pictures().count(), 0);
}

#[test]
fn a_failed_navigation_keeps_the_page_it_left_but_not_the_error_card() {
    let mut context = context();
    visit(&mut context, "a", "");
    let effects = context.navigate(page("down"));
    let (request, navigation) = requests(&effects).remove(0);
    context.complete(FetchResult::new(
        navigation,
        request.failed(FetchFailure::new("no answer")),
    ));

    let back = context.go_back();
    assert!(requests(&back).is_empty());

    assert_eq!(asked(&context.go_forward()), ["/down"]);
}

#[test]
fn a_reload_fetches_and_the_old_copy_is_not_kept() {
    let mut context = context();
    visit(&mut context, "a", "");

    let reload = context.reload();
    assert_eq!(asked(&reload), ["/a"]);
    land(&mut context, &reload, "", ResponseHeaders::default());
    visit(&mut context, "b", "");

    assert!(requests(&context.go_back()).is_empty());
}

#[test]
fn going_back_during_a_load_restores_and_drops_the_load() {
    let mut context = context();
    visit(&mut context, "a", "");
    visit(&mut context, "b", "");
    context.go_back();
    let slow = context.navigate(page("c"));

    let back = context.go_back();
    let stale = land(&mut context, &slow, "", ResponseHeaders::default());

    assert!(requests(&back).is_empty());
    assert!(stale.is_empty());
    assert_eq!(context.document().unwrap().url(), Some(&page("a")));
}

#[test]
fn a_link_region_of_the_page_left_does_not_resolve_on_the_page_restored() {
    let mut context = context();
    visit(&mut context, "a", "");
    visit(&mut context, "b", "");
    let targets = std::iter::once(crate::domain::LinkTarget::new(
        graphics::Rect::default(),
        "/x",
    ))
    .collect::<LinkTargets>();
    context.layout_completed(LayoutReport::new(targets, PageLayout::default()));
    let region = context.content_regions().next().unwrap().id();

    context.go_back();

    assert!(context.follow_link(region).is_empty());
}

#[test]
fn a_new_navigation_drops_the_pages_ahead() {
    let mut context = context();
    visit(&mut context, "a", "");
    visit(&mut context, "b", "");
    context.go_back();

    visit(&mut context, "c", "");

    assert_eq!(context.cache.len(), 1);
}

#[test]
fn the_least_recently_shown_page_is_dropped_first() {
    let mut context = context();
    for path in ["0", "1", "2", "3", "4", "5", "6", "7"] {
        visit(&mut context, path, "");
    }

    assert_eq!(context.cache.len(), 6);
    for _ in 0..6 {
        assert!(requests(&context.go_back()).is_empty());
    }
    assert_eq!(asked(&context.go_back()), ["/0"]);
}

#[test]
fn a_picture_shared_by_pages_is_held_and_counted_once() {
    let mut context = context();
    context.cache.limit_to(CacheLimits {
        pages: 6,
        bytes: 100 * 100 * 4 + 1000,
    });
    for path in ["a", "b", "c"] {
        let found = visit(&mut context, path, r#"<img src="p.png">"#);
        let (request, navigation) = requests(&found).remove(0);
        let FetchRequest::Subresource(SubresourceRequest::Image(image)) = request else {
            panic!("an image");
        };
        let payload = FetchPayload::Image(image.id(), Ok(picture(100).into()));
        context.complete(FetchResult::new(navigation, payload));
    }

    assert_eq!(context.cache.len(), 2);
    let shown = context.document().unwrap().images().pictures().next();
    let shown = std::sync::Arc::as_ptr(shown.unwrap());
    context.go_back();
    let restored = context.document().unwrap().images().pictures().next();
    assert_eq!(std::sync::Arc::as_ptr(restored.unwrap()), shown);
}

#[test]
fn pages_over_the_byte_limit_are_dropped_and_an_oversized_one_is_never_kept() {
    let mut context = context();
    context.cache.limit_to(CacheLimits {
        pages: 6,
        bytes: 10,
    });
    visit(&mut context, "a", "123456");
    visit(&mut context, "b", "123456");
    visit(&mut context, "big", "12345678901");
    visit(&mut context, "c", "");

    assert_eq!(asked(&context.go_back()), ["/big"], "too large by itself");
    assert!(context.cache.len() <= 2);
}

struct Expiring;

impl CachePolicy for Expiring {
    fn document(&self, response: &ResponseHeaders) -> Retention {
        DefaultCachePolicy.document(response)
    }

    fn subresource(&self, response: &ResponseHeaders) -> Retention {
        DefaultCachePolicy.subresource(response)
    }

    fn on_return(&self, away: Duration) -> Return {
        if away > Duration::from_mins(1) {
            return Return::Fetch;
        }
        Return::Restore
    }
}

#[test]
fn the_policy_is_asked_how_long_the_page_was_left() {
    let mut context = context().with_cache_policy(Expiring);
    visit(&mut context, "a", "");
    context.set_time(Duration::from_secs(10));
    visit(&mut context, "b", "");

    context.set_time(Duration::from_secs(70));
    assert!(requests(&context.go_back()).is_empty());
    context.set_time(Duration::from_secs(200));
    assert_eq!(asked(&context.go_forward()), ["/b"]);
}
