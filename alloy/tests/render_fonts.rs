//! Sizes and faces through the whole pipeline (#57).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stderr)]

use std::sync::Arc;

use alloy::{RenderOptions, default_runtime_font_provider, render_html_with_font_provider};
use graphics::{FontProvider, FontRequest, GenericFamily, SyntheticFontProvider, decode_png};

fn page(style: &str) -> String {
    format!("<!doctype html><body><div style='{style}'>Hello wiii</div></body>")
}

#[test]
fn a_larger_font_size_draws_more_ink() {
    let fonts = Arc::new(SyntheticFontProvider::new());
    let options = RenderOptions::new(600, 100);
    let ink = |style: &str| {
        let png = render_html_with_font_provider(&page(style), &options, &fonts).unwrap();
        let frame = decode_png(&png).unwrap();
        frame
            .as_rgba8()
            .iter()
            .filter(|&&byte| byte != u8::MAX)
            .count()
    };

    assert!(ink("font-size:40px") > ink("font-size:16px") * 4);
}

#[test]
fn monospace_and_serif_render_differently_where_both_are_installed() {
    let fonts = default_runtime_font_provider();
    let face = |generic| fonts.face(&FontRequest::generic(generic)).unwrap();
    if face(GenericFamily::Monospace) == face(GenericFamily::Serif) {
        eprintln!("SKIPPED: this machine has no distinct monospace and serif faces");
        return;
    }
    let options = RenderOptions::new(200, 60);
    let render = |family: &str| {
        let style = format!("font-family:{family}");
        render_html_with_font_provider(&page(&style), &options, &fonts).unwrap()
    };

    assert_ne!(render("monospace"), render("serif"));
}
