//! What a flex container's children become before they are items (CSS Flexbox
//! L1 §4): each box-generating child is one, each contiguous run of text is one
//! anonymous item, and a run of nothing but white space is not rendered —
//! whatever its `white-space` says (issue #234). The items come out in
//! order-modified document order (§5.4), which layout, painting and hit
//! testing all follow (issue #66).

use crate::application::ports::TextMeasurer;
use crate::domain::computed::flex::FlexOrder;
use crate::domain::dom_snapshot::SnapshotId;
use crate::domain::error::CssError;
use crate::domain::styled_tree::StyledNode;
use crate::domain::text::TextRun;
use crate::infrastructure::layout::context::LayoutContext;

/// The content of one flex item.
pub enum FlexChild {
    Box(SnapshotId),
    Text(Vec<SnapshotId>),
}

/// `node`'s flex items, by `order` and then in document order. A child that generates no box — a
/// comment, a `display: none` element — neither splits a text run nor makes an
/// item.
pub fn flex_children<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node: &StyledNode,
) -> Result<Vec<FlexChild>, CssError> {
    let mut grouping = Grouping::default();
    for child in node.children().iter() {
        grouping.add(context.node(child)?);
    }
    Ok(grouping.finish())
}

/// The items so far, and the text run still open.
#[derive(Default)]
struct Grouping {
    children: Vec<(FlexOrder, FlexChild)>,
    run: Vec<SnapshotId>,
    run_is_rendered: bool,
}

impl Grouping {
    fn add(&mut self, child: &StyledNode) {
        if child.style().display().is_none() {
            return;
        }
        if !child.role().is_text() {
            self.close_run();
            let order = child.style().flex().order();
            self.children.push((order, FlexChild::Box(child.node())));
            return;
        }
        self.run_is_rendered |= child.text().is_some_and(is_rendered);
        self.run.push(child.node());
    }

    fn close_run(&mut self) {
        let run = core::mem::take(&mut self.run);
        if core::mem::take(&mut self.run_is_rendered) {
            // An anonymous item has the initial `order`.
            self.children.push((FlexOrder::ZERO, FlexChild::Text(run)));
        }
    }

    fn finish(mut self) -> Vec<FlexChild> {
        self.close_run();
        // A stable sort: equal `order` keeps document order.
        self.children.sort_by_key(|(order, _)| *order);
        self.children.into_iter().map(|(_, child)| child).collect()
    }
}

/// Whether `text` holds anything but document white space — space, tab and the
/// line breaks, never a non-breaking space (CSS Text L3 §4.1).
fn is_rendered(text: &TextRun) -> bool {
    !text
        .as_str()
        .chars()
        .all(|character| character.is_ascii_whitespace())
}
