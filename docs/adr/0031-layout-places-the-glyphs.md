# ADR-0031: Layout Places the Glyphs, Paint Only Draws Them

- **Status**: Accepted
- **Deciders**: Architecture Team
- **Date**: 2026-12-25

---

## Context and Problem Statement

Layout measured a text run as one width and one height, and `alloy`'s painter then placed every glyph a second time from
the fragment's text, with the face's own line height and natural advances (issue #56). Anything layout decides about a
glyph (`letter-spacing`, `word-spacing`, justification, line height, and later case mapping, soft hyphens and font
fallback) had to be implemented twice, and the two passes drifted: a justified line was widened in layout and drawn
bunched. Who decides where a glyph goes?

---

## Decision Drivers

- One implementation of every text rule.
- `core/css` and `core/graphics` share only value types (ADR-0010); paint stays in `alloy`.
- Moving a laid-out box (relative offset, flex item, inline-block) must not touch its glyphs.
- Font choice per character and real font sizes come next (issue #57) and must fit without another redesign.
- Determinism and integer geometry (`ADR-0016`).

---

## Considered Options

- **Option 1**: Layout places the glyphs; a fragment carries them and paint translates and draws them.
- **Option 2**: Paint keeps placing glyphs, and the fragment carries the spacing and justification values it needs.

---

## Decision Outcome

Option 1.

- `TextMeasurer::measure` answers `ShapedText`: runs, each with a `FontId`, the face's ascent, descent and line gap, and
  its glyphs with their natural advance and source bytes. Empty text answers one run with no glyphs, so its metrics can
  serve as a line box's strut.
- `ComputedText` carries what choosing a face needs (size, family list, weight, style) and no spacing: layout adds
  spacing to the natural advances itself.
- `FragmentText` carries `PlacedRun`s: a `FontId` and a `graphics::GlyphRun` relative to the fragment's content origin,
  on the baseline. `.notdef` advances the pen and is not placed.
- Paint translates each run by the content origin and calls `draw_text` with the run's face. It never looks a character
  up.

### Consequences

- Good: a text rule is written once, in layout; paint cannot disagree with it.
- Good: #57 changes the measurer, the font provider and what a placed run carries, not who places it.
- Bad: layout stores every glyph, so a long page uses more memory.
- Bad: a painter draws at whatever size its face has; a measurer that scales with `font-size` while the face does not
  (the synthetic test path) shows it, until #57 passes the size to the face.

---

## Amendment (issue #56, line breaking)

Layout finds line breaks with `unicode-linebreak` (UAX #14) and grapheme clusters and words with `unicode-segmentation`
(UAX #29). Both are dependencies of `core/css`, used only under `infrastructure/`; neither has dependencies of its own,
and both ship their licence texts (`unicode-linebreak` Apache-2.0, `unicode-segmentation` MIT OR Apache-2.0).
`unicode-linebreak` had its last release in 2023 and follows Unicode 15: later characters get the default rule.

## Amendment (issue #57, `text-overflow: ellipsis`)

The ellipsis is layout's too: a line too wide for a block container that asks for it is cut between filling and placing,
so paint draws the `…` as any other text. Cutting at that point changes no line's height and no intrinsic width.

- Removed pieces become marks at the place they were, and a removed atomic inline's boxes become empty ones there, so
  every removed element, and every text node outside a removed atomic inline, keeps a position for section links while
  painting and link areas see nothing.
- The ellipsis is a text fragment owned by the block container, so its font, colour and decorations are the container's.
- A cut piece is cut from the shaped word it shares with its neighbours, at a cluster edge: nothing is measured again.
