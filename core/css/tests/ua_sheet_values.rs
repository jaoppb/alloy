//! The values the embedded UA sheet gives HTML elements (WHATWG HTML §15.3,
//! issue #133 of #81): the computed style a page gets with no author CSS at
//! all, through the whole chain `dom::parse → snapshot → collect_style_sheets
//! → UaCascade::resolve`. Painting the phrasing values is #57's; this file
//! pins the cascade. The `display` of every element is pinned by the unit
//! tests of `src/infrastructure/ua_sheet.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use css::domain::computed::inline_style::{TextAlign, WhiteSpace};
use css::domain::computed::text_advance::{
    FontStyle, FontWeight, LetterSpacing, LineHeight, TextDecoration, TextDecorationStyle,
    TextTransform, WordSpacing,
};
use css::domain::computed::visual::BorderStyle;
use css::domain::computed::{AlignContent, BorderColor};
use css::{
    CascadeResolver, ComputedStyle, CssColor, Display, FontFamily, GenericFamily, Length,
    LengthEdges, Overflow, Sizing, UaCascade, Visibility, collect_style_sheets, snapshot,
};

/// The computed style of the element carrying `id="target"` in `body`.
fn style_of(body: &str) -> ComputedStyle {
    let markup = format!("<!doctype html><html><body>{body}</body></html>");
    let tree = dom::parse(&markup).expect("the fixture parses").into_tree();
    let dom = snapshot(&tree, tree.document());
    let sheets = collect_style_sheets(&dom).expect("the fixture has no unreadable CSS");
    let styled = UaCascade::new()
        .resolve(&dom, &sheets)
        .expect("the cascade resolves");
    let target = dom
        .nodes_in_document_order()
        .find(|id| dom.node(*id).and_then(|node| node.attribute("id")) == Some("target"))
        .expect("the fixture has a #target");
    styled
        .node(target)
        .expect("#target is styled")
        .style()
        .clone()
}

fn decoration_of(body: &str) -> TextDecoration {
    style_of(body).text_advance().text_decoration()
}

#[test]
fn emphasis_elements_are_italic() {
    for tag in ["em", "i", "cite", "dfn", "var", "address"] {
        let style = style_of(&format!("<{tag} id=target>x</{tag}>"));
        assert_eq!(
            style.text_advance().font_style(),
            FontStyle::Italic,
            "<{tag}>"
        );
    }
}

#[test]
fn strong_importance_is_one_step_bolder_than_its_parent() {
    for tag in ["strong", "b"] {
        let style = style_of(&format!("<{tag} id=target>x</{tag}>"));
        assert_eq!(
            style.text_advance().font_weight(),
            FontWeight::BOLD,
            "<{tag}>"
        );
    }
    let nested = style_of("<strong><strong id=target>x</strong></strong>");
    assert_eq!(
        nested.text_advance().font_weight(),
        FontWeight::BLACK,
        "`bolder` is relative to the parent's weight (CSS Fonts 4 §2.2)"
    );
}

#[test]
fn code_like_elements_are_monospace() {
    for tag in ["code", "kbd", "samp", "tt", "pre", "listing", "xmp"] {
        let style = style_of(&format!("<{tag} id=target>x</{tag}>"));
        assert_eq!(
            style.font_family().primary(),
            Some(FontFamily::Generic(GenericFamily::Monospace)),
            "<{tag}>"
        );
    }
}

#[test]
fn a_link_is_blue_and_underlined() {
    let style = style_of("<a id=target href=x>x</a>");
    assert_eq!(style.color(), CssColor::rgb(0x00, 0x00, 0xEE));
    assert!(
        style
            .text_advance()
            .text_decoration()
            .line()
            .has_underline()
    );
}

#[test]
fn an_anchor_without_href_is_not_a_link() {
    let style = style_of("<a id=target name=x>x</a>");
    assert_eq!(style.color(), CssColor::BLACK, "`:link` needs an `href`");
    assert!(style.text_advance().text_decoration().line().is_none());
}

#[test]
fn edits_and_underlines_carry_their_line() {
    for tag in ["u", "ins"] {
        let line = decoration_of(&format!("<{tag} id=target>x</{tag}>")).line();
        assert!(line.has_underline(), "<{tag}>");
    }
    for tag in ["del", "s", "strike"] {
        let line = decoration_of(&format!("<{tag} id=target>x</{tag}>")).line();
        assert!(line.has_line_through(), "<{tag}>");
    }
}

#[test]
fn mark_is_black_on_yellow() {
    let style = style_of("<mark id=target>x</mark>");
    assert_eq!(style.background_color(), CssColor::rgb(0xFF, 0xFF, 0x00));
    assert_eq!(style.color(), CssColor::BLACK);
}

#[test]
fn an_author_rule_still_beats_the_ua_phrasing_rules() {
    let style = style_of("<style>em { font-style: normal }</style><em id=target>x</em>");
    assert_eq!(style.text_advance().font_style(), FontStyle::Normal);
}

#[test]
fn nobr_does_not_wrap() {
    let style = style_of("<nobr id=target>x</nobr>");
    assert_eq!(style.white_space(), WhiteSpace::NoWrap);
}

#[test]
fn a_list_nested_in_a_list_has_no_block_margins() {
    let outer = style_of("<ul id=target><li>x</li></ul>");
    assert_eq!(
        outer.margin().top(),
        Sizing::Fixed(Length::Em(1.0)),
        "a top-level list keeps its 1em"
    );
    for (outer_tag, inner_tag) in [("ul", "ol"), ("ol", "ul"), ("dl", "menu"), ("ul", "dl")] {
        let nested = style_of(&format!(
            "<{outer_tag}><li><{inner_tag} id=target></{inner_tag}></li></{outer_tag}>"
        ));
        assert_eq!(
            nested.margin().top(),
            Sizing::Fixed(Length::Pixels(0.0)),
            "{outer_tag} {inner_tag}"
        );
        assert_eq!(
            nested.margin().bottom(),
            Sizing::Fixed(Length::Pixels(0.0)),
            "{outer_tag} {inner_tag}"
        );
    }
}

#[test]
fn table_cells_and_captions_carry_the_spec_values() {
    let table = |cell: &str| style_of(&format!("<table>{cell}</table>"));
    let caption = table("<caption id=target>x</caption>");
    assert_eq!(caption.text_align(), TextAlign::Center);

    let header = table("<tr><th id=target>x</th></tr>");
    assert_eq!(header.text_advance().font_weight(), FontWeight::BOLD);
    assert_eq!(header.padding(), LengthEdges::uniform(Length::Pixels(1.0)));

    let data = table("<tr><td id=target>x</td></tr>");
    assert_eq!(data.padding(), LengthEdges::uniform(Length::Pixels(1.0)));
}

#[test]
fn a_word_break_opportunity_inside_nobr_wraps_again() {
    let style = style_of("<nobr>a<wbr id=target>b</nobr>");
    assert_eq!(style.white_space(), WhiteSpace::Normal);
}

#[test]
fn a_form_control_does_not_inherit_its_parents_alignment() {
    for tag in ["input", "select", "textarea"] {
        let style = style_of(&format!(
            "<div style='text-align:center'><{tag} id=target></div>"
        ));
        assert_eq!(style.text_align(), TextAlign::Left, "<{tag}>");
    }
}

#[test]
fn a_form_control_resets_the_text_settings_it_would_inherit() {
    let parent = "letter-spacing:3px;word-spacing:4px;line-height:30px;text-transform:uppercase";
    for tag in ["input", "button", "textarea"] {
        let style = style_of(&format!("<div style='{parent}'><{tag} id=target></div>"));
        let text = style.text_advance();
        assert_eq!(text.letter_spacing(), LetterSpacing::Normal, "<{tag}>");
        assert_eq!(text.word_spacing(), WordSpacing::Normal, "<{tag}>");
        assert_eq!(text.line_height(), LineHeight::Normal, "<{tag}>");
        assert_eq!(text.text_transform(), TextTransform::None, "<{tag}>");
    }
    let select = style_of(&format!(
        "<div style='{parent}'><select id=target></select></div>"
    ));
    let text = select.text_advance();
    assert_eq!(
        text.text_transform(),
        TextTransform::None,
        "§15.3.10 resets it for <select> too"
    );
    assert_ne!(
        text.line_height(),
        LineHeight::Normal,
        "but not the spacing and line height"
    );
}

#[test]
fn table_parts_take_their_border_colour_from_the_table() {
    let table =
        "<table style='border-color:#ff0000'><tbody id=target><tr><td>x</td></tr></tbody></table>";
    let style = style_of(table);
    let red = CssColor::rgb(0xFF, 0x00, 0x00);
    assert_eq!(
        style.visual().border_colors().top(),
        BorderColor::Color(red)
    );
}

#[test]
fn a_form_directly_inside_a_table_part_generates_no_box() {
    let style = style_of(
        "<style>form { display: block }</style><table><tr><form id=target></form><td>x</td></tr></table>",
    );
    assert_eq!(style.display(), Display::None);
}

#[test]
fn a_hidden_input_stays_hidden_against_an_author_display() {
    let style = style_of("<style>input { display: block }</style><input id=target type=hidden>");
    assert_eq!(style.display(), Display::None);
}

#[test]
fn subscripts_and_superscripts_have_a_normal_line_height() {
    for tag in ["sub", "sup"] {
        let style = style_of(&format!(
            "<p style='line-height:40px'><{tag} id=target>2</{tag}></p>"
        ));
        assert_eq!(
            style.text_advance().line_height(),
            LineHeight::Normal,
            "<{tag}>"
        );
    }
}

#[test]
fn a_div_align_hint_sets_its_text_alignment() {
    for (hint, expected) in [
        ("left", TextAlign::Left),
        ("right", TextAlign::Right),
        ("center", TextAlign::Center),
        ("middle", TextAlign::Center),
        ("justify", TextAlign::Justify),
    ] {
        let style = style_of(&format!(
            "<div style='text-align:right'><div id=target align={hint}>x</div></div>"
        ));
        assert_eq!(style.text_align(), expected, "align={hint}");
    }
}

#[test]
fn a_definition_term_is_not_bold() {
    let style = style_of("<dl><dt id=target>term</dt><dd>x</dd></dl>");
    assert_eq!(
        style.text_advance().font_weight(),
        FontWeight::NORMAL,
        "§15.3.7 gives `dt` only `display: block`"
    );
}

#[test]
fn an_abbreviation_with_a_title_has_a_dotted_underline() {
    for tag in ["abbr", "acronym"] {
        let decoration = decoration_of(&format!("<{tag} id=target title=t>x</{tag}>"));
        assert!(decoration.line().has_underline(), "<{tag} title>");
        assert_eq!(
            decoration.style(),
            TextDecorationStyle::Dotted,
            "<{tag} title>"
        );
        let bare = decoration_of(&format!("<{tag} id=target>x</{tag}>"));
        assert!(
            bare.line().is_none(),
            "<{tag}> without a title is not decorated"
        );
    }
}

#[test]
fn a_nowrap_cell_does_not_wrap() {
    for cell in ["td", "th"] {
        let style = style_of(&format!(
            "<table><tr><{cell} id=target nowrap>x</{cell}></tr></table>"
        ));
        assert_eq!(style.white_space(), WhiteSpace::NoWrap, "<{cell} nowrap>");
    }
}

/// The alignment the UA sheet gives `<tag align=hint>` under a parent
/// aligned the opposite way of the hint, so a missing rule shows.
fn aligned(tag: &str, hint: &str, wrap: impl Fn(&str) -> String) -> TextAlign {
    let parent = if hint == "right" { "left" } else { "right" };
    let element = format!("<{tag} id=target align={hint}>x</{tag}>");
    style_of(&format!(
        "<div style='text-align:{parent}'>{}</div>",
        wrap(&element)
    ))
    .text_align()
}

#[test]
fn paragraphs_and_headings_honour_the_align_hint() {
    for tag in ["p", "h1", "h2", "h3", "h4", "h5", "h6"] {
        for (hint, expected) in [
            ("left", TextAlign::Left),
            ("right", TextAlign::Right),
            ("center", TextAlign::Center),
            ("justify", TextAlign::Justify),
        ] {
            assert_eq!(
                aligned(tag, hint, str::to_owned),
                expected,
                "<{tag} align={hint}>"
            );
        }
        assert_eq!(
            aligned(tag, "middle", str::to_owned),
            TextAlign::Right,
            "`middle` centres a div only (§15.3.3): <{tag}> keeps the inherited alignment"
        );
    }
}

/// `element` where tree construction keeps a `<tag>`: a cell inside a row,
/// any other table part directly inside a table.
fn wrap_in_table(tag: &str, element: &str) -> String {
    match tag {
        "td" | "th" => format!("<table><tr>{element}</tr></table>"),
        _ => format!("<table>{element}</table>"),
    }
}

#[test]
fn table_parts_honour_the_align_hint() {
    for tag in ["thead", "tbody", "tfoot", "tr", "td", "th"] {
        for (hint, expected) in [
            ("left", TextAlign::Left),
            ("right", TextAlign::Right),
            ("center", TextAlign::Center),
            ("middle", TextAlign::Center),
            ("absmiddle", TextAlign::Center),
            ("justify", TextAlign::Justify),
        ] {
            assert_eq!(
                aligned(tag, hint, |element| wrap_in_table(tag, element)),
                expected,
                "<{tag} align={hint}>"
            );
        }
    }
    let inherited =
        style_of("<table><tr align=right><td id=target>x</td></tr></table>").text_align();
    assert_eq!(
        inherited,
        TextAlign::Right,
        "a cell inherits its row's alignment"
    );
}

#[test]
fn a_table_frame_or_rules_sets_the_tables_own_border_style_and_colour() {
    let style = style_of("<table id=target frame=above><tr><td>x</td></tr></table>");
    let sides = style.visual().border_styles();
    assert_eq!(sides.top(), BorderStyle::Outset);
    assert_eq!(sides.right(), BorderStyle::Hidden);
    assert_eq!(sides.bottom(), BorderStyle::Hidden);
    assert_eq!(sides.left(), BorderStyle::Hidden);
    let black = BorderColor::Color(CssColor::BLACK);
    assert_eq!(style.visual().border_colors().top(), black);

    let ruled = style_of("<table id=target rules=all><tr><td>x</td></tr></table>");
    assert_eq!(ruled.visual().border_styles().top(), BorderStyle::Hidden);
    assert_eq!(ruled.visual().border_colors().top(), black);
    let both = style_of("<table id=target rules=all frame=box><tr><td>x</td></tr></table>");
    assert_eq!(
        both.visual().border_styles().top(),
        BorderStyle::Outset,
        "frame wins over rules"
    );
}

#[test]
fn a_button_centres_its_label_block_wise() {
    for markup in [
        "<button id=target>x</button>",
        "<input id=target type=submit>",
        "<input id=target type=reset>",
        "<input id=target type=button>",
        "<input id=target type=color>",
    ] {
        assert_eq!(
            style_of(markup).flex().align_content(),
            AlignContent::Center,
            "{markup}"
        );
    }
    let text = style_of("<input id=target type=text>");
    assert_ne!(
        text.flex().align_content(),
        AlignContent::Center,
        "a text input is not a button"
    );
}

#[test]
fn a_hidden_table_part_collapses_once_an_author_displays_it() {
    let style =
        style_of("<table><tr id=target hidden style='display:block'><td>x</td></tr></table>");
    assert_eq!(style.visibility(), Visibility::Collapse);
}

#[test]
fn a_hidden_embed_is_a_zero_size_inline_box() {
    let style = style_of("<embed id=target hidden>");
    assert_eq!(style.display(), Display::Inline);
    assert_eq!(style.width(), Sizing::Fixed(Length::Pixels(0.0)));
    assert_eq!(style.height(), Sizing::Fixed(Length::Pixels(0.0)));
}

#[test]
fn hr_is_a_gray_inset_rule_with_half_an_em_above_and_below() {
    let style = style_of("<hr id=target>");

    assert_eq!(style.color(), CssColor::rgb(0x80, 0x80, 0x80));
    assert_eq!(style.border(), LengthEdges::uniform(Length::Pixels(1.0)));
    let styles = style.visual().border_styles();
    for side in [styles.top(), styles.right(), styles.bottom(), styles.left()] {
        assert_eq!(side, BorderStyle::Inset);
    }
    let margin = style.margin();
    assert_eq!(
        (margin.top(), margin.bottom()),
        (
            Sizing::Fixed(Length::Em(0.5)),
            Sizing::Fixed(Length::Em(0.5))
        ),
        "margin-block: 0.5em"
    );
    assert_eq!(
        (margin.left(), margin.right()),
        (Sizing::Auto, Sizing::Auto),
        "margin-inline: auto"
    );
    let overflow = style.overflow();
    assert_eq!(
        (overflow.x(), overflow.y()),
        (Overflow::Hidden, Overflow::Hidden)
    );
}

#[test]
fn a_colored_or_unshaded_hr_has_a_solid_border() {
    for attribute in ["color=red", "noshade"] {
        let styles = style_of(&format!("<hr id=target {attribute}>"))
            .visual()
            .border_styles();
        for side in [styles.top(), styles.right(), styles.bottom(), styles.left()] {
            assert_eq!(side, BorderStyle::Solid, "<hr {attribute}>");
        }
    }
}
