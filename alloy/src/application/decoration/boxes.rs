//! Which boxes decorate a node's text. A decoration declared on a box is drawn
//! under, over and through the text of its in-flow descendants, with the
//! declaring box's position, thickness, style and colour; a descendant adds
//! lines and removes none (CSS Text Decoration L3 §2).

use std::rc::Rc;

use css::domain::computed::position::PositionType;
use css::domain::computed::text_advance::{TextDecorationLine, TextDecorationStyle};
use css::{
    ComputedText, Display, ElementFontSize, FontContext, StyledNode, StyledTree, font_request,
};
use graphics::{Au, Color, DisplayListBuilder, FaceMetrics, FontProvider, FontSize, GraphicsError};

use super::stroke::{LineSpan, PatternBudget, Stroke};

/// The most boxes whose lines are drawn over one fragment, the outermost ones:
/// each draws its own, so without a bound a page of nested boxes would draw
/// lines by the square of its depth.
const MOST_DECORATING_BOXES: usize = 32;

/// The line a decoration is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecorationKind {
    Underline,
    Overline,
    LineThrough,
}

/// What one decorating box draws.
#[derive(Debug)]
struct DecoratingBox {
    lines: TextDecorationLine,
    style: TextDecorationStyle,
    color: Color,
    /// Of the box's primary face at its size.
    metrics: FaceMetrics,
}

impl DecoratingBox {
    fn stroke(&self, kind: DecorationKind, line: LineSpan) -> Option<Stroke> {
        let baseline = line.baseline();
        let underline = self.metrics.decorations().underline();
        let strikeout = self.metrics.decorations().strikeout();
        let (wanted, top, thickness) = match kind {
            DecorationKind::Underline => (
                self.lines.has_underline(),
                baseline.saturating_add(underline.position()),
                underline.thickness(),
            ),
            DecorationKind::Overline => (
                self.lines.has_overline(),
                baseline
                    .saturating_sub(self.metrics.ascent())
                    .saturating_sub(underline.thickness()),
                underline.thickness(),
            ),
            DecorationKind::LineThrough => (
                self.lines.has_line_through(),
                baseline.saturating_sub(strikeout.position()),
                strikeout.thickness(),
            ),
        };
        wanted.then(|| Stroke::new(top, thickness, self.style, kind))
    }
}

/// The decorating boxes around one node, outermost first.
#[derive(Clone, Debug, Default)]
pub struct Decorations {
    boxes: Vec<Rc<DecoratingBox>>,
}

impl Decorations {
    /// Draws every `kind` line these boxes put on `line`, outermost first.
    fn draw(
        &self,
        kind: DecorationKind,
        line: LineSpan,
        budget: &mut PatternBudget,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        for decorating in &self.boxes {
            let Some(stroke) = decorating.stroke(kind, line) else {
                continue;
            };
            stroke.draw(line, decorating.color, budget, builder)?;
        }
        Ok(())
    }
}

/// The decorating boxes of a styled tree, worked out once per node.
pub struct DecoratingBoxes<'tree, F: ?Sized> {
    styled_tree: &'tree StyledTree,
    fonts: &'tree F,
    known: Vec<Option<Rc<Decorations>>>,
    /// Of the whole page, which one of these paints.
    budget: PatternBudget,
}

impl<'tree, F: FontProvider + ?Sized> DecoratingBoxes<'tree, F> {
    pub fn new(styled_tree: &'tree StyledTree, fonts: &'tree F) -> Self {
        Self {
            styled_tree,
            fonts,
            known: vec![None; styled_tree.len()],
            budget: PatternBudget::default(),
        }
    }

    /// Draws the `kind` lines of `boxes`, which came from [`Self::around`], on
    /// `line`.
    pub fn draw(
        &mut self,
        boxes: &Decorations,
        kind: DecorationKind,
        line: LineSpan,
        builder: &mut DisplayListBuilder,
    ) -> Result<(), GraphicsError> {
        boxes.draw(kind, line, &mut self.budget, builder)
    }

    /// The boxes decorating the text of `node`. A walk up to the first node
    /// already known and back down, never recursive (#167).
    pub fn around(&mut self, node: &'tree StyledNode) -> Result<Rc<Decorations>, GraphicsError> {
        let mut unknown = Vec::new();
        let mut decorations = Rc::new(Decorations::default());
        let mut next = Some(node);
        while let Some(current) = next {
            if let Some(known) = self.known_of(current) {
                decorations = known;
                break;
            }
            unknown.push(current);
            next = self.decorated_from(current);
        }
        for current in unknown.into_iter().rev() {
            decorations = self.adding(decorations, current)?;
            if let Some(slot) = self.known.get_mut(current.node().index()) {
                *slot = Some(Rc::clone(&decorations));
            }
        }
        Ok(decorations)
    }

    fn known_of(&self, node: &StyledNode) -> Option<Rc<Decorations>> {
        self.known.get(node.node().index()).cloned().flatten()
    }

    /// The node whose decorations reach `node`: its parent, unless `node` is
    /// one they do not enter — out of flow (an outside list marker is, too),
    /// replaced, or an atomic inline.
    fn decorated_from(&self, node: &StyledNode) -> Option<&'tree StyledNode> {
        let position = node.style().position().position();
        let is_out_of_flow = matches!(position, PositionType::Absolute | PositionType::Fixed)
            || node.is_outside_marker();
        if is_out_of_flow || node.is_replaced() {
            return None;
        }
        let parent = self.styled_tree.node(node.parent()?)?;
        // A flex item is blockified, so `inline-block` makes none atomic.
        let is_flex_item = matches!(parent.style().display(), Display::Flex);
        if node.style().display().is_inline_block() && !is_flex_item {
            return None;
        }
        Some(parent)
    }

    /// `around` with what `node` declares, if anything.
    fn adding(
        &self,
        around: Rc<Decorations>,
        node: &StyledNode,
    ) -> Result<Rc<Decorations>, GraphicsError> {
        let decoration = node.style().text_advance().text_decoration();
        if decoration.line().is_none() || around.boxes.len() >= MOST_DECORATING_BOXES {
            return Ok(around);
        }
        let color = decoration
            .color()
            .resolve(node.style().color())
            .to_graphics();
        let size = self.font_size_of(node);
        if color.is_transparent() || size == Au::ZERO {
            return Ok(around);
        }
        let face = self
            .fonts
            .face(&font_request(&ComputedText::of(node.style(), size)))?;
        let mut decorations = Decorations::clone(&around);
        decorations.boxes.push(Rc::new(DecoratingBox {
            lines: decoration.line(),
            style: decoration.style(),
            color,
            metrics: self.fonts.metrics(face, FontSize::new(size))?,
        }));
        Ok(Rc::new(decorations))
    }

    /// The computed `font-size` of `node`, which the cascade left in pixels.
    fn font_size_of(&self, node: &StyledNode) -> Au {
        let inherited =
            FontContext::new(ElementFontSize::INITIAL, self.styled_tree.root_font_size());
        node.style().computed_font_size(inherited)
    }
}
