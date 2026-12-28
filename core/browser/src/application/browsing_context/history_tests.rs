//! Back and forward, driven by commands and results alone.

use graphics::{Au, Point, Size};
use network::Url;

use super::BrowsingContext;
use crate::domain::{
    BrowserEffect, CachePolicy, Effects, FetchFailure, FetchPayload, FetchRequest, FetchResult,
    LayoutReport, LinkTargets, LoadedDocument, NavigationId, PageLayout, ResponseHeaders,
    Retention, Return, ScrollLocks, ScrollOffset, SectionTargets,
};
use crate::infrastructure::MarkupDiscoverer;

type TestContext = BrowsingContext<MarkupDiscoverer>;

/// These tests are about pages that are not kept, which history fetches again;
/// kept ones are `kept_pages_tests`.
struct KeepsNothing;

impl CachePolicy for KeepsNothing {
    fn document(&self, _response: &ResponseHeaders) -> Retention {
        Retention::Discard
    }

    fn subresource(&self, _response: &ResponseHeaders) -> Retention {
        Retention::Discard
    }

    fn on_return(&self, _away: std::time::Duration) -> Return {
        Return::Fetch
    }
}

fn context() -> TestContext {
    BrowsingContext::new(MarkupDiscoverer).with_cache_policy(KeepsNothing)
}

fn page(path: &str) -> Url {
    Url::parse(&format!("http://example.com/{path}")).unwrap()
}

/// The document fetch `effects` asks for, if any.
fn fetch(effects: &Effects) -> Option<(Url, NavigationId)> {
    effects.as_slice().iter().find_map(|effect| match effect {
        BrowserEffect::Fetch(FetchRequest::Document(document), navigation) => {
            Some((document.url().clone(), *navigation))
        }
        _ => None,
    })
}

/// Answers the fetch in `effects` as a page served from `at`.
fn land_at(context: &mut TestContext, effects: &Effects, at: &Url) {
    let (_, navigation) = fetch(effects).expect("a fetch to answer");
    let tree = dom::parse("<title>page</title>").unwrap().into_tree();
    let loaded = LoadedDocument::new(tree, at.clone());
    context.complete(FetchResult::new(
        navigation,
        FetchPayload::Document(Ok(loaded)),
    ));
}

fn land(context: &mut TestContext, effects: &Effects) {
    let (asked, _) = fetch(effects).expect("a fetch to answer");
    land_at(context, effects, &asked);
}

fn fail(context: &mut TestContext, effects: &Effects) {
    let (_, navigation) = fetch(effects).expect("a fetch to answer");
    let failure = FetchFailure::new("no answer");
    context.complete(FetchResult::new(
        navigation,
        FetchPayload::Document(Err(failure)),
    ));
}

fn visit(context: &mut TestContext, path: &str) {
    let effects = context.navigate(page(path));
    if fetch(&effects).is_some() {
        land(context, &effects);
    }
}

fn visiting(paths: &[&str]) -> TestContext {
    let mut context = context();
    for path in paths {
        visit(&mut context, path);
    }
    context
}

fn entries(context: &TestContext) -> (Vec<Url>, Option<usize>) {
    let addresses = context
        .history()
        .entries()
        .map(|entry| entry.address().clone())
        .collect();
    (addresses, context.history().current_index())
}

fn pages(paths: &[&str]) -> Vec<Url> {
    paths.iter().map(|path| page(path)).collect()
}

fn au(pixels: i32) -> Au {
    Au::from_raw(pixels.saturating_mul(graphics::AU_PER_PX))
}

/// Lays the page out `height` tall in a 100 px viewport.
fn lay_out(context: &mut TestContext, height: i32) {
    lay_out_as(context, height, SectionTargets::default());
}

/// A 1000 px page whose section `x` starts `top` px down.
fn lay_out_with_section(context: &mut TestContext, top: i32) {
    let mut targets = SectionTargets::default();
    targets.add_id("x", Some(Point::new(Au::ZERO, au(top))));
    lay_out_as(context, 1000, targets);
}

fn lay_out_as(context: &mut TestContext, height: i32, targets: SectionTargets) {
    let layout = PageLayout::new(
        Size::new(au(100), au(height)).unwrap(),
        Size::new(au(100), au(100)).unwrap(),
        ScrollLocks::default(),
        targets,
    );
    context.layout_completed(LayoutReport::new(LinkTargets::default(), layout));
}

fn scrolled_to(context: &TestContext) -> ScrollOffset {
    context.scroll_offset()
}

fn down(pixels: i32) -> ScrollOffset {
    ScrollOffset::new(Au::ZERO, au(pixels))
}

#[test]
fn back_and_forward_fetch_the_neighbouring_entry() {
    let mut context = visiting(&["a", "b"]);

    let back = context.go_back();
    assert_eq!(fetch(&back).unwrap().0, page("a"));
    assert_eq!(entries(&context).1, Some(1), "not moved until it lands");
    land(&mut context, &back);
    assert_eq!(entries(&context), (pages(&["a", "b"]), Some(0)));

    let forward = context.go_forward();
    land(&mut context, &forward);
    assert_eq!(entries(&context), (pages(&["a", "b"]), Some(1)));
}

#[test]
fn back_on_the_first_and_forward_on_the_last_do_nothing() {
    let mut context = context();
    assert!(context.go_back().as_slice().is_empty());
    visit(&mut context, "a");

    assert!(context.go_back().as_slice().is_empty());
    assert!(context.go_forward().as_slice().is_empty());
}

#[test]
fn a_new_navigation_drops_the_entries_ahead() {
    let mut context = visiting(&["a", "b"]);
    let back = context.go_back();
    land(&mut context, &back);

    visit(&mut context, "c");

    assert_eq!(entries(&context), (pages(&["a", "c"]), Some(1)));
}

#[test]
fn a_superseded_navigation_leaves_no_entry() {
    let mut context = visiting(&["a"]);
    let stale = context.navigate(page("b"));
    let latest = context.navigate(page("c"));

    land(&mut context, &stale);
    land(&mut context, &latest);

    assert_eq!(entries(&context), (pages(&["a", "c"]), Some(1)));
}

#[test]
fn a_redirect_is_one_entry_at_the_final_address() {
    let mut context = visiting(&["a"]);
    let effects = context.navigate(page("short"));

    land_at(&mut context, &effects, &page("long"));

    assert_eq!(entries(&context), (pages(&["a", "long"]), Some(1)));
}

#[test]
fn a_failed_navigation_is_one_entry_and_can_be_returned_to() {
    let mut context = visiting(&["a"]);
    let failed = context.navigate(page("down"));
    fail(&mut context, &failed);
    assert_eq!(entries(&context), (pages(&["a", "down"]), Some(1)));

    let back = context.go_back();
    land(&mut context, &back);
    let forward = context.go_forward();

    assert_eq!(fetch(&forward).unwrap().0, page("down"), "tried again");
}

#[test]
fn going_to_the_address_shown_replaces_and_keeps_the_entries_ahead() {
    let mut context = visiting(&["a", "b"]);
    let back = context.go_back();
    land(&mut context, &back);

    visit(&mut context, "a");

    assert_eq!(entries(&context), (pages(&["a", "b"]), Some(0)));
}

#[test]
fn retrying_an_error_page_replaces_its_entry() {
    let mut context = visiting(&["a"]);
    let failed = context.navigate(page("b"));
    fail(&mut context, &failed);

    visit(&mut context, "b");

    assert_eq!(entries(&context), (pages(&["a", "b"]), Some(1)));
}

#[test]
fn back_twice_while_loading_goes_two_back() {
    let mut context = visiting(&["a", "b", "c"]);

    context.go_back();
    let second = context.go_back();
    land(&mut context, &second);

    assert_eq!(entries(&context), (pages(&["a", "b", "c"]), Some(0)));
}

#[test]
fn returning_to_the_entry_shown_cancels_the_load() {
    let mut context = visiting(&["a", "b"]);
    let back = context.go_back();

    let forward = context.go_forward();
    land(&mut context, &back);

    assert_eq!(
        forward.as_slice(),
        [BrowserEffect::AddressChanged(context.id(), page("b"))]
    );
    assert_eq!(entries(&context), (pages(&["a", "b"]), Some(1)));
}

#[test]
fn back_during_a_link_load_cancels_it_and_forward_does_nothing() {
    let mut context = visiting(&["a", "b"]);
    let link = context.navigate(page("c"));
    assert!(context.go_forward().as_slice().is_empty());

    context.go_back();
    land(&mut context, &link);

    assert_eq!(entries(&context), (pages(&["a", "b"]), Some(1)));
}

#[test]
fn a_section_jump_is_an_entry_traversed_without_a_fetch() {
    let mut context = visiting(&["a", "a#x"]);
    assert_eq!(entries(&context), (pages(&["a", "a#x"]), Some(1)));

    let back = context.go_back();

    assert_eq!(fetch(&back), None);
    assert_eq!(entries(&context).1, Some(0));
    assert_eq!(context.document().unwrap().url(), Some(&page("a")));
}

#[test]
fn jumping_to_the_section_already_shown_adds_nothing() {
    let context = visiting(&["a", "a#x", "a#x"]);

    assert_eq!(entries(&context), (pages(&["a", "a#x"]), Some(1)));
}

#[test]
fn a_left_document_is_fetched_once_and_its_sections_stay_together() {
    let mut context = visiting(&["a", "a#x", "b"]);
    let back = context.go_back();
    assert_eq!(fetch(&back).unwrap().0, page("a#x"));
    land(&mut context, &back);

    let again = context.go_back();

    assert_eq!(fetch(&again), None);
    assert_eq!(context.document().unwrap().url(), Some(&page("a")));
}

#[test]
fn a_redirected_return_no_longer_shares_its_sections() {
    let mut context = visiting(&["a", "a#x", "b"]);
    let back = context.go_back();
    land_at(&mut context, &back, &page("moved"));

    let again = context.go_back();

    assert_eq!(fetch(&again).unwrap().0, page("a"));
}

#[test]
fn a_redirected_return_opens_at_its_own_section_not_the_old_offset() {
    let mut context = visiting(&["a"]);
    lay_out(&mut context, 1000);
    context.scroll_by(Au::ZERO, au(500));
    visit(&mut context, "b");

    let back = context.go_back();
    land_at(&mut context, &back, &page("login#x"));
    lay_out_with_section(&mut context, 300);

    assert_eq!(scrolled_to(&context), down(300));
}

#[test]
fn going_back_from_a_failed_section_return_fetches_its_document() {
    let mut context = visiting(&["a", "a#x", "b"]);
    let back = context.go_back();
    fail(&mut context, &back);

    let again = context.go_back();

    assert_eq!(fetch(&again).unwrap().0, page("a"));
}

#[test]
fn a_page_left_before_its_section_was_found_returns_to_the_section() {
    let mut context = visiting(&["a#x", "b"]);

    let back = context.go_back();
    land(&mut context, &back);
    lay_out_with_section(&mut context, 300);

    assert_eq!(scrolled_to(&context), down(300));
}

#[test]
fn a_returned_page_is_held_where_it_was_left_while_it_grows() {
    let mut context = visiting(&["a"]);
    lay_out(&mut context, 1000);
    context.scroll_by(Au::ZERO, au(500));
    visit(&mut context, "b");
    let back = context.go_back();
    land(&mut context, &back);

    lay_out(&mut context, 300);
    assert_eq!(scrolled_to(&context), down(200), "kept inside a short page");
    lay_out(&mut context, 1000);
    assert_eq!(scrolled_to(&context), down(500), "late images arrived");

    context.scroll_by(Au::ZERO, au(-100));
    lay_out(&mut context, 2000);
    assert_eq!(scrolled_to(&context), down(400), "the user let go");
}

#[test]
fn a_traversal_within_the_document_restores_each_offset() {
    let mut context = visiting(&["a"]);
    lay_out(&mut context, 1000);
    context.scroll_by(Au::ZERO, au(100));
    context.navigate(page("a#x"));
    context.scroll_by(Au::ZERO, au(600));

    let back = context.go_back();
    assert_eq!(scrolled_to(&context), down(100));
    assert!(
        back.as_slice()
            .contains(&BrowserEffect::PageScrolled(context.id()))
    );

    context.go_forward();
    assert_eq!(scrolled_to(&context), down(700));
}

#[test]
fn the_error_card_does_not_overwrite_a_saved_offset() {
    let mut context = visiting(&["a"]);
    lay_out(&mut context, 1000);
    context.scroll_by(Au::ZERO, au(500));
    visit(&mut context, "b");
    let back = context.go_back();
    fail(&mut context, &back);
    lay_out(&mut context, 100);
    let forward = context.go_forward();
    land(&mut context, &forward);

    let again = context.go_back();
    land(&mut context, &again);
    lay_out(&mut context, 1000);

    assert_eq!(scrolled_to(&context), down(500));
}

#[test]
fn the_saved_offset_wins_over_the_fragment_of_the_address() {
    let mut context = visiting(&["a#x"]);
    lay_out_with_section(&mut context, 300);
    assert_eq!(scrolled_to(&context), down(300));
    context.scroll_by(Au::ZERO, au(200));
    visit(&mut context, "b");

    let back = context.go_back();
    land(&mut context, &back);
    lay_out_with_section(&mut context, 300);

    assert_eq!(scrolled_to(&context), down(500));
}

#[test]
fn a_jump_before_the_first_layout_is_kept() {
    let mut context = visiting(&["a"]);

    context.navigate(page("a#x"));
    lay_out_with_section(&mut context, 500);

    assert_eq!(scrolled_to(&context), down(500));
}

#[test]
fn a_jump_after_a_failed_layout_is_kept() {
    let mut context = visiting(&["a"]);
    context.layout_failed();

    context.navigate(page("a#x"));
    lay_out_with_section(&mut context, 500);

    assert_eq!(scrolled_to(&context), down(500));
}

#[test]
fn going_back_without_a_layout_still_restores_the_saved_offset() {
    let mut context = visiting(&["a"]);
    lay_out(&mut context, 1000);
    context.scroll_by(Au::ZERO, au(500));
    context.navigate(page("a#x"));
    context.scroll_by(Au::ZERO, au(100));
    context.layout_failed();

    context.go_back();
    lay_out(&mut context, 1000);

    assert_eq!(scrolled_to(&context), down(500));
}

#[test]
fn reload_fetches_the_page_shown_again_and_adds_no_entry() {
    let mut context = visiting(&["a", "b"]);
    let back = context.go_back();
    land(&mut context, &back);

    let reload = context.reload();

    assert_eq!(fetch(&reload).unwrap().0, page("a"));
    land(&mut context, &reload);
    assert_eq!(entries(&context), (pages(&["a", "b"]), Some(0)));
    assert_eq!(context.stats().navigations(), 4);
}

#[test]
fn reload_during_a_load_fetches_the_page_on_screen_and_supersedes_it() {
    let mut context = visiting(&["a"]);
    let slow = context.navigate(page("b"));

    let reload = context.reload();

    assert_eq!(fetch(&reload).unwrap().0, page("a"));
    assert!(reload.as_slice().iter().any(
        |effect| matches!(effect, BrowserEffect::NavigationStarted(_, url) if *url == page("a"))
    ));
    land(&mut context, &slow);
    land(&mut context, &reload);
    assert_eq!(entries(&context), (pages(&["a"]), Some(0)));
}

#[test]
fn reload_without_an_entry_leaves_the_first_load_alone() {
    let mut context = context();
    assert!(context.reload().as_slice().is_empty());
    let first = context.navigate(page("a"));

    assert!(context.reload().as_slice().is_empty());

    land(&mut context, &first);
    assert_eq!(entries(&context), (pages(&["a"]), Some(0)));
}

#[test]
fn reload_retries_an_error_page() {
    let mut context = context();
    let failed = context.navigate(page("down"));
    fail(&mut context, &failed);

    let reload = context.reload();

    assert_eq!(fetch(&reload).unwrap().0, page("down"));
    land(&mut context, &reload);
    assert_eq!(entries(&context), (pages(&["down"]), Some(0)));
}

#[test]
fn a_reloaded_page_comes_back_where_it_was_scrolled() {
    let mut context = visiting(&["a"]);
    lay_out(&mut context, 1000);
    context.scroll_by(Au::ZERO, au(300));

    let reload = context.reload();
    land(&mut context, &reload);
    lay_out(&mut context, 1000);

    assert_eq!(scrolled_to(&context), down(300));
}

#[test]
fn a_failed_reload_keeps_the_entry_and_the_offset_for_the_next_one() {
    let mut context = visiting(&["a"]);
    lay_out(&mut context, 1000);
    context.scroll_by(Au::ZERO, au(300));

    let failed = context.reload();
    fail(&mut context, &failed);
    lay_out(&mut context, 100);
    assert_eq!(entries(&context), (pages(&["a"]), Some(0)));
    let again = context.reload();
    land(&mut context, &again);
    lay_out(&mut context, 1000);

    assert_eq!(scrolled_to(&context), down(300));
}

/// A new context holding what `paths` left, the first of them shown.
fn restored(paths: &[&str]) -> TestContext {
    let mut before = visiting(paths);
    let effects = before.go_back();
    land(&mut before, &effects);
    let mut after = context();
    after.restore_history(before.history_snapshot());
    after
}

fn addresses(context: &TestContext) -> Vec<Url> {
    context
        .history()
        .entries()
        .map(|entry| entry.address().clone())
        .collect()
}

#[test]
fn a_restored_history_reloads_the_entry_that_was_shown() {
    let mut context = restored(&["a", "b"]);

    let effects = context.reload();
    land(&mut context, &effects);

    assert_eq!(addresses(&context), [page("a"), page("b")]);
    assert_eq!(context.history().current_index(), Some(0));
    assert!(context.can_go_forward());
}

#[test]
fn an_address_opened_over_a_restored_history_is_added_after_the_entry_shown() {
    let mut context = restored(&["a", "b"]);

    visit(&mut context, "c");

    assert_eq!(addresses(&context), [page("a"), page("c")]);
}

#[test]
fn going_back_to_a_restored_entry_before_anything_loaded_fetches_it() {
    let mut context = restored(&["a", "b"]);
    let _still_loading = context.navigate(page("c"));

    let effects = context.go_back();

    assert_eq!(fetch(&effects).map(|(url, _)| url), Some(page("a")));
}

#[test]
fn the_snapshot_holds_where_the_page_on_screen_is() {
    let mut context = visiting(&["a"]);
    lay_out(&mut context, 1000);
    context.scroll_by(Au::ZERO, au(40));

    let snapshot = context.history_snapshot();

    let offset = snapshot
        .current()
        .and_then(crate::domain::HistoryEntry::offset);
    assert_eq!(offset, Some(down(40)));
    assert_eq!(context.history().current().unwrap().offset(), None);
}

#[test]
fn a_context_that_has_been_somewhere_keeps_its_own_history() {
    let mut context = visiting(&["a"]);

    context.restore_history(restored(&["x", "y"]).history_snapshot());

    assert_eq!(addresses(&context), [page("a")]);
}
