//! The `font` shorthand and the `font-size` keywords, across a whole
//! resolution (CSS Fonts 4 §2.5, §2.7; issue #67).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use css::domain::computed::text_advance::{FontStyle, FontWeight, LineHeight};
use css::{
    CascadeResolver, ComputedStyle, FontFamily, FontFamilyList, GenericFamily, Length, SystemFont,
    SystemFontStyle, SystemFonts, UaCascade, collect_style_sheets, snapshot,
};
use graphics::Au;

/// The style of the `<p>` of
/// `<div style="{outer}"><p style="{inner}">Hi</p></div>` under `cascade`.
fn paragraph_under(cascade: &UaCascade, outer: &str, inner: &str) -> ComputedStyle {
    let markup = format!(
        "<!doctype html><html><body><div style=\"{outer}\"><p style=\"{inner}\">Hi</p></div>\
         </body></html>"
    );
    let tree = dom::parse(&markup).unwrap().into_tree();
    let dom = snapshot(&tree, tree.document());
    let styled = cascade.resolve(&dom, &collect_style_sheets(&dom)).unwrap();
    let paragraph = dom
        .nodes_in_document_order()
        .find(|id| {
            dom.node(*id)
                .is_some_and(|node| node.tag_str() == Some("p"))
        })
        .unwrap();
    styled.node(paragraph).unwrap().style().clone()
}

fn paragraph(outer: &str, inner: &str) -> ComputedStyle {
    paragraph_under(&UaCascade::new(), outer, inner)
}

fn families(style: &ComputedStyle) -> String {
    style.font_family().to_string()
}

const BOLD_PARENT: &str = "font: italic bold 40px/2 monospace";

#[test]
fn the_shorthand_computes_what_the_five_longhands_compute() {
    let shorthand = paragraph("", "font: italic 700 20px/30px serif");
    let longhands = paragraph(
        "",
        "font-style: italic; font-weight: 700; font-size: 20px; line-height: 30px; \
         font-family: serif",
    );

    assert_eq!(shorthand, longhands);
}

#[test]
fn what_the_shorthand_omits_is_reset() {
    let style = paragraph(BOLD_PARENT, "font-weight: bold; font: 20px sans-serif");

    assert_eq!(style.text_advance().font_weight(), FontWeight::NORMAL);
    assert_eq!(style.text_advance().font_style(), FontStyle::Normal);
    assert_eq!(style.text_advance().line_height(), LineHeight::Normal);
    assert_eq!(style.font_size(), Length::Pixels(20.0));
}

#[test]
fn a_later_longhand_wins_over_the_shorthand() {
    let style = paragraph("", "font: 20px serif; font-weight: bold");

    assert_eq!(style.text_advance().font_weight(), FontWeight::BOLD);
}

#[test]
fn relative_values_resolve_against_the_parent_and_the_new_size() {
    let style = paragraph("font: 300 20px serif", "font: bolder 2em/150% serif");

    assert_eq!(style.font_size(), Length::Pixels(40.0));
    assert_eq!(style.text_advance().font_weight(), FontWeight::NORMAL);
    assert_eq!(
        style.text_advance().line_height(),
        paragraph("", "font-size: 40px; line-height: 60px")
            .text_advance()
            .line_height()
    );
}

#[test]
fn the_prefix_takes_each_component_once_in_any_order() {
    let style = paragraph("", "font: condensed 600 small-caps oblique 12px A B, serif");

    assert_eq!(
        style.text_advance().font_weight(),
        FontWeight::new(600).unwrap()
    );
    assert_eq!(style.text_advance().font_style(), FontStyle::Oblique);
    assert_eq!(
        families(&style),
        families(&paragraph("", "font-family: A B, serif"))
    );
}

#[test]
fn normal_fills_any_slot_and_zero_is_a_size() {
    let normal = paragraph("", "font: normal normal normal normal 12px serif");
    let zero = paragraph("", "font: 0 serif");

    assert_eq!(normal.font_size(), Length::Pixels(12.0));
    assert_eq!(zero.font_size(), Length::Pixels(0.0));
}

#[test]
fn an_invalid_value_drops_the_whole_declaration() {
    let invalid = [
        "bold",
        "20px",
        "serif",
        "bold serif",
        "20px/ serif",
        "20px/-1 serif",
        "-20px serif",
        "italic italic 20px serif",
        "bold 700 20px serif",
        "normal normal normal normal normal 20px serif",
        "larger serif",
        "20px serif,",
        "20px inherit",
        "20px serif, initial",
        "20px 'a' b",
        "menu 20px serif",
        "oblique 10deg 20px serif",
    ];
    let before = paragraph("", "font: italic bold 40px/2 monospace");

    for value in invalid {
        let style = paragraph(
            "",
            &format!("font: italic bold 40px/2 monospace; font: {value}"),
        );
        assert_eq!(style, before, "`font: {value}` must be dropped");
    }
}

#[test]
fn a_substituted_value_is_parsed_as_a_whole() {
    let style = paragraph(
        "--lh: 3; --family: serif",
        "font: 20px/var(--lh) var(--family)",
    );

    assert_eq!(
        style,
        paragraph("--lh: 3; --family: serif", "font: 20px/3 serif")
    );
}

#[test]
fn an_invalid_substitution_unsets_every_longhand() {
    let inherited = paragraph(BOLD_PARENT, "");

    for value in ["20px/var(--missing) serif", "20px/var(--bad) serif"] {
        let style = paragraph(
            &format!("{BOLD_PARENT}; --bad: red"),
            &format!("font: 12px serif; font: {value}"),
        );
        assert_eq!(style.font_size(), inherited.font_size(), "{value}");
        assert_eq!(families(&style), families(&inherited), "{value}");
        assert_eq!(style.text_advance(), inherited.text_advance(), "{value}");
    }
}

#[test]
fn inherit_and_initial_reach_every_longhand() {
    let inherited = paragraph(BOLD_PARENT, "font: 12px serif; font: inherit");
    let initial = paragraph(BOLD_PARENT, "font: initial");

    assert_eq!(inherited, paragraph(BOLD_PARENT, ""));
    assert_eq!(initial.font_size(), Length::Pixels(16.0));
    assert_eq!(initial.font_family(), &FontFamilyList::empty());
    assert_eq!(initial.text_advance().font_weight(), FontWeight::NORMAL);
    assert_eq!(initial.text_advance().line_height(), LineHeight::Normal);
}

#[test]
fn the_size_keywords_work_in_both_properties() {
    let sizes = [
        ("xx-small", 9.0),
        ("x-small", 10.0),
        ("small", 13.0),
        ("medium", 16.0),
        ("large", 18.0),
        ("x-large", 24.0),
        ("XX-Large", 32.0),
        ("xxx-large", 48.0),
    ];

    for (keyword, pixels) in sizes {
        let longhand = paragraph("", &format!("font-size: {keyword}"));
        let shorthand = paragraph("", &format!("font: {keyword} serif"));
        assert_eq!(longhand.font_size(), Length::Pixels(pixels), "{keyword}");
        assert_eq!(shorthand.font_size(), Length::Pixels(pixels), "{keyword}");
    }
}

#[test]
fn a_system_keyword_takes_the_default_sans_serif() {
    for keyword in [
        "caption",
        "icon",
        "menu",
        "message-box",
        "small-caption",
        "Status-Bar",
    ] {
        let style = paragraph(BOLD_PARENT, &format!("font: {keyword}"));
        assert_eq!(style, paragraph("", "font: 16px sans-serif"), "{keyword}");
    }
}

/// A host whose menu font differs from its other fonts.
#[derive(Debug)]
struct FakeSystemFonts;

impl SystemFonts for FakeSystemFonts {
    fn system_font(&self, font: SystemFont) -> SystemFontStyle {
        let generic = match font {
            SystemFont::Menu => GenericFamily::Monospace,
            _ => GenericFamily::Serif,
        };
        let family = FontFamilyList::from_families([FontFamily::Generic(generic)]);
        SystemFontStyle::new(family, Au::from_whole_px(11).unwrap())
            .with_weight(FontWeight::BOLD)
            .with_style(FontStyle::Italic)
    }
}

#[test]
fn a_system_keyword_takes_what_the_port_answers_for_it() {
    let cascade = UaCascade::new().with_system_fonts(Arc::new(FakeSystemFonts));

    let menu = paragraph_under(&cascade, "", "font: menu");

    assert_eq!(menu, paragraph("", "font: italic bold 11px monospace"));
}
