//! Tests for HTML5 tree construction rules and tag omission scoping (issue #78, WHATWG §13.2.6.4.7).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use html::{MockEvent, MockTreeSink, NodeHandle, ParseErrorCode, parse_with_sink};

fn events_of(source: &str) -> Vec<MockEvent> {
    let mut sink = MockTreeSink::new();
    parse_with_sink(source, &mut sink)
        .unwrap_or_else(|err| panic!("{source:?} must not abort: {err}"));
    sink.events().to_vec()
}

fn elements_named(events: &[MockEvent], name: &str) -> Vec<NodeHandle> {
    events
        .iter()
        .filter_map(|event| match event {
            MockEvent::CreateElement { id, tag, .. } if tag == name => Some(*id),
            _ => None,
        })
        .collect()
}

fn parent_of(events: &[MockEvent], node: NodeHandle) -> Option<NodeHandle> {
    events.iter().find_map(|event| match event {
        MockEvent::AppendChild { parent, child } if *child == node => Some(*parent),
        _ => None,
    })
}

#[test]
fn nested_li_remains_child_of_inner_ul() {
    let events = events_of("<ul><li>a<ul><li>b</ul></ul>");
    let uls = elements_named(&events, "ul");
    let lis = elements_named(&events, "li");
    assert_eq!(uls.len(), 2, "must create two <ul> elements");
    assert_eq!(lis.len(), 2, "must create two <li> elements");

    let outer_ul = uls[0];
    let outer_li = lis[0];
    let inner_ul = uls[1];
    let inner_li = lis[1];

    assert_eq!(parent_of(&events, outer_li), Some(outer_ul));
    assert_eq!(parent_of(&events, inner_ul), Some(outer_li));
    assert_eq!(
        parent_of(&events, inner_li),
        Some(inner_ul),
        "inner <li> must remain a child of the inner <ul>"
    );
}

#[test]
fn definition_list_omission_yields_sibling_children() {
    let events = events_of("<dl><dt>a<dd>b<dt>c</dl>");
    let dls = elements_named(&events, "dl");
    let dts = elements_named(&events, "dt");
    let dds = elements_named(&events, "dd");
    assert_eq!(dls.len(), 1, "must create one <dl> element");
    assert_eq!(dts.len(), 2, "must create two <dt> elements");
    assert_eq!(dds.len(), 1, "must create one <dd> element");

    let dl = dls[0];
    let dt1 = dts[0];
    let dd = dds[0];
    let dt2 = dts[1];

    assert_eq!(parent_of(&events, dt1), Some(dl));
    assert_eq!(parent_of(&events, dd), Some(dl));
    assert_eq!(parent_of(&events, dt2), Some(dl));
}

#[test]
fn flat_list_omission_yields_siblings() {
    let events = events_of("<ul><li>One<li>Two</ul>");
    let uls = elements_named(&events, "ul");
    let items = elements_named(&events, "li");
    assert_eq!(uls.len(), 1);
    assert_eq!(items.len(), 2);

    let ul = uls[0];
    assert_eq!(parent_of(&events, items[0]), Some(ul));
    assert_eq!(parent_of(&events, items[1]), Some(ul));
    assert_ne!(parent_of(&events, items[1]), Some(items[0]));
}

#[test]
fn div_inside_li_does_not_prevent_omission() {
    let events = events_of("<ul><li><div>One<li>Two</ul>");
    let uls = elements_named(&events, "ul");
    let items = elements_named(&events, "li");
    assert_eq!(uls.len(), 1);
    assert_eq!(items.len(), 2);

    let ul = uls[0];
    assert_eq!(parent_of(&events, items[0]), Some(ul));
    assert_eq!(parent_of(&events, items[1]), Some(ul));
}

#[test]
fn textarea_rcdata_yields_one_text_child_and_no_element_child() {
    let events = events_of("<textarea><b>x</b> &amp;</textarea>");
    let textarea = only_element_named(&events, "textarea");

    assert!(
        elements_named(&events, "b").is_empty(),
        "<b> must stay text"
    );
    assert_eq!(text_children_of(&events, textarea), ["<b>x</b> &"]);
}

#[test]
fn title_rcdata_yields_one_text_child_and_no_element_child() {
    let events = events_of("<title>a <b>b</b> &amp;</title>");
    let title = only_element_named(&events, "title");

    assert!(
        elements_named(&events, "b").is_empty(),
        "<b> must stay text"
    );
    assert_eq!(text_children_of(&events, title), ["a <b>b</b> &"]);
}

fn text_children_of(events: &[MockEvent], parent: NodeHandle) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            MockEvent::CreateText { id, content } if parent_of(events, *id) == Some(parent) => {
                Some(content.clone())
            }
            _ => None,
        })
        .collect()
}

fn only_element_named(events: &[MockEvent], name: &str) -> NodeHandle {
    match elements_named(events, name).as_slice() {
        [only] => *only,
        found => panic!("must create exactly one <{name}> element, found {found:?}"),
    }
}

#[test]
fn base_keeps_head_open_for_the_following_title() {
    let events = events_of("<head><base href=\"/\"><title>x</title></head>");
    let head = only_element_named(&events, "head");

    assert_eq!(
        parent_of(&events, only_element_named(&events, "base")),
        Some(head)
    );
    assert_eq!(
        parent_of(&events, only_element_named(&events, "title")),
        Some(head),
        "<base> must not end <head> before <title>"
    );
}

#[test]
fn template_stays_in_head() {
    let events = events_of("<head><template></template><title>x</title></head>");
    let head = only_element_named(&events, "head");

    assert_eq!(
        parent_of(&events, only_element_named(&events, "template")),
        Some(head)
    );
    assert_eq!(
        parent_of(&events, only_element_named(&events, "title")),
        Some(head)
    );
}

#[test]
fn body_content_inside_a_head_noscript_ends_head() {
    let events = events_of("<head><noscript><div>x</div></noscript></head>");
    let body = only_element_named(&events, "body");

    assert_eq!(
        parent_of(&events, only_element_named(&events, "div")),
        Some(body),
        "WHATWG in-head-noscript: a <div> pops <noscript> and <head>"
    );
}

#[test]
fn a_noscript_inside_a_head_template_does_not_end_head() {
    let events = events_of(
        "<head><template><noscript><div>x</div></noscript></template><title>t</title></head>",
    );
    let head = only_element_named(&events, "head");

    assert_eq!(
        parent_of(&events, only_element_named(&events, "div")),
        Some(only_element_named(&events, "noscript")),
    );
    assert_eq!(
        parent_of(&events, only_element_named(&events, "title")),
        Some(head)
    );
}

#[test]
fn body_content_inside_nested_head_noscripts_ends_head() {
    let events = events_of("<head><noscript><noscript><p>hi");

    assert_eq!(
        parent_of(&events, only_element_named(&events, "p")),
        Some(only_element_named(&events, "body")),
    );
}

#[test]
fn content_after_html_closed_inside_head_goes_to_body() {
    let events = events_of("<head></html><p>x");

    assert_eq!(
        parent_of(&events, only_element_named(&events, "p")),
        Some(only_element_named(&events, "body")),
    );
}

#[test]
fn a_template_after_html_closed_inside_head_goes_to_body() {
    let events = events_of("<head></html><template><p>x");

    assert_eq!(
        parent_of(&events, only_element_named(&events, "template")),
        Some(only_element_named(&events, "body")),
    );
}

#[test]
fn a_body_tag_inside_a_head_template_is_ignored() {
    let events = events_of("<head><template><body><p>x");
    let template = only_element_named(&events, "template");

    assert!(
        elements_named(&events, "body").is_empty(),
        "no body may be created"
    );
    assert_eq!(
        parent_of(&events, only_element_named(&events, "p")),
        Some(template)
    );
}

#[test]
fn a_head_end_tag_inside_a_head_template_is_ignored() {
    let events = events_of("<head><template></head><p>x</template><title>t</title>");
    let head = only_element_named(&events, "head");

    assert_eq!(
        parent_of(&events, only_element_named(&events, "p")),
        Some(only_element_named(&events, "template"))
    );
    assert_eq!(
        parent_of(&events, only_element_named(&events, "title")),
        Some(head)
    );
}

fn texts_in(source: &str, parent: &str) -> Vec<String> {
    let events = events_of(source);
    text_children_of(&events, only_element_named(&events, parent))
}

fn parent_name_of<'events>(events: &'events [MockEvent], child: &str) -> &'events str {
    let parent = parent_of(events, only_element_named(events, child));
    events
        .iter()
        .find_map(|event| match event {
            MockEvent::CreateElement { id, tag, .. } if Some(*id) == parent => Some(tag.as_str()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("<{child}> has no element parent"))
}

#[test]
fn text_after_head_content_ends_the_head() {
    let source = "<head><title>t</title>Hello<p>x";

    assert_eq!(texts_in(source, "body"), ["Hello"]);
    assert!(texts_in(source, "head").is_empty());
}

#[test]
fn leading_whitespace_stays_in_head_and_the_rest_goes_to_body() {
    let source = "<head><meta charset=utf-8> \t\r\n\x0cHello <b>x</b>";

    assert_eq!(texts_in(source, "head"), [" \t\r\n\x0c"]);
    assert_eq!(texts_in(source, "body"), ["Hello "]);
}

#[test]
fn text_in_a_head_noscript_ends_the_head() {
    let source = "<head><noscript> Hello";

    assert_eq!(texts_in(source, "noscript"), [" "]);
    assert_eq!(texts_in(source, "body"), ["Hello"]);
}

#[test]
fn a_non_breaking_space_before_the_body_is_kept() {
    for source in [
        "&nbsp;",
        "<html>&nbsp;",
        "<head></head>&nbsp;",
        "<head>&nbsp;",
    ] {
        assert_eq!(texts_in(source, "body"), ["\u{a0}"], "{source}");
    }
}

#[test]
fn leading_whitespace_before_the_body_is_dropped() {
    assert_eq!(texts_in("  Hello", "body"), ["Hello"]);
    assert_eq!(texts_in("<head></head> \n Hello", "body"), ["Hello"]);
}

#[test]
fn text_of_head_elements_stays_inside_them() {
    for name in ["title", "style", "script", "template"] {
        let source = format!("<head><{name}>Hello</{name}>");
        let events = events_of(&source);

        assert_eq!(texts_in(&source, name), ["Hello"], "{name}");
        assert!(elements_named(&events, "body").is_empty(), "{name}");
    }
}

#[test]
fn a_button_or_template_shields_the_open_paragraph() {
    for boundary in ["button", "template", "object", "marquee"] {
        let events = events_of(&format!("<p><{boundary}><div>x"));

        assert_eq!(parent_name_of(&events, boundary), "p");
        assert_eq!(parent_name_of(&events, "div"), boundary);
    }
}

#[test]
fn a_paragraph_end_tag_does_not_close_a_button() {
    let events = events_of("<p><button></p>x");
    let button = only_element_named(&events, "button");
    let inserted = elements_named(&events, "p")[1];

    assert_eq!(parent_of(&events, inserted), Some(button));
    assert_eq!(text_children_of(&events, button), ["x"]);
}

#[test]
fn a_lone_paragraph_end_tag_in_body_inserts_an_empty_paragraph() {
    let events = events_of("<div></p></div>");

    assert_eq!(parent_name_of(&events, "p"), "div");
}

#[test]
fn a_paragraph_end_tag_before_the_body_is_ignored() {
    for source in [
        "</p>",
        "<head></p>",
        "<head><noscript></p>",
        "<head></head></p>",
    ] {
        assert!(
            elements_named(&events_of(source), "p").is_empty(),
            "{source}"
        );
    }
}

#[test]
fn every_added_start_tag_closes_an_open_paragraph() {
    for name in ["li", "summary", "center", "dir", "listing", "search", "xmp"] {
        let events = events_of(&format!("<p>a<{name}>b"));

        assert_eq!(parent_name_of(&events, name), "body", "{name}");
    }
}

#[test]
fn foreign_content_breaks_out_on_the_spec_tags_only() {
    for (source, name) in [
        ("<svg><listing>", "listing"),
        ("<svg><menu>", "menu"),
        ("<svg><font color=red>", "font"),
    ] {
        assert_eq!(parent_name_of(&events_of(source), name), "body", "{source}");
    }
    for name in ["main", "font"] {
        let events = events_of(&format!("<svg><{name}>"));
        assert_eq!(parent_name_of(&events, name), "svg", "{name}");
    }
}

#[test]
fn a_head_tag_after_the_body_started_is_ignored() {
    let events = events_of("<p>x<head>Hello");

    assert!(elements_named(&events, "head").is_empty());
    assert_eq!(texts_in("<p>x<head>Hello", "p"), ["x", "Hello"]);
}

#[test]
fn a_rule_between_options_keeps_the_rest_of_the_paragraph_and_the_page() {
    let source = "<p><select><option>S<hr><option>L</select> Colour: <b>red</b></p><p>Next</p>";
    let events = events_of(source);
    let paragraphs = elements_named(&events, "p");

    assert_eq!(
        parent_of(&events, only_element_named(&events, "b")),
        Some(paragraphs[0])
    );
    assert_eq!(
        parent_of(&events, paragraphs[1]),
        parent_of(&events, paragraphs[0])
    );
}

#[test]
fn a_font_with_a_presentational_attribute_breaks_out_of_foreign_content() {
    for attribute in ["color", "face", "size"] {
        let events = events_of(&format!("<svg><font {attribute}=1>"));

        assert_eq!(parent_name_of(&events, "font"), "body", "{attribute}");
    }
}

#[test]
fn a_paragraph_end_tag_directly_in_a_new_template_is_ignored() {
    for source in [
        "<template></p></template>",
        "<head><template></p></template>",
        "<body><template></p></template>",
        "<template><meta></p></template>",
        "<template>text</p></template>",
        "<template><div><template></p></template></div></template>",
    ] {
        assert!(
            elements_named(&events_of(source), "p").is_empty(),
            "{source}"
        );
    }
}

#[test]
fn a_paragraph_end_tag_in_a_template_in_body_mode_inserts_a_paragraph() {
    for source in [
        "<template><div></div></p></template>",
        "<template><br></p></template>",
        "<template><noscript></noscript></p></template>",
        "<head><template><div></p></template>",
    ] {
        assert_eq!(elements_named(&events_of(source), "p").len(), 1, "{source}");
    }
}

#[test]
fn a_paragraph_end_tag_with_no_open_paragraph_is_reported() {
    for source in ["<div></p>", "<template></p>", "</p>"] {
        let reported = events_of(source).iter().any(|event| {
            matches!(
                event,
                MockEvent::ParseError {
                    code: ParseErrorCode::StrayEndTag,
                    ..
                }
            )
        });

        assert!(reported, "{source}");
    }
}

#[test]
fn a_select_start_tag_inside_a_select_only_closes_it() {
    let source = "<p><select><option>A<select> after</p>";
    let events = events_of(source);

    assert_eq!(elements_named(&events, "select").len(), 1);
    assert_eq!(texts_in(source, "p"), [" after"]);
}

#[test]
fn an_input_start_tag_closes_an_open_select_and_is_inserted() {
    let events = events_of("<div><select><option>A<input>");

    assert_eq!(parent_name_of(&events, "input"), "div");
}

#[test]
fn a_select_behind_a_scope_boundary_stays_open() {
    let events = events_of("<select><template><input></template></select>");

    assert_eq!(parent_name_of(&events, "input"), "template");
}
