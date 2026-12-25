//! A whole document through parse, cascade and layout: hostile markup and CSS
//! may be refused with a typed error, never panic, hang or overflow (#167).

#![no_main]

use css::{
    BlockLayout, CascadeResolver, LayoutEngine, UaCascade, ViewportConstraints,
    collect_style_sheets, snapshot,
};
use graphics::Au;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(source) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(parsed) = dom::parse(source) else {
        return;
    };
    let tree = parsed.into_tree();
    let dom = snapshot(&tree, tree.document());
    let Ok(sheets) = collect_style_sheets(&dom) else {
        return;
    };
    let Ok(styled) = UaCascade::new().resolve(&dom, &sheets) else {
        return;
    };
    let (Some(width), Some(height)) = (Au::from_whole_px(800), Au::from_whole_px(600)) else {
        return;
    };
    let _ = BlockLayout::monospace().layout(&styled, &ViewportConstraints::new(width, height));
});
