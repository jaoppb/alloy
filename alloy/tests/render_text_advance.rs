//! The declarations of issue #56 that used to render byte-identical to their
//! control.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use alloy::run_render;

fn png(declaration: &str) -> Vec<u8> {
    let page =
        format!("<div style='{declaration}'>Hello world text here</div><div>second block</div>");
    run_render(&page, 400, 200).expect("renders")
}

#[test]
fn line_height_letter_spacing_and_word_spacing_change_the_picture() {
    let control = png("");
    for declaration in [
        "line-height:60px",
        "letter-spacing:10px",
        "word-spacing:40px",
    ] {
        assert!(png(declaration) != control, "{declaration}");
    }
}

#[test]
fn break_all_and_uppercase_change_the_picture() {
    let broken = png("width:40px;word-break:break-all");
    assert!(broken != png("width:40px"), "break-all");
    // The test face draws every letter alike, so only a case mapping that
    // changes how many there are shows.
    let straße = |declaration: &str| {
        let page = format!("<div style='{declaration}'>straße</div>");
        run_render(&page, 400, 200).expect("renders")
    };
    assert!(
        straße("text-transform:uppercase") != straße(""),
        "uppercase"
    );
}
