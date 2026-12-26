# PRD-005: Graphics Pipeline & Multi-Tier GPU Rendering

- **Status**: Accepted
- **Author**: Graphics Architecture Team
- **Date**: 2026-08-22
- **Target Release**: v0.1.0-alpha

---

## 1. Executive Summary

Alloy features a decoupled, high-performance 2D graphics rendering architecture. The primary hardware acceleration
backend uses **Vulkan** (via `vulkano`), with automatic runtime fallback to **OpenGL** (via `glow`/`glutin`), and an
ultimate fallback to a **CPU Software Rasterizer** for headless environments, virtual machines, and CI test pipelines.

---

## 2. Problem Statement

Modern browser rendering requires hardware-accelerated rasterization with low latency and predictable frame pacing.
However:

1. Vulkan driver support varies across Linux distros, VMs, and older GPUs.
2. Direct coupling of DOM/CSS layout to a specific GPU API breaks testability and modularity.
3. Exposing raw GPU pointers to user scripts creates severe memory-safety and crash risks.

---

## 3. Multi-Tier Rendering Architecture

### 3.1 Three-Tier Fallback Cascade

```text
               [ Start Graphics Initialization ]
                               │
                               ▼
               [ Attempt Vulkan Init (vulkano) ]
                               │
                ┌──────────────┴──────────────┐
                │                             │
          [ Success ]                     [ Failed ]
                │                             │
                ▼                             ▼
       (Active: VulkanBackend)     [ Log Warning to DevTools ]
                                              │
                                              ▼
                                 [ Attempt OpenGL Init (glow) ]
                                              │
                                ┌─────────────┴─────────────┐
                                │                           │
                          [ Success ]                   [ Failed ]
                                │                           │
                                ▼                           ▼
                      (Active: OpenGLBackend)     [ Log Warning to DevTools ]
                                                            │
                                                            ▼
                                              (Active: SoftwareCpuBackend)
```

### 3.2 Display List / Command Buffer Model

Subsystems (Layout, CSS, UI, DevTools) never issue direct GPU draw calls. Instead, they produce declarative
`DisplayList` streams containing render commands:

- `DrawRect { rect: Rect, color: Color, border_radius: f32 }`
- `StrokeRect { rect: Rect, color: Color, border_radius: f32, width: f32 }`
- `DrawText { glyphs: Vec<GlyphInstance>, color: Color, font_id: FontId }`
- `DrawImage { image_id: ImageId, src_rect: Rect, dst_rect: Rect }`
- `DrawPath { path: Path2D, fill: Option<Color>, stroke: Option<Stroke> }`
- `PushClip { clip_rect: Rect }` / `PopClip`
- `PushOpacity { opacity: f32 }` / `PopOpacity`

The active `RenderBackend` processes, optimizes, batches, and rasterizes the display list to the presentation surface.

---

## 4. Script Engine Graphics Boundary ("Muscle")

- **Capability Gate**: Scripts require the `GRAPHICS_DRAW` capability flag to interact with rendering.
- **Safe Builder**: Scripts interact exclusively via `DisplayListBuilder` and `RenderPass` pipeline hooks.
- **Fault Trapping**: Malformed draw commands (e.g. `NaN` coordinates, out-of-bounds colors) are sanitized at the
  builder boundary and do not trigger GPU driver crashes.

---

## 5. Acceptance Criteria

- [ ] `RenderBackend` trait defined in `core/graphics`.
- [ ] `VulkanBackend` (`vulkano`) initialized and capable of clearing/drawing display lists.
- [ ] Automatic fallback to `OpenGLBackend` (`glow`/`glutin`) when Vulkan instance creation fails.
- [ ] Automatic fallback to `SoftwareCpuBackend` when running headless without a GPU driver.
- [ ] Display list serialization and script binding tested with Rhai engine.

---

## 6. Port Migration Notes

The port is frozen at `F4` (ADR-0011 item 3); each bump of `graphics::PORT_SCHEMA_VERSION` is recorded here.

- **3 → 4 (#108, epic #110)**: `RenderBackend::bind_images(Arc<dyn ImageProvider>)` added, required. Backends are
  long-lived (one per compositor layer) while decoded images belong to the current document, so the image source must be
  swappable after construction. Call it between frames; it takes effect from the next `begin_frame` (a mid-frame bind is
  unspecified). A backend that draws no images accepts and ignores it. Every implementer adds the method; fonts stay
  constructor-bound.
- **4 → 5 (#436)**: `FontProvider::glyph_bounds(font, glyph) -> Result<Option<Rect>, GraphicsError>` added, required (no
  default body, so a wrapping provider cannot silently lose it). It returns the rectangle, relative to the pen, of the
  bitmap `rasterize` would produce, or `None` when there is nothing to paint. It must never be smaller than that bitmap:
  the software backend rasterizes only the glyphs whose bounds survive the surface and the clip. Every implementer adds
  the method.
- **5 → 6 (#55)**: `PushOpacity` / `PopOpacity` now mean group compositing (CSS Color 4 §3.3): a scope's draws are
  composited together and the result is blended once. A backend may instead fade a scope that holds a single draw. The
  software backend saves the pixels under each group within a `LayerBudget` (128 MiB by default); a group past it fades
  each draw, which differs only where its draws overlap. No signature changes.
- **6 → 7 (#57, ADR-0032)**: a `FontId` names a face only, so the size travels beside it. `DisplayCommand::DrawText` and
  `DisplayListBuilder::draw_text` gain a `FontSize` (an `Au` from 0 to 10,000px), and so do `FontProvider::rasterize`,
  `glyph_bounds`, `metrics` and `advance`. Added, all required: `face(&FontRequest)`, the face text is set in;
  `face_for_char(&FontRequest, char)`, the face for a character the primary one lacks; and
  `rasterize_within(font, glyph, size, area)`, the part of a glyph's mask that meets a rectangle, sampled like the whole
  mask. The software backend uses the last for masks over 256px on a side and does not cache them. A provider that
  registers faces drops its size argument.
- **7 → 8 (#71)**: `DisplayCommand::StrokeRect` and `DisplayListBuilder::stroke_rounded_rect`, the outline of a rounded
  rectangle drawn wholly inside it, and `CommandKind::StrokeRect`. A backend that does not draw it refuses it by name.
- **8 → 9 (#57)**: `FaceMetrics::new` takes a `DecorationMetrics`, the underline and strike-through of a face (a
  `LineMetrics` each: distance from the baseline to the line's top, and thickness), read back with `decorations()`.
  `DecorationMetrics::new(size, underline, strikeout)` fills what the face leaves out and rounds to whole pixels, so
  every provider answers usable lines.
