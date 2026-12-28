//! Lays a body out with `BlockLayout::monospace` — every glyph advances 9.6px
//! at the 16px initial size — and reads it back line by line.

#![allow(dead_code, clippy::unwrap_used, clippy::arithmetic_side_effects)]

use css::{
    BlockLayout, CascadeResolver, DomSnapshot, LayoutBox, LayoutBoxTree, LayoutEngine, UaCascade,
    ViewportConstraints, collect_style_sheets, snapshot,
};
use graphics::Au;

/// `0.6 * 16px`, in `Au` raw units.
pub const ADVANCE: i32 = 614;
/// `1.2 * 16px`, in `Au` raw units.
pub const LINE: i32 = 1228;

pub const fn px(pixels: i32) -> i32 {
    pixels.saturating_mul(64)
}

pub struct Laid {
    pub dom: DomSnapshot,
    pub boxes: LayoutBoxTree,
}

impl Laid {
    pub fn new(body: &str) -> Self {
        let markup = format!("<style>body {{ margin: 0 }}</style><body>{body}</body>");
        let tree = dom::parse(&markup).unwrap().into_tree();
        let dom = snapshot(&tree, tree.document());
        let styled = UaCascade::new()
            .resolve(&dom, &collect_style_sheets(&dom))
            .unwrap();
        let viewport = ViewportConstraints::new(
            Au::from_whole_px(800).unwrap(),
            Au::from_whole_px(600).unwrap(),
        );
        let boxes = BlockLayout::monospace().layout(&styled, &viewport).unwrap();
        Self { dom, boxes }
    }

    /// Every line fragment of every text node.
    pub fn fragments(&self) -> Vec<&LayoutBox> {
        self.boxes
            .boxes_in_document_order()
            .filter(|found| found.text().is_some())
            .collect()
    }

    /// The text of each line, top to bottom, the fragments of one line joined
    /// left to right.
    pub fn lines(&self) -> Vec<String> {
        let mut fragments = self.fragments();
        fragments.sort_by_key(|found| {
            let origin = found.content().origin();
            (origin.vertical().raw(), origin.horizontal().raw())
        });
        let mut lines: Vec<(i32, String)> = Vec::new();
        for found in fragments {
            let top = found.content().min_y().raw();
            let text = found.text().unwrap().as_str();
            match lines.last_mut() {
                Some((last, line)) if *last == top => line.push_str(text),
                _ => lines.push((top, text.to_string())),
            }
        }
        lines.into_iter().map(|(_, line)| line).collect()
    }

    /// The first box of the element with `id`.
    pub fn first_box(&self, id: &str) -> &LayoutBox {
        let node = self
            .dom
            .nodes_in_document_order()
            .find(|&node| self.dom.node(node).and_then(|n| n.attribute("id")) == Some(id))
            .unwrap();
        self.boxes
            .boxes_in_document_order()
            .find(|found| found.node() == node)
            .unwrap()
    }

    /// The width of the box of the element with `id`, in `Au` raw units.
    pub fn width_of(&self, id: &str) -> i32 {
        let node = self
            .dom
            .nodes_in_document_order()
            .find(|&node| self.dom.node(node).and_then(|n| n.attribute("id")) == Some(id))
            .unwrap();
        self.boxes
            .boxes_in_document_order()
            .find(|found| found.node() == node)
            .unwrap()
            .content()
            .size()
            .width()
            .raw()
    }
}

/// The lines `text` wraps into in a `div` `width` wide, styled `style`.
pub fn wrapped(width: &str, style: &str, text: &str) -> Vec<String> {
    Laid::new(&format!("<div style='width:{width};{style}'>{text}</div>")).lines()
}
