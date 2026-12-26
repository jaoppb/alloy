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
