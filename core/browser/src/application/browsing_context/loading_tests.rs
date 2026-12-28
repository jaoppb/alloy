//! Loading and stopping, driven by commands and results alone (#499).

use network::Url;

use super::kept_pages_tests::{
    STYLED, TestContext, answer, answer_all, asked, context, image_of, land, page, requests, visit,
};
use crate::domain::{
    BrowserEffect, Effects, FetchFailure, FetchResult, ImageState, ResponseHeaders,
};

fn damaged(effects: &Effects) -> bool {
    effects
        .as_slice()
        .iter()
        .any(|effect| matches!(effect, BrowserEffect::ContentDamaged(_)))
}

fn address_of(effects: &Effects) -> Option<Url> {
    effects.iter().find_map(|effect| match effect {
        BrowserEffect::AddressChanged(_, url) => Some(url.clone()),
        _ => None,
    })
}

/// Whether the queued fetches are dropped, and before any new one is asked
/// for, so that the drop cannot take the new ones with it.
fn dropped_before_asking(effects: &Effects) -> bool {
    matches!(
        effects.as_slice().first(),
        Some(BrowserEffect::FetchesSuperseded(current))
            if requests(effects).iter().all(|(_, navigation)| navigation == current)
    )
}

fn image_state(context: &TestContext, found: &Effects) -> Option<ImageState> {
    context
        .document()
        .and_then(|document| document.images().state(image_of(found)))
}

fn rules(context: &TestContext) -> usize {
    context
        .document()
        .map_or(0, |document| document.sheets().rules().count())
}

#[test]
fn a_page_loads_until_the_document_and_every_subresource_are_answered() {
    let mut context = context();
    assert!(!context.is_loading());

    let effects = context.navigate(page("a"));
    assert!(context.is_loading());
    let found = land(&mut context, &effects, STYLED, ResponseHeaders::default());
    let sent = requests(&found);
    answer(&mut context, &sent[0], ResponseHeaders::default());
    answer(&mut context, &sent[2], ResponseHeaders::default());
    assert!(context.is_loading(), "one sheet is still on its way");

    answer(&mut context, &sent[1], ResponseHeaders::default());

    assert!(!context.is_loading());
}

#[test]
fn failed_subresources_end_the_loading() {
    let mut context = context();
    let found = visit(&mut context, "a", STYLED);

    for (request, navigation) in requests(&found) {
        let failed = request.failed(FetchFailure::new("404"));
        context.complete(FetchResult::new(navigation, failed));
    }

    assert!(!context.is_loading());
}

#[test]
fn stop_before_the_document_lands_keeps_the_old_page_and_records_nothing() {
    let mut context = context();
    let first = visit(&mut context, "a", "<title>a</title>");
    answer_all(&mut context, &first);
    let pending = context.navigate(page("b"));

    let stopped = context.stop();

    assert_eq!(address_of(&stopped), Some(page("a")));
    assert!(!damaged(&stopped));
    assert!(!context.is_loading());
    land(
        &mut context,
        &pending,
        "<title>b</title>",
        ResponseHeaders::default(),
    );
    assert_eq!(context.document().unwrap().url(), Some(&page("a")));
    assert_eq!(context.history().entries().len(), 1);
}

#[test]
fn stop_of_a_first_load_leaves_the_address_asked_for() {
    let mut context = context();
    let pending = context.navigate(page("a"));

    let stopped = context.stop();

    assert_eq!(stopped.len(), 1, "{stopped:?}");
    assert!(dropped_before_asking(&stopped));
    assert!(!context.is_loading());
    assert!(!context.can_reload());
    land(&mut context, &pending, "", ResponseHeaders::default());
    assert!(context.document().is_none());
}

#[test]
fn stop_drops_what_is_on_its_way_and_ignores_its_late_answers() {
    let mut context = context();
    let found = visit(&mut context, "a", STYLED);
    let sent = requests(&found);
    answer(&mut context, &sent[0], ResponseHeaders::default());

    let stopped = context.stop();

    assert!(damaged(&stopped), "the alt text has to show");
    assert_eq!(address_of(&stopped), None, "typed text is left alone");
    assert!(!context.is_loading());
    assert_eq!(image_state(&context, &found), Some(ImageState::Failed));
    for request in &sent[1..] {
        answer(&mut context, request, ResponseHeaders::default());
    }
    assert_eq!(rules(&context), 1, "what arrived before the stop stays");
    assert_eq!(image_state(&context, &found), Some(ImageState::Failed));
    assert!(!context.is_loading());
}

#[test]
fn stop_with_nothing_loading_does_nothing() {
    let mut context = context();
    assert!(context.stop().is_empty());
    let found = visit(&mut context, "a", STYLED);
    answer_all(&mut context, &found);

    assert!(context.stop().is_empty());
}

#[test]
fn a_stopped_page_left_and_returned_to_asks_for_what_it_lacks() {
    let mut context = context();
    let found = visit(&mut context, "a", STYLED);
    answer(
        &mut context,
        &requests(&found)[0],
        ResponseHeaders::default(),
    );
    let stopped = context.stop();
    assert!(dropped_before_asking(&stopped));
    visit(&mut context, "b", "");

    let back = context.go_back();

    assert!(dropped_before_asking(&back), "{back:?}");
    assert_eq!(asked(&back), ["/two.css", "/p.png"]);
    assert!(context.is_loading(), "a stopped page is never complete");
    assert_eq!(image_state(&context, &found), Some(ImageState::Loading));
    answer_all(&mut context, &back);
    assert_eq!(rules(&context), 2);
    assert!(!context.is_loading());
}

#[test]
fn stop_of_a_navigation_stops_the_page_shown_too() {
    let mut context = context();
    let found = visit(&mut context, "a", STYLED);
    context.navigate(page("b"));

    let stopped = context.stop();

    assert!(damaged(&stopped));
    assert_eq!(address_of(&stopped), Some(page("a")));
    assert!(!context.is_loading());
    assert_eq!(image_state(&context, &found), Some(ImageState::Failed));
}

#[test]
fn a_cancelled_navigation_asks_again_for_what_the_page_awaited() {
    let mut context = context();
    let found = visit(&mut context, "a", STYLED);
    let sent = requests(&found);
    answer(&mut context, &sent[0], ResponseHeaders::default());
    context.navigate(page("b"));
    answer(&mut context, &sent[1], ResponseHeaders::default());

    let jumped = context.navigate(Url::parse("http://example.com/a#here").unwrap());

    assert_eq!(asked(&jumped), ["/two.css", "/p.png"]);
    answer_all(&mut context, &jumped);
    assert_eq!(rules(&context), 2);
    assert!(!context.is_loading());
}

#[test]
fn back_and_forward_are_possible_where_the_commands_act() {
    let mut context = context();
    assert!(!context.can_go_back() && !context.can_go_forward() && !context.can_reload());
    visit(&mut context, "a", "");
    assert!(!context.can_go_back() && context.can_reload());

    context.navigate(page("b"));
    assert!(context.can_go_back(), "back cancels the load");
    assert!(!context.can_go_forward());
    context.stop();
    visit(&mut context, "b", "");
    context.go_back();

    assert!(!context.can_go_back());
    assert!(context.can_go_forward());
}

#[test]
fn a_stopped_page_lacking_only_a_sheet_asks_for_it_on_return() {
    let mut context = context();
    let found = visit(&mut context, "a", STYLED);
    let sent = requests(&found);
    answer(&mut context, &sent[0], ResponseHeaders::default());
    answer(&mut context, &sent[2], ResponseHeaders::default());
    context.stop();
    visit(&mut context, "b", "");

    let back = context.go_back();

    assert_eq!(asked(&back), ["/two.css"]);
    assert!(context.is_loading(), "the stopped sheet is awaited again");
}

#[test]
fn a_section_jump_during_a_load_drops_the_queued_document() {
    let mut context = context();
    let first = visit(&mut context, "a", "<title>a</title>");
    answer_all(&mut context, &first);
    let pending = context.navigate(page("b"));
    let (_, abandoned) = requests(&pending).remove(0);

    let jumped = context.navigate(page("a#x"));

    assert!(dropped_before_asking(&jumped), "{jumped:?}");
    assert!(
        !jumped
            .as_slice()
            .contains(&BrowserEffect::FetchesSuperseded(abandoned))
    );
    assert_eq!(asked(&jumped), Vec::<String>::new());
}

#[test]
fn a_section_jump_during_a_load_asks_again_for_what_the_page_awaits() {
    let mut context = context();
    let found = visit(&mut context, "a", STYLED);
    let sent = requests(&found);
    answer(&mut context, &sent[0], ResponseHeaders::default());
    context.navigate(page("b"));

    let jumped = context.navigate(page("a#x"));

    assert!(dropped_before_asking(&jumped), "{jumped:?}");
    assert_eq!(asked(&jumped), asked(&found)[1..]);
    answer_all(&mut context, &jumped);
    assert!(!context.is_loading());
}
