//! Group opacity (CSS Color 4 §3.3): the contents of an opacity scope are drawn
//! at full strength and the result is blended with what lay under it, once.
//!
//! The canvas is opaque, so a "layer" needs no second surface: the pixels under
//! the group are saved, the group draws over them, and closing it mixes the two
//! by the group's opacity.
//!
//! A scope needs that only when it holds two or more draws — for a single one,
//! fading the draw itself gives the same picture. [`plan_groups`] finds out
//! which, and the area each group draws into, before anything is painted. Saved
//! pixels count against a [`LayerBudget`]; past it a group fades each draw
//! instead, which differs only where its draws overlap.

use crate::application::FontProvider;
use crate::domain::color::{Color, Opacity};
use crate::domain::command::DisplayCommand;
use crate::domain::display_list::DisplayList;
use crate::domain::error::GraphicsError;
use crate::domain::font::{FontId, FontSize, GlyphRun};
use crate::domain::framebuffer::{BYTES_PER_PIXEL, Framebuffer};
use crate::domain::geometry::{Point, Rect, Size};
use crate::infrastructure::software::clip::ClipStack;
use crate::infrastructure::software::raster;

/// Two draws are what make a group differ from fading each draw.
const DRAWS_NEEDING_A_LAYER: u8 = 2;

/// The most memory the pixels saved by open opacity groups may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerBudget(usize);

impl LayerBudget {
    #[must_use]
    pub const fn from_bytes(bytes: usize) -> Self {
        Self(bytes)
    }
}

impl Default for LayerBudget {
    /// 128 MiB: sixteen nested groups covering a 1920×1080 surface.
    fn default() -> Self {
        Self(128 * 1024 * 1024)
    }
}

/// How one opacity scope is to be composited.
#[derive(Clone, Copy, Debug)]
pub(super) enum GroupPlan {
    /// Fade each draw: at most one draw, or nothing a layer would change.
    Fade,
    /// Composite as one group over this area.
    Layer(Rect),
}

/// What is known about a scope that is still being scanned.
#[derive(Clone, Copy)]
struct Scanned {
    slot: usize,
    opacity: Opacity,
    area: Option<Rect>,
    draws: u8,
}

impl Scanned {
    fn add(&mut self, area: Option<Rect>, draws: u8) {
        self.area = union(self.area, area);
        self.draws = self.draws.saturating_add(draws);
    }

    const fn plan(self) -> GroupPlan {
        let invisible_or_opaque = self.opacity.is_opaque() || self.opacity.is_transparent();
        match self.area {
            Some(area) if self.draws >= DRAWS_NEEDING_A_LAYER && !invisible_or_opaque => {
                GroupPlan::Layer(area)
            }
            _ => GroupPlan::Fade,
        }
    }
}

/// One plan per `PushOpacity` of `list`, in the order they open.
struct Planner<'fonts, F> {
    fonts: &'fonts F,
    clips: ClipStack,
    open: Vec<Scanned>,
    plans: Vec<GroupPlan>,
}

impl<F: FontProvider> Planner<'_, F> {
    fn scan(&mut self, command: &DisplayCommand) -> Result<(), GraphicsError> {
        match command {
            DisplayCommand::PushClip { region } => self.clips.push(*region),
            DisplayCommand::PopClip => self.clips.pop(),
            DisplayCommand::PushOpacity { opacity } => self.open_group(*opacity),
            DisplayCommand::PopOpacity => self.close_group(),
            DisplayCommand::DrawRect { rect, .. } | DisplayCommand::StrokeRect { rect, .. } => {
                self.record(*rect);
            }
            DisplayCommand::DrawImage { destination, .. } => self.record(*destination),
            DisplayCommand::DrawText {
                glyphs, font, size, ..
            } => self.record_text(glyphs, (*font, *size))?,
            _ => {}
        }
        Ok(())
    }

    fn open_group(&mut self, opacity: Opacity) {
        self.open.push(Scanned {
            slot: self.plans.len(),
            opacity,
            area: None,
            draws: 0,
        });
        self.plans.push(GroupPlan::Fade);
    }

    fn close_group(&mut self) {
        let Some(closed) = self.open.pop() else {
            return;
        };
        if let Some(plan) = self.plans.get_mut(closed.slot) {
            *plan = closed.plan();
        }
        if let Some(parent) = self.open.last_mut() {
            parent.add(closed.area, closed.draws);
        }
    }

    fn record(&mut self, bounds: Rect) {
        let Some(area) = self.clips.clipped(bounds) else {
            return;
        };
        if let Some(group) = self.open.last_mut() {
            group.add(Some(area), 1);
        }
    }

    fn record_text(
        &mut self,
        glyphs: &GlyphRun,
        (font, size): (FontId, FontSize),
    ) -> Result<(), GraphicsError> {
        if self.open.is_empty() {
            return Ok(());
        }
        for instance in glyphs {
            let bounds = self.fonts.glyph_bounds(font, instance.glyph(), size)?;
            self.record_glyph(bounds, instance.position());
        }
        Ok(())
    }

    fn record_glyph(&mut self, bounds: Option<Rect>, pen: Point) {
        let Some(bounds) = bounds else {
            return;
        };
        let origin = pen.translated(bounds.min_x(), bounds.min_y());
        self.record(Rect::new(origin, bounds.size()));
    }
}

/// Plans every opacity scope of `list`, drawn under `clips`.
pub(super) fn plan_groups<F: FontProvider>(
    list: &DisplayList,
    clips: &ClipStack,
    fonts: &F,
) -> Result<Vec<GroupPlan>, GraphicsError> {
    let has_groups = list
        .into_iter()
        .any(|command| matches!(command, DisplayCommand::PushOpacity { .. }));
    if !has_groups {
        return Ok(Vec::new());
    }
    let mut planner = Planner {
        fonts,
        clips: clips.clone(),
        open: Vec::new(),
        plans: Vec::new(),
    };
    for command in list {
        planner.scan(command)?;
    }
    Ok(planner.plans)
}

fn union(first: Option<Rect>, second: Option<Rect>) -> Option<Rect> {
    let (Some(first), Some(second)) = (first, second) else {
        return first.or(second);
    };
    let left = first.min_x().smaller(second.min_x());
    let top = first.min_y().smaller(second.min_y());
    let right = first.max_x().larger(second.max_x());
    let bottom = first.max_y().larger(second.max_y());
    let size = Size::new(right.saturating_sub(left), bottom.saturating_sub(top))?;
    Some(Rect::new(Point::new(left, top), size))
}

/// The pixels a group found under its area.
#[derive(Debug)]
struct Backdrop {
    columns: (u32, u32),
    rows: (u32, u32),
    pixels: Vec<Color>,
}

impl Backdrop {
    /// Saves what lies under `area`, unless that takes more than `bytes_left`.
    fn save(frame: &Framebuffer, area: Rect, bytes_left: usize) -> Option<Self> {
        let columns = raster::pixel_range(area.min_x(), area.max_x(), frame.width());
        let rows = raster::pixel_range(area.min_y(), area.max_y(), frame.height());
        let width = usize::try_from(columns.1.saturating_sub(columns.0)).ok()?;
        let height = usize::try_from(rows.1.saturating_sub(rows.0)).ok()?;
        let count = width.checked_mul(height)?;
        if count.checked_mul(BYTES_PER_PIXEL)? > bytes_left {
            return None;
        }
        let mut pixels = Vec::with_capacity(count);
        for row in rows.0..rows.1 {
            let saved = (columns.0..columns.1).filter_map(|column| frame.pixel(column, row));
            pixels.extend(saved);
        }
        Some(Self {
            columns,
            rows,
            pixels,
        })
    }

    const fn bytes(&self) -> usize {
        self.pixels.len().saturating_mul(BYTES_PER_PIXEL)
    }

    /// Mixes what the group drew with what was there, at `opacity`.
    fn composite(&self, frame: &mut Framebuffer, opacity: Opacity) {
        let positions = (self.rows.0..self.rows.1)
            .flat_map(|row| (self.columns.0..self.columns.1).map(move |column| (column, row)));
        for ((column, row), under) in positions.zip(&self.pixels) {
            let Some(drawn) = frame.pixel(column, row) else {
                continue;
            };
            frame.set_pixel(column, row, raster::composite_layer(*under, drawn, opacity));
        }
    }
}

/// An open opacity scope.
#[derive(Debug)]
struct Group {
    /// The fade in force outside this scope.
    outer: Opacity,
    /// What closing it composites, and at which opacity; `None` when it only
    /// fades its draws.
    layer: Option<(Backdrop, Opacity)>,
}

/// The open opacity scopes of the frame in progress.
#[derive(Debug)]
pub(super) struct OpacityGroups {
    budget: LayerBudget,
    saved_bytes: usize,
    fade: Opacity,
    open: Vec<Group>,
}

impl OpacityGroups {
    pub(super) const fn new(budget: LayerBudget) -> Self {
        Self {
            budget,
            saved_bytes: 0,
            fade: Opacity::OPAQUE,
            open: Vec::new(),
        }
    }

    pub(super) const fn set_budget(&mut self, budget: LayerBudget) {
        self.budget = budget;
    }

    pub(super) fn clear(&mut self) {
        *self = Self::new(self.budget);
    }

    /// What every draw's alpha is attenuated by.
    pub(super) const fn fade(&self) -> Opacity {
        self.fade
    }

    pub(super) fn push(&mut self, frame: &Framebuffer, plan: GroupPlan, opacity: Opacity) {
        let outer = self.fade;
        let combined = compose(outer, opacity);
        let layer = self
            .save_backdrop(frame, plan)
            .map(|backdrop| (backdrop, combined));
        // A layer's draws are full strength: whatever faded them outside it is
        // folded into the layer's own opacity.
        self.fade = layer.as_ref().map_or(combined, |_| Opacity::OPAQUE);
        self.open.push(Group { outer, layer });
    }

    fn save_backdrop(&mut self, frame: &Framebuffer, plan: GroupPlan) -> Option<Backdrop> {
        let GroupPlan::Layer(area) = plan else {
            return None;
        };
        let bytes_left = self.budget.0.saturating_sub(self.saved_bytes);
        let backdrop = Backdrop::save(frame, area, bytes_left)?;
        self.saved_bytes = self.saved_bytes.saturating_add(backdrop.bytes());
        Some(backdrop)
    }

    pub(super) fn pop(&mut self, frame: &mut Framebuffer) {
        let Some(group) = self.open.pop() else {
            return;
        };
        self.fade = group.outer;
        let Some((backdrop, opacity)) = group.layer else {
            return;
        };
        backdrop.composite(frame, opacity);
        self.saved_bytes = self.saved_bytes.saturating_sub(backdrop.bytes());
    }
}

/// The rounded 8-bit product of two opacities.
///
/// `(a * b + 127) / 255`, the same rounding rule `Color::faded` uses, so nesting
/// two 50% layers lands where multiplying two 50% colours does.
fn compose(first: Opacity, second: Opacity) -> Opacity {
    let product = u32::from(first.level())
        .saturating_mul(u32::from(second.level()))
        .saturating_add(127)
        .checked_div(u32::from(u8::MAX))
        .unwrap_or(0);
    Opacity::from_level(u8::try_from(product).unwrap_or(u8::MAX))
}
