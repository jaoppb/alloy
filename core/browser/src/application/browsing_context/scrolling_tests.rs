//! Scrolling and section links (#371), with layouts handed in by the test.

#![allow(clippy::unwrap_used)]

use graphics::{Au, Point, Rect, Size};
use network::Url;

use super::BrowsingContext;
use crate::domain::{
    AxisLock, BrowserEffect, Effects, FetchPayload, FetchRequest, FetchResult, LayoutReport,
    LinkTarget, LinkTargets, LoadedDocument, NavigationId, PageLayout, ScrollLocks, ScrollOffset,
    SectionTargets,
};
use crate::infrastructure::MarkupDiscoverer;

type TestContext = BrowsingContext<MarkupDiscoverer>;

const FREE: ScrollLocks = ScrollLocks::new(AxisLock::Free, AxisLock::Free);

fn au(pixels: i32) -> Au {
    Au::from_whole_px(pixels).unwrap()
}

fn size(width: i32, height: i32) -> Size {
    Size::new(au(width), au(height)).unwrap()
}

fn offset(x: i32, y: i32) -> ScrollOffset {
    ScrollOffset::new(au(x), au(y))
}

fn url(text: &str) -> Url {
    Url::parse(text).unwrap()
}

/// A 1000×2000 page in a 400×300 viewport.
fn report(locks: ScrollLocks, targets: SectionTargets) -> LayoutReport {
    let page = PageLayout::new(size(1000, 2000), size(400, 300), locks, targets);
    LayoutReport::new(LinkTargets::default(), page)
}

fn section(id: &str, x: i32, y: i32) -> SectionTargets {
    let mut targets = SectionTargets::default();
    targets.add_id(id, Some(Point::new(au(x), au(y))));
    targets
}

fn started(effects: &Effects) -> Option<NavigationId> {
    effects.iter().find_map(|effect| match effect {
        BrowserEffect::Fetch(FetchRequest::Document(_), navigation) => Some(*navigation),
        _ => None,
    })
}

fn complete(context: &mut TestContext, navigation: NavigationId, at: &str) {
    let tree = dom::parse("<p>x</p>").unwrap().into_tree();
    let loaded = LoadedDocument::new(tree, url(at));
    context.complete(FetchResult::new(
        navigation,
        FetchPayload::Document(Ok(loaded)),
    ));
}

fn loaded(at: &str) -> TestContext {
    let mut context = BrowsingContext::new(MarkupDiscoverer);
    let navigation = started(&context.navigate(url(at))).unwrap();
    complete(&mut context, navigation, at);
    context
}

fn scrolled(effects: &Effects) -> bool {
    effects
        .iter()
        .any(|effect| matches!(effect, BrowserEffect::PageScrolled(_)))
}

#[test]
fn a_scroll_is_clamped_to_the_page_on_both_axes() {
    let mut context = loaded("http://example.com/");
    context.layout_completed(report(FREE, SectionTargets::default()));

    assert!(scrolled(&context.scroll_by(au(5000), au(5000))));
    assert_eq!(context.scroll_offset(), offset(600, 1700));
    assert!(scrolled(&context.scroll_by(au(-5000), au(-5000))));
    assert_eq!(context.scroll_offset(), ScrollOffset::TOP_LEFT);
    assert!(
        !scrolled(&context.scroll_by(au(-1), au(-1))),
        "already there"
    );
}

#[test]
fn a_page_that_fits_does_not_move() {
    let mut context = loaded("http://example.com/");
    let page = PageLayout::new(
        size(400, 300),
        size(400, 300),
        FREE,
        SectionTargets::default(),
    );
    context.layout_completed(LayoutReport::new(LinkTargets::default(), page));

    assert!(context.scroll_by(au(10), au(10)).is_empty());
}

#[test]
fn fractions_of_a_pixel_add_up_and_only_a_whole_one_is_a_scroll() {
    let mut context = loaded("http://example.com/");
    context.layout_completed(report(FREE, SectionTargets::default()));
    let fifth = Au::from_raw(13);

    let moved: Vec<bool> = (0..5)
        .map(|_| scrolled(&context.scroll_by(Au::ZERO, fifth)))
        .collect();

    assert_eq!(moved, [false, false, true, false, false]);
    assert_eq!(context.scroll_offset().y(), Au::from_raw(65));
}

#[test]
fn top_and_bottom_leave_the_horizontal_position() {
    let mut context = loaded("http://example.com/");
    context.layout_completed(report(FREE, SectionTargets::default()));
    context.scroll_by(au(50), au(0));

    context.scroll_to_bottom();
    assert_eq!(context.scroll_offset(), offset(50, 1700));
    context.scroll_to_top();
    assert_eq!(context.scroll_offset(), offset(50, 0));
}

#[test]
fn a_new_document_starts_at_the_top_but_a_new_layout_keeps_and_clamps() {
    let mut context = loaded("http://example.com/");
    context.layout_completed(report(FREE, SectionTargets::default()));
    context.scroll_by(au(0), au(1000));

    let shorter = PageLayout::new(
        size(400, 500),
        size(400, 300),
        FREE,
        SectionTargets::default(),
    );
    context.layout_completed(LayoutReport::new(LinkTargets::default(), shorter));
    assert_eq!(context.scroll_offset(), offset(0, 200));

    let next = started(&context.navigate(url("http://example.com/next"))).unwrap();
    assert_eq!(context.scroll_offset(), offset(0, 200), "not yet replaced");
    complete(&mut context, next, "http://example.com/next");
    assert_eq!(context.scroll_offset(), ScrollOffset::TOP_LEFT);
}

#[test]
fn a_locked_axis_ignores_the_user() {
    for lock in [AxisLock::Hidden, AxisLock::Clip] {
        let mut context = loaded("http://example.com/");
        let locks = ScrollLocks::new(AxisLock::Free, lock);
        context.layout_completed(report(locks, SectionTargets::default()));

        context.scroll_by(au(10), au(10));
        context.scroll_to_bottom();

        assert_eq!(context.scroll_offset(), offset(10, 0), "{lock:?}");
    }
}

#[test]
fn a_section_link_moves_a_hidden_axis_but_not_a_clipped_one() {
    for (lock, y) in [(AxisLock::Hidden, 500), (AxisLock::Clip, 0)] {
        let mut context = loaded("http://example.com/#s");
        let locks = ScrollLocks::new(AxisLock::Free, lock);

        context.layout_completed(report(locks, section("s", 0, 500)));

        assert_eq!(context.scroll_offset(), offset(0, y), "{lock:?}");
    }
}

#[test]
fn a_target_is_held_across_layouts_until_the_user_scrolls() {
    let mut context = loaded("http://example.com/#s");
    context.layout_completed(report(FREE, section("s", 0, 500)));
    context.layout_completed(report(FREE, section("s", 700, 900)));
    assert_eq!(
        context.scroll_offset(),
        offset(600, 900),
        "x was out of sight"
    );

    context.scroll_by(au(0), au(-100));
    context.layout_completed(report(FREE, section("s", 0, 1200)));

    assert_eq!(context.scroll_offset(), offset(600, 800));
}

#[test]
fn a_section_of_the_shown_document_is_reached_without_a_fetch() {
    let mut context = loaded("http://example.com/page");
    context.layout_completed(report(FREE, section("s", 0, 500)));
    let in_flight = started(&context.navigate(url("http://example.com/other"))).unwrap();
    let there = url("http://example.com/page#s");

    let effects = context.navigate(there.clone());

    assert_eq!(started(&effects), None);
    assert!(
        effects
            .as_slice()
            .contains(&BrowserEffect::AddressChanged(context.id(), there))
    );
    assert_eq!(context.scroll_offset(), offset(0, 500));
    complete(&mut context, in_flight, "http://example.com/other");
    assert_eq!(
        context.scroll_offset(),
        offset(0, 500),
        "that load was abandoned"
    );
}

#[test]
fn a_bare_hash_link_stays_on_the_shown_document() {
    let mut context = loaded("http://example.com/page");
    let area = Rect::new(Point::ORIGIN, size(10, 10));
    let page = PageLayout::new(size(400, 2000), size(400, 300), FREE, section("s", 0, 700));
    let links = std::iter::once(LinkTarget::new(area, "#s")).collect();
    context.layout_completed(LayoutReport::new(links, page));
    let link = context.content_regions().next().unwrap().id();

    let effects = context.follow_link(link);

    assert_eq!(started(&effects), None);
    assert_eq!(context.scroll_offset(), offset(0, 700));
}

#[test]
fn the_same_address_without_a_fragment_is_loaded_again() {
    let mut context = loaded("http://example.com/page#s");

    assert!(started(&context.navigate(url("http://example.com/page"))).is_some());
}

#[test]
fn sections_are_found_by_id_then_name_as_written_then_decoded() {
    let at = |y| Some(Point::new(Au::ZERO, au(y)));
    let mut targets = SectionTargets::default();
    targets.add_anchor_name("a b", at(1));
    targets.add_id("a%20b", at(2));
    targets.add_id("c d", at(3));
    targets.add_anchor_name("c%20d", at(4));
    targets.add_id("hidden", None);
    targets.add_anchor_name("hidden", at(5));
    let found = |fragment: &str| {
        let address = url(&format!("http://example.com/#{fragment}"));
        targets.find(address.fragment().unwrap())
    };

    assert_eq!(found("a%20b"), at(2));
    assert_eq!(found("c%20d"), at(3), "an id beats a name");
    assert_eq!(found("hidden"), None, "found, with no place");
    assert_eq!(found(""), Some(Point::ORIGIN));
    assert_eq!(found("ToP"), Some(Point::ORIGIN));
    assert_eq!(found("nothing"), None);
}

#[test]
fn a_failed_layout_stops_scrolling_and_keeps_the_offset() {
    let mut context = loaded("http://example.com/");
    context.layout_completed(report(FREE, SectionTargets::default()));
    context.scroll_by(au(0), au(100));

    context.layout_failed();

    assert!(context.scroll_by(au(0), au(100)).is_empty());
    assert_eq!(context.scroll_offset(), offset(0, 100));
}
