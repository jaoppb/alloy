# ADR-0036: Scrollbars Take a Strip Beside the Page

- **Status**: Accepted
- **Deciders**: Architecture Team
- **Date**: 2026-12-26

---

## Context and Problem Statement

The page scrolls (#371) but nothing shows where the window is on it, and there is nothing to drag (issue #468). A
scrollbar takes room, so it changes the width the page is laid out in, and dragging it must cost no more than a wheel
movement. Who decides that a bar is shown, who draws it, and what does it relayout?

---

## Decision Drivers

- A bar never covers page content.
- Scrolling never relayouts (ADR-0019 amendment of #371).
- `core/ui` and `core/browser` do not depend on each other (ADR-0026).
- A page that fits is laid out once, and layout cannot loop.
- Browsers on Linux with classic scrollbars are the model.

---

## Considered Options

1. A strip beside the page, the page laid out again in what is left.
2. An overlay bar drawn over the page.

---

## Decision Outcome

Option 1.

- **Which bars.** Per axis: `overflow: scroll` on the viewport always shows one, `hidden` and `clip` never do, and
  otherwise a page larger than the viewport does. `core/browser` holds that rule (`ScrollBars::needed`).
- **Bounded layout.** The page is laid out without bars, then again with each bar it turns out to need. A bar is never
  taken back within one relayout, so there are at most three passes and the result does not depend on the frame before.
  `@media` sees the whole width, strips included.
- **Seam.** `core/browser` hands out a `region::ContentScroll` (offset, visible length and page length of each axis that
  has a bar). `core/ui` owns the geometry, the colours, what a press means and the painting.
- **Drawing.** The content layer is the page's viewport only. The strips are rastered on surfaces of their own and laid
  over the frame when it is composed, so shifting the page never touches them.
- **Input.** A press on a bar is held by `ui::PointerCapture` like any other; hover needs the window to say when the
  pointer left (`PointerLeft`, window schema 11).
- **Headless.** `alloy render` draws no scrollbar.

### Consequences

- A page that needs a bar is laid out twice on each relayout, three times with both.
- A relayout that changes what overflows can change the width the page had, as in browsers.
- A frame with bars rasters its strips anew; the page is still copied once, its rows joined to theirs.

### Not covered

Scrollbars of boxes inside the page, overlay scrollbars, smooth scrolling and styling the bar from CSS.
