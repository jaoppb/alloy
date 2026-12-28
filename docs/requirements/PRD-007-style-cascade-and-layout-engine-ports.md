# PRD-007: Style Cascade and Layout Engine Ports

- **Status**: Proposed
- **Author**: Core Architecture Team
- **Date**: 2026-08-28
- **Target Release**: v0.5

---

## 1. Executive Summary

CSS **parsing** (tokenizer, selector syntax, rule sets) stays native Rust in `core/css`. The **cascade resolution** and
**layout** stages of the pipeline are exposed as replaceable ports, so an engine developer can substitute a custom
specificity/inheritance resolver or a custom layout algorithm — in Rust, or as a `.rhai` / Wasm adapter driven through
`RuntimeEngine` — without modifying `core/dom`, `core/graphics`, or any consumer. This PRD conforms to the Replaceable
Port Contract of `ADR-0011` and realises the goals stated in `PRD-001:27` and `PRD-001:62`.

---

## 2. Problem Statement

1. Cascade and layout are the policy-heavy stages of `HtmlStream → DomTree → StyledTree → LayoutBoxTree → DisplayList`
   (`ADR-0010:114-117`), and are the explicit target of the "swap the algorithm" goals — yet the pipeline exposes no
   seam there today.
2. A naive seam built from per-node FFI callbacks would violate the `<10μs` per-hook budget (`PRD-001:96`) and Object
   Calisthenics rule 3 (`ADR-0010:131`) in the hot path.
3. Without a frozen boundary aggregate, any port trait written now is rewritten when `StyledTree` changes.

---

## 3. Architecture & Port Specifications

### 3.1 Boundary aggregates (owned by `core/css`, `#[non_exhaustive]`, versioned)

- `DomSnapshot` — an immutable, read-only projection of `DomTree` (elements, attributes, tree shape). No `core/dom`
  internal type leaks; it is produced by an explicit mapping function.
- `StyleSheetSet` — parsed, ordered rules with origin (`UserAgent`, `User`, `Author`). Produced by the native Rust
  parser; not replaceable in this PRD.
- `StyledTree` — computed value per node after the cascade.
- `LayoutBoxTree` — boxes with resolved geometry, ready for `DisplayList` generation.

### 3.2 `CascadeResolver` trait (`css/application/ports.rs`)

```rust
pub trait CascadeResolver: Send + Sync {
    fn resolve(&self, dom: &DomSnapshot, sheets: &StyleSheetSet)
        -> Result<StyledTree, CssError>;
}
```

Whole-tree in, whole-tree out — coarse granularity is **mandated**, not optional. The resolver is pure and
deterministic: identical inputs produce an identical `StyledTree`.

### 3.3 `LayoutEngine` trait (`css/application/ports.rs`)

```rust
pub trait LayoutEngine: Send + Sync {
    fn layout(&self, styled: &StyledTree, constraints: &ViewportConstraints)
        -> Result<LayoutBoxTree, CssError>;
}
```

### 3.4 Script-driven adapters

When an adapter is a `.rhai` or Wasm script it runs through `RuntimeEngine` (`PRD-002`). This requires `DomSnapshot` and
`StyledTree` to be registered as engine types (`CustomType`), which depends on `C-03`. A script adapter is granted
`DOM_READ | GRAPHICS_DRAW` and **never** `DOM_MUTATE`, matching the CSS/Style profile of `PRD-003:56`.

### 3.5 Reference implementations

The built-in Rust cascade resolver and the built-in flow-plus-Flexbox layout engine are themselves adapters behind these
ports — the contract is dogfooded, not bypassed for the default path.

---

## 4. Requirements & Invariants

1. **No per-node callbacks** cross the seam; the unit of exchange is the whole tree.
2. **Determinism**: the same `DomSnapshot` + `StyleSheetSet` yields a byte-identical `LayoutBoxTree`, verified by golden
   images on `SoftwareCpuBackend` and by rectangle-assertion tests (`roadmap §5`).
3. **Fallback**: a script adapter that errors, panics, or exceeds its instruction budget falls back to the built-in Rust
   adapter, and the page still renders (`PRD-003:66-69`).
4. **No foreign types**: no `core/dom` or `core/graphics` internal type appears in a port signature or a boundary
   aggregate.
5. **Contract compliance**: this port satisfies all seven items of `ADR-0011`, including the `no-script` feature (Rust
   adapters only) and the `css-conformance` target.

---

## 5. Acceptance Criteria

- [ ] `CascadeResolver`, `LayoutEngine`, and the four boundary aggregates defined in `core/css`, frozen at integration
      point `I3`.
- [ ] Built-in Rust cascade and layout adapters pass the `css-conformance` suite.
- [ ] A mock `CascadeResolver` swaps in and changes computed styles **without changing** `core/dom` or `core/graphics`.
- [ ] A `.rhai` cascade adapter alters a computed property and the screen repaints, with capability limited to
      `DOM_READ | GRAPHICS_DRAW`.
- [ ] A script adapter that panics falls back to the built-in resolver and the page still renders.
- [ ] `core/css` builds and tests with `--no-default-features` (feature `no-script`), using only Rust adapters.
- [ ] Determinism test: 100 repeated runs of the same input produce the identical `LayoutBoxTree`.

---

## 6. Post-freeze migration notes

The boundary aggregates and `css::PORT_SCHEMA_VERSION` froze at `I3` (end of B4, version `3`). Every later change is
recorded here. Up to version `7` each was **additive** — a new `#[non_exhaustive]` field or grouping, never a removed or
renarrowed one, so no in-tree consumer's `match` needed updating; `7 → 8` is the first that is not, and its note says
what a consumer has to change.

### `3 → 4` — fonts increment: `ComputedStyle::font_family`

`ComputedStyle` gains `font_family: FontFamilyList` (`core/css/src/domain/computed/font.rs`), an inherited property (CSS
Fonts L4 §5.1) added alongside `color` / `font_size` in `ComputedStyle::inheriting_from`. It is a fixed-capacity `Copy`
list rather than a `Vec` because `ComputedStyle` was `Copy` (until `8`) and copied per node during layout (`32` made it
shared storage); the two size limits are declared in `core/css/tests/data/MANIFEST.md` beside the Flexbox cuts.
Consumers read it through `ComputedStyle::font_family()`; a consumer that does not care about fonts is unaffected.

### `4 → 5` — "unstyled real sites" follow-up: the `background` / `border` shorthands

`SUPPORTED_PROPERTIES` grows from 34 to 36: the CSS Backgrounds & Borders L3 `background` and `border` shorthands are
now accepted by the parser and resolved by the cascade, each
**narrowed to the single component this cut already has a computed value for** — `background` → its colour (folded into
`ComputedStyle::background_color`), `border` → its width (folded into the `border` edges, like `border-width`). `url()`
layers, gradients, position/repeat/size keywords, and a border's `<line-style>` and colour are scanned past; `none` /
`0` clear. The narrowings are declared in `core/css/tests/data/MANIFEST.md` beside the Flexbox and font cuts.

**No boundary-aggregate field changed** — this is a wider set of _inputs_ for fields that already exist, so a consumer
that pattern-matches `ComputedStyle` is unaffected; a producer feeding real-world stylesheets simply gets
`background_color` / `border` populated from declarations it previously dropped. Brought forward from the planned v0.7
CSS widening because the blank-window fix (`docs/reports/DIAGNOSTICO-JANELA-BRANCA-WAYLAND.md`) left real pages visibly
unstyled and the page background was the highest-leverage single gap. `margin: auto` centring and `background-image`
fetch/paint are the next items and are **not** in this bump.

### `7 → 8` — PR #19 review round: `ComputedStyle` loses `Copy`, schema-7 boundary types settled

The review of the schema-7 widening changed boundary types a consumer can observe. Two of the changes are
**not additive**:

- **`ComputedStyle` is `Clone`, no longer `Copy`.** Its CSS Grid group (`GridStyle`, ~2.9 KB of fixed-capacity track
  lists, area names and line names) was inlined in schema 7 and made every style ~3.7 KB, copied through each cascade
  step and stored per `StyledNode`, for data no layout reads yet (`display: grid` is rejected). It now sits behind a
  shared `std::sync::Arc` that stays `None` while every grid property is `initial`, so a grid-less node allocates
  nothing: `ComputedStyle` measures 856 bytes (was 3756) and `StyledNode` 920 (was 3824) on a 64-bit target, a budget
  `core/css/tests/computed_style_footprint.rs` pins. `ComputedStyle::grid()` lends `&GridStyle` instead of returning it
  by value; the `with_*` builders and `inheriting_from` are no longer `const fn` (`initial()` still is). The
  `pass-by-value-size-limit = 4096` override that hid the cost from clippy is removed from `clippy.toml`. **Migration:**
  replace `*node.style()` with `node.style().clone()` (or keep the borrow), and copy the grid group explicitly
  (`*style.grid()`) where a by-value `GridStyle` is needed.
- **`TrackList::from_tracks` answers `Option<TrackList>`**, refusing more than `TrackList::CAPACITY` (16) tracks instead
  of truncating them. **Migration:** handle the `None`.
- **`ComputedStyle::font_size()` is the computed size, not the authored one.** `font-size` inherits as its computed
  value (CSS Fonts 4 §2.5); storing `2em` and resolving it again at every descendant compounded it (`2em` → 64px one
  level down). The cascade now writes the absolute size back as `Length::Pixels`. **Migration:** a consumer comparing
  against the authored length (`Length::Em(2.0)`) compares against the pixels (`Length::Pixels(32.0)`).
- **`TextDecorationLine::with_underline` / `with_overline` / `with_line_through(bool)` are gone**, replaced by
  `adding(TextDecorationLine)` — a flag parameter every caller passed as `true` (`CLAUDE.md`). **Migration:**
  `line.with_underline(true)` becomes `line.adding(TextDecorationLine::UNDERLINE)`.
- **`SUPPORTED_PROPERTIES` is `[&str; 137]`** (was 133): the legacy aliases `word-wrap`, `grid-gap`, `grid-row-gap` and
  `grid-column-gap` already had cascade handlers but were dropped by the parser. **Migration:** a binding that names the
  array's length updates it.

The rest is additive or confined to the cascade helpers:

- `Display` gains `InlineBlock` and `ListItem` (it is `#[non_exhaustive]`, so an outside `match` already has a wildcard
  arm); the closed `InputType` vocabulary is new.
- `VariableError` gains `ExpansionLimit`. `VariableError` is **not** `#[non_exhaustive]`, so an exhaustive `match` on it
  outside `core/css` needs the new arm.
- The public cascade helpers changed shape: `text_values::apply` takes the parent's `font-weight` (what `bolder` /
  `lighter` are relative to), and `grid_values::{apply, reset, inherit}` and
  `logical_values::{apply, apply_with_context}` borrow the style they read instead of taking it by value.
- `VariableValue::is_empty` is no longer `const fn`: custom property names and values hold shared `Arc<str>` text, so an
  element declaring one custom property no longer re-allocates every inherited string.
- Behaviour fixes a consumer can observe with no type change: `bolder` / `lighter` follow the CSS Fonts 4 §2.2 table;
  two-keyword `background-position` reads by axis (`top right` is `right top`); `grid-area`'s omitted ends copy a
  custom-ident start (CSS Grid L1 §8.4); `position: relative` lets `right` win over `left` in an `rtl` containing block
  (CSS 2.1 §9.4.3); `text-decoration` accepts a functional colour; and every member of a `var()` cycle is invalid,
  fallbacks notwithstanding (CSS Variables L1 §2.3).
- Custom properties and `var()` are cascaded, in a per-node side table outside `ComputedStyle`; their semantics (and
  those of logical properties and relative font weights) are recorded in
  `docs/architecture/style-cascade-port-contract.md`, "Cascade semantics of schema 7".

### `8 → 9` — Issue #63: `visibility` property support

- **`ComputedStyle` gains `visibility` (`Visibility`).** The CSS 2.2 §11.2 `visibility` property is now parsed and
  cascaded. It is an inherited property with initial value `Visibility::Visible`. The `visibility(&self)` getter and
  `with_visibility(self, Visibility)` builder are added to `ComputedStyle`.
- **`Visibility` enum added.** Carries `Visible`, `Hidden`, `Collapse` (with `Collapse` treated as `Hidden` outside
  tables). `Visibility::is_visible(&self) -> bool` returns true only for `Visible`.
- **`SUPPORTED_PROPERTIES` is `[&str; 138]`** (was 137), adding `"visibility"`.
- **Painting honors visibility without changing layout.** `alloy/src/application/paint.rs` skips painting backgrounds,
  borders, text, and images for non-visible boxes, while continuing to traverse descendants (allowing
  `visibility: visible` children of hidden boxes to paint).

### `9 → 10` — Issue #64: `outline` and `outline-offset` property support

- **`ComputedStyle` gains `outline` (`Outline`).** The CSS UI 4 §3 `outline` properties (`outline`, `outline-offset`,
  `outline-color`, `outline-width`, `outline-style`) are now parsed and cascaded. They are non-inherited properties with
  initial value `Outline::initial()` (black, none, 3px medium width, 0px offset). The `outline(&self)` getter and
  `with_outline(self, Outline)` builder are added to `ComputedStyle`.
- **`OutlineStyle` enum added.** Carries `None`, `Auto`, `Hidden`, `Dotted`, `Dashed`, `Solid`, `Double`, `Groove`,
  `Ridge`, `Inset`, `Outset`. `OutlineStyle::is_drawn(&self) -> bool` returns true for visible outline styles.
- **`SUPPORTED_PROPERTIES` is `[&str; 143]`** (was 138), adding `"outline"`, `"outline-offset"`, `"outline-color"`,
  `"outline-width"`, `"outline-style"`.
- **Painting honors outline without changing layout.** `alloy/src/application/paint.rs` draws outline rectangles
  expanded by `outline-offset` outside the border box, using `paint_border_sides`, while leaving `LayoutBoxTree`
  byte-identical.

### `10 → 11` — Issue #134 (#81): one `LayoutBox` fragment per line

**Not additive.** What a consumer has to change:

- **A node may own several `LayoutBox`es.** An inline box (`span`, `a`, …) or a text node gets one fragment per line box
  it touches — the bounding rectangle of what its subtree put on that line — instead of one rectangle spanning every
  line, which also covered the space between its pieces. Block-level and atomic boxes are still one fragment, except
  that a box laying its own text out (an `<input>`'s or `<select>`'s label, a flex-blockified text node) also owns that
  text's line fragments. `LayoutBoxTree::fragments_of(node)` lists a node's fragments in order; `box_of(node)` answers
  the first one; `boxes_in_document_order` and `len` count fragments.
- **A text fragment carries its text.** `LayoutBox::text() -> Option<&FragmentText>` is the text layout placed on that
  fragment's line, white space already processed; an element's fragment answers `None`. A painter draws it as one line
  from the fragment's origin and never wraps it again: `alloy/src/application/paint.rs` no longer re-wraps a text node's
  whole string inside one rectangle, which had painted a run that starts mid-line from the container's left edge and
  dropped the space after a closing inline tag.
- **Link regions follow the lines.** `alloy`'s `collect_link_targets` already made one region per box under an
  `<a href>`, so a link that wraps now has one region per line, and a click between them misses.

### `11 → 12` — Issue #135 (#81): body-of-root and scroll-container facts

Additive; nothing a consumer has to change.

- **`StyledNode::is_body_of_root()`** (computed from the new `NodeRef::is_body_of_root()`) says whether a node is the
  root `<html>` element's first `<body>`. CSS Overflow L3 §3.3 gives that element's `overflow` to the viewport while the
  root's is `visible`; `BlockLayout` uses the fact to lay `<body>` out as a non-scroll container (a used value) while
  its computed `overflow`, and what its children inherit, stay untouched.
- **`OverflowStyle::is_scroll_container()`** answers whether an axis is `hidden`, `scroll` or `auto` (not `clip`), the
  boxes CSS 2.1 §9.4.1 says start a new block formatting context.

### `12 → 13` — Issue #136 (#81): `inline` is the initial `display`

**Not additive.** What a consumer has to change:

- **`ComputedStyle::initial().display()` and `Display::default()` are `Display::Inline`** (CSS Display L3 §2), no longer
  `Block`. A consumer that built a style from `initial()` and relied on it being block-level must say `with_display`.
- **An element `ua.css` names no display for is inline.** The UA sheet states every block of WHATWG HTML §15.3 (#133)
  and the §15.5 widgets that are inline-blocks (`marquee`, `meter`, `progress`), so what changes is the rest: unlisted
  phrasing elements (`bdo`, `big`, `time`, `bdi`, `q`, `data`, `output`, `ruby`/`rt`, …), `noscript`, `math`,
  `optgroup`, `source`, and every custom element (`<x-foo>`) now sit on the line. Block-level content inside them splits
  their run (#135). The replaced elements (`img`, `video`, `canvas`, `iframe`, `object`, `embed`) keep a stopgap
  `display: inline-block` until #83 sizes replaced inlines, so they keep their box and their fallback content stays
  hidden — except a hidden `<embed>`, whose `embed[hidden]` rule outweighs the stopgap and leaves it a non-atomic inline
  with no box, the same zero-size result the spec's rule gives.
- **A custom element is laid out as an inline box.** Its own `width`, `height`, `margin`, `border` and `padding` are not
  laid out — the MANIFEST "Inline formatting simplifications" cut — so `<my-card style="border: …">` loses its frame
  unless the page gives it `display: block`, as the spec and browsers also require.
- **The root element is blockified** (§2.7): `StyledTree::recompute_in_document_order`, which every `CascadeResolver`
  builds its tree through, turns an `inline` or `inline-block` root into `block` (`Display::blockified`), so the
  computed `display` of `<html>` is never inline-level, whichever adapter cascaded it.

### `13 → 14` — Issue #82: `<br>` is a forced line break

**Additive.** Nothing a consumer wrote breaks; what a replacement adapter has to reproduce:

- **`StyledNode::role()` answers a `NodeRole`** (`#[non_exhaustive]`: `Ordinary`, `LineBreak`), set from the tag when
  `StyledTree::recompute_in_document_order` builds the tree. A `<br>` is `LineBreak`; every other node is `Ordinary`. A
  replacement `LayoutEngine` must end the current line box at a `LineBreak` node and, when the line holds nothing else,
  keep it one strut high (the node's own font), so `a<br><br>b` puts `b` two lines below `a` and a trailing `<br>` adds
  no line (WHATWG HTML §15.3.4, `br { display-outside: newline }`).
- **A `<br>`'s computed `display` is `inline` unless it is `none`**, whatever the cascade returned: like the root's
  blockification, the coercion lives in the tree builder, so no resolver can skip it and no layout segmentation (block,
  flex, block-in-inline) ever sees a block-level `<br>`.

### `14 → 15` — Issue #83: replaced elements are sized, through a `NaturalSizes` port

**Not additive** (ADR-0028). What a consumer has to change, and what a replacement adapter has to reproduce:

- **A new port, `NaturalSizes`** (`resource_of(node) -> ReplacedResource`: `Loaded(NaturalSize)`, `Loading`,
  `Unavailable`), asked by the layout engine for each replaced element it lays out — Rust-to-Rust, injected when the
  engine is built, like `TextMeasurer`. `BlockLayout::new` uses `NoResources` (everything `Unavailable`);
  `BlockLayout::with_natural_sizes` swaps in a real source. `alloy` answers it from the page's `ImageStore`
  (`alloy/src/application/image_sizes.rs`); `core/css` never sees the store.
- **A replaced box is sized** from the author's `width` / `height`, the resource's natural size and — before it loads —
  the ratio of the element's own `width` / `height` attributes (CSS 2.1 §10.3.2, §10.6.2; WHATWG HTML §15.4.3). With
  none of them an `<img>` is 0×0 and every other replaced element takes the 300×150 default object size; a `<canvas>`'s
  natural size is its bitmap, its `width` / `height` attributes (default 300×150). A block-level replaced box with
  `width: auto` no longer fills its containing block. Its children (fallback content) are never laid out. The `width` /
  `height` attributes of `img`, `video`, `iframe`, `object` and `embed` are presentational hints, as `svg`'s already
  were; a `<canvas>`'s are not (HTML §15.4.3 maps them only to `aspect-ratio`).
- **`LayoutBox::intrinsic_size()` gains `IntrinsicSize::Natural(NaturalSize)`** for a box whose resource is loaded; a
  box still `Loading` is `Pending` unless the author pinned both axes; an `Unavailable` one is `Resolved` — it was
  `Pending` before, for every replaced element whatever its resource. A line fragment (text, or an inline box's line) is
  always `Resolved`. `StyledNode::intrinsic_size()` is **removed** — only layout knows the resource — and so is the
  unused `IntrinsicSize::is_pending()`; a consumer asks `StyledNode::is_replaced()`.
- **A replaced element with `display: inline` is an atomic inline** (CSS 2.1 §9.2.2): `StyledNode::is_atomic_inline()`
  answers it, and inline collection, emission, block-in-inline splitting and margin containment ask the node instead of
  `Display::is_atomic_inline`, which is **renamed** `Display::is_inline_block` because it answers only that. So `ua.css`
  drops #136's stopgap `img, video, canvas, iframe, object, embed { display: inline-block }` and the
  `svg { display: inline-block }` rule: the computed `display` of those elements is now `inline`, and a hidden `<embed>`
  (`embed[hidden]`: `inline`, 0×0) gets a 0×0 atomic box where it got none. The `width` / `height` attributes are read
  with HTML's rules for parsing dimension values (§2.3.4.4) for both the hint and the ratio, so `100px` and `100` agree.

### `15 → 19` — Issue #65: `medium` initial border width and per-side border shorthands

**Not additive.** `16`, `17` and `18` were never published. What a consumer has to change, and what a replacement
resolver has to reproduce:

- **The initial border width is `medium` (3px)**, no longer `0`: `ComputedStyle::initial().border()` and
  `LogicalStyle`'s recorded border answer 3px. A `border` shorthand with no width resets it to 3px too, `border: none`
  included. The computed value is **not** zeroed by a `none` / `hidden` style; only the used width is, so a consumer
  reads `LayoutBox::border()`, not `ComputedStyle::border()`. A styled border with no declared width now draws, the UA
  sheet's `table[frame]` borders among them.
- **`SUPPORTED_PROPERTIES` gains `border-top`, `border-right`, `border-bottom`, `border-left`** (143 → 147): the
  `border` grammar applied to one side's width, style and colour.
- **Every border `*-width` property accepts `thin` / `medium` / `thick`** (1px / 3px / 5px), physical and logical. The
  logical `border-block` / `border-inline` shorthands are unchanged.

### `19 → 20` — Issue #167: layout has no nesting ceiling

No `BlockLayout` signature changes. `BlockLayout` used to refuse a box tree nested past 256 levels with
`CssError::Unsupported`; it now runs every formatting context from an explicit stack and lays out any depth. A consumer
drops nothing; a replacement adapter has to lay out arbitrarily deep trees without recursing on their depth.

`NodeRef::is_foreign_descendant` is removed (issue #249): it walked every ancestor of every node. A consumer reads
`StyledNode::is_foreign_descendant`, which the styled tree derives from the parent.

### `20 → 21` — Issue #234: text in a flex container

`NodeRole` gains `Text`, set for every text node; it is `#[non_exhaustive]`, so no `match` breaks. `BlockLayout` follows
CSS Flexbox L1 §4: a flex container wraps each contiguous run of child text in one anonymous item, which comments and
`display: none` elements do not split, and a run of nothing but document white space generates no item and no box,
whatever its `white-space`. The anonymous item is sized by its content (max-content width in a `row`, wrapped height in
a `column`) and never shrinks below its min-content size. A consumer drops nothing; a replacement adapter has to group
and drop text the same way.

### `21 → 22` — Issue #441: content-based flex item sizes

No signature changes. `BlockLayout` sizes a flex item with `flex-basis: auto` and no main size from its content
(max-content width in a `row`, laid-out height in a `column`; a replaced element's natural size and ratio), and never
flexes an item below its automatic minimum (CSS Flexbox L1 §4.5): its min-content size capped by a declared size, zero
for a scroll container, or a declared `min-width` / `min-height`. An item with an explicit size therefore changes only
where its content used to overflow it. Shrink-to-fit, for an `inline-block` and for a non-`stretch` auto-width item of a
`column`, is `min(max-content, max(min-content, available))`, so a block inside no longer fills the line. A consumer
drops nothing; a replacement adapter has to size items the same way.

### `22 → 23` — Issue #221: `rem` resolves against the root font size

**Not additive.** `Length::resolve_to_au`, `Sizing::resolve`, `LineHeight` / `LetterSpacing` /
`WordSpacing::resolve_to_au`, `ComputedStyle::font_size_au` and `computed_font_size` take a `FontContext` (an
`ElementFontSize` for `em`, a `RootFontSize` for `rem`) instead of a bare `Au`; while `font-size` itself is computed,
the element size is the parent's. `StyledTree::root_font_size` is new, and `StyledTree::recompute_in_document_order`
makes the root element's `font-size` absolute against the initial `16px` for every resolver. `BlockLayout` resolves
every `rem` against that size, where it used the element's own. `rem` in the root element's `font-size` and `rem` / `em`
in a media query keep resolving against `16px` (CSS Values L4 §6.1.1, Media Queries 4 §1.3). A caller builds the context
from the sizes it already holds; a replacement layout adapter reads the root size from the `StyledTree`.

### `23 → 24` — Issue #54: `auto` margins, min/max sizes and flex gap

**Not additive.** `ComputedStyle::margin` / `with_margin` carry `MarginEdges` (`LengthEdges<Sizing>`) and the logical
margin accessors `LogicalEdges<Sizing>`, because a margin may be `auto`; `LengthEdges` and `LogicalEdges` are generic
over a side's value, `Length` by default. A caller reading a margin matches on `Sizing`; the initial value is
`MarginEdges::NO_MARGIN`, not `Default`, which is `auto`. `BlockLayout` also changes where boxes land: used widths and
heights follow `min-*` / `max-*` (CSS 2.2 §10.4, §10.7, replaced boxes keeping their ratio), flex items resolve through
the min/max violation loop of CSS Flexbox L1 §9.7, a flex container clamped by `min-height` / `max-height` lays its
items out against that height, `row-gap` / `column-gap` apply to flex containers, `auto` margins centre blocks and take
free space around flex items, and an auto-height column counts its last item's trailing margin. A last child's bottom
margin still collapses out of a box whose `min-height` / `max-height` do not move its bottom edge, and is dropped where
they do; a negative `min-*`, `max-*` or `gap` value is invalid. A replacement layout adapter has to do the same.

### `24 → 25` — Issue #191: parsing cannot fail

**Not additive.** CSS parsing no longer refuses a source nested past 32 brackets. `collect_style_sheets`,
`parse_stylesheet` and `parse_inline_style` return `StyleSheetSet`, `StyleSheetSet` and `DeclarationBlock` instead of a
`Result`; a caller drops its `?`, `expect` or error branch. `browser::StylesheetRejected::Unparsable` is removed with
it. A deeply nested value is kept and ignored by the cascade, so the rest of its block and sheet apply, except where
function calls and braces are nested together (#299).

### `25 → 26` — Issue #66: `flex`, `flex-flow` and `order`

**Additive plus one layout change.** `flex`, `flex-flow` and `order` join `SUPPORTED_PROPERTIES`, and `FlexStyle` gains
`order` (`FlexOrder`, initial `0`). `BlockLayout` sizes, places and lists a flex container's items in order-modified
document order (CSS Flexbox L1 §5.4), so `LayoutBoxTree::boxes_in_document_order`, which painting and hit testing walk,
follows it. A percentage `flex-basis` of an indefinite main size is now the size of the item's content (§9.2), where it
used the item's `height` before. A replacement layout adapter has to do the same.

### `26 → 27` — Issue #92: closed `<details>` and its built-in summary

**Not additive.** A `StyledTree` may hold more nodes than its `DomSnapshot`: a `<details>` with no `<summary>` gets a
first child reading "Details", appended after the document's nodes, so its `SnapshotId` answers no `DomSnapshot::node`.
`StyledNode::is_generated` marks it; a consumer that maps a styled or laid-out node back to the document goes to its
parent. Every other child of a closed `<details>` than its first `<summary>` is `display: none`, whatever the author
rules say. That `<summary>` is the first child of its `<details>` wherever the document has it. A replacement cascade
adapter that builds through `StyledTree::recompute_in_document_order` gets all of this.

### `27 → 28` — Issue #464: typed numeric tokens

**Not additive.**

- **`Token::Number` and `Token::Dimension` carry a `NumericType`** (`Integer` or `Number`, CSS Syntax L3 §4.3.12). A
  token prints so that it reads back with the same type.
- **An `<integer>` is one written as such.** `order`, `z-index`, grid lines and spans and `an+b` refuse `1.0` and `1e2`.
- **A `<line-width>` is a non-negative length or a keyword.** Every border and outline property refuses a negative value
  or a percentage, and the earlier declaration stays.
- **A `column` item whose percentage `flex-basis` has nothing to resolve against is measured without its `height`**, so
  content that depends on that height no longer leaks into the basis.

A replacement resolver or layout adapter has to do the same.

### `28 → 29` — Issues #488 and #489: `:root`, separated `var()` values, logical border shorthands

**Not additive.**

- **`PseudoClass::Root`** matches the element whose parent is the document node and no other, and weighs `(0,1,0)`.
- **A `var()` substitution never makes one token out of two** (CSS Variables L1 §3): an empty comment goes between
  pieces that would merge, by the pairs of CSS Syntax L3 §9. The comment counts towards the substitution limits.
- **`border-block` and `border-inline` set width, style and colour** on both sides, as `border-top` does on one,
  `initial` and `inherit` included, and refuse what it refuses.

A replacement resolver has to do the same.

### `29 → 30` — Issue #371: empty inline boxes have a position

**Not additive.** An inline box whose children are nothing but white space, such as `<a name="x"></a>`, now gets a
`LayoutBox` of zero width and height on each run it belongs to, at the top of the line it sits on. It takes no room,
breaks no line, adds no height and leaves margin collapsing as it was. A replacement layout adapter has to report the
same, and a consumer that counts boxes sees more of them.

### `30 → 31` — Issue #56: layout places the glyphs, line height and spacing

**Not additive** (ADR-0031).

- **`TextMeasurer::measure` answers `ShapedText`**: runs, each with a `FontId`, the face's ascent, descent and line gap,
  and its glyphs with their natural advance and source bytes. Empty text answers one run with no glyphs. `TextMetrics`
  is gone. `ComputedText` carries the family list, weight and style beside the size, and no spacing.
- **`FragmentText` carries the placed glyphs** (`PlacedRun`: a `FontId` and a `GlyphRun` relative to the fragment's
  content origin, on the baseline). A painter translates and draws them.
- **Line boxes follow CSS 2.1 §10.8**: a strut on every line, half-leading, `normal` as ascent + descent + line gap, and
  a negative `line-height` refused. A fragment is ascent + descent tall whatever the `line-height`. Lines holding an
  atomic inline sit it on the baseline with the strut's descent below.
- **`letter-spacing`, `word-spacing` and justification** are in the glyph positions. U+00A0 never collapses, is never
  trimmed and offers no break; of spaces that meet the first is kept; and no line breaks between two elements of one
  word.

A replacement measurer answers glyphs; a replacement layout adapter places them.

### `31 → 32` — Issue #57: real sizes and installed faces

**Not additive** (ADR-0032).

- **Sizes.** `ShapedRun::new` and `PlacedRun::new` take a `graphics::FontSize`, the size the run was measured at; a
  painter passes it on. A measurer caps the computed size with `FontSize::new` (10,000px); boxes and `em` lengths keep
  the uncapped one. `FragmentText` carries the distance from its content top to the baseline.
- **Faces.** `FontBackedMeasurer::new` takes the provider only. It asks for the face of each style, asks for another
  when that one lacks a character, and splits the run there. `ShapedText::metrics` is the primary face's
  (`with_primary_metrics`), so a fallback face never makes a line taller.
- **Family list.** `FontFamilyList` keeps up to 32 families with full names (256 bytes) in shared storage; `FamilyName`
  and `FontFamily` are `Clone`, `FamilyName::new` answers `None` past the limit, and `ComputedStyle::font_family`
  returns a reference. `ComputedText` is `Clone`, no longer `Copy`.

### `32 → 33` — Issue #71: list markers

Additive to the types, **not additive** in behaviour.

- **Style.** `ComputedStyle::list_style` answers the inherited `ListStyle` (`ListStyleType`, `ListStylePosition`);
  `list-style`, `list-style-type` and `list-style-position` join `SUPPORTED_PROPERTIES`.
- **Marker nodes.** `StyledTree` gives every list item that shows a marker a generated first child, which
  `StyledNode::marker` answers as a `MarkerKind`: a `MarkerShape`, or `Text` with the node's own text. A consumer that
  maps a node back to the document follows parents while `is_generated`, more than once if need be. The label of a
  built-in `<summary>` is now a generated child of it, not its own text.
- **Layout.** An `outside` marker takes no part in its item's flow and is placed left of the content, on the first
  line's baseline; an item with no line is as tall as the marker's. An `inside` shape is an atomic inline. A painter
  draws a shape into the fragment's content rectangle and does not apply the item's `overflow` clip to an outside marker
  (`StyledNode::is_outside_marker`).

### `33 → 34` — Issue #57: text decorations

**Not additive.**

- `TextDecoration::color` answers a `ColorOrCurrent`, `with_color` takes one and `parse_text_decoration_color` returns
  one. The initial value, and the shorthand's without a colour, is `currentcolor` (it was black). `BorderColor` is now a
  name of the same type, with the same variants.
- Added: `font_request(&ComputedText)` and `ComputedText::of(&ComputedStyle, Au)`, with which a painter asks for the
  face a style is measured in. Aggregates are unchanged: paint finds decorating boxes in the `StyledTree`.

### `34 → 35` — Issue #56: line breaking, white space and case

**Not additive.**

- `WhiteSpace` gains `PreWrap` and `PreLine`, `WordBreak` `BreakWord` and `NodeRole` `BreakOpportunity`, the role of a
  `<wbr>`. A producer of a `StyledTree` gets the role from `recompute_in_document_order`.
- `StyledNode::language` answers the `Language` of the nearest `lang` attribute, `None` when unknown.
- `TextTransform::apply` is gone: `transform_text(transform, language, text)` answers a `Cow<str>` with the language
  rules applied.
- Layout finds break points over the text of the whole inline run (UAX #14, never inside a grapheme cluster), so a word
  split across elements no longer breaks between them, and a space decides with its own `white-space`. A fragment's text
  is the text as transformed; a soft hyphen stays in it, and the hyphen a broken line shows is only a glyph.

### `35 → 36` — Issue #67: the `font` shorthand

**Additive, plus one refusal.**

- `SUPPORTED_PROPERTIES` gains `font`, which sets `font-style`, `font-weight`, `font-size`, `line-height` and
  `font-family` and resets the omitted ones. `small-caps` and the width keywords are read and ignored (#534).
- `font-size` accepts `xx-small` to `xxx-large`, `medium` being 16px.
- A new `SystemFonts` port (`system_font(SystemFont) -> SystemFontStyle`) answers the system font keywords.
  `UaCascade::with_system_fonts` injects it; the default, `DefaultSystemFonts`, is `sans-serif` at 16px. The adapter
  that asks the operating system is the second part of #67.
- A `font-family` list with an empty entry, as in `serif,`, is now refused.

### `36 → 37` — Issue #57: `text-overflow: ellipsis`

**Behaviour only; no type changes.**

- A block container with `text-overflow: ellipsis` and a used `overflow-x` other than `visible` loses grapheme clusters
  and atomic inlines from the end of each line that passes its content edge. A consumer may now find a text fragment
  (`…`, or `...`) owned by that container, beside its box fragment.
- Every element in the removed part, and every text node in it outside a removed atomic inline, keeps a fragment of zero
  size where it was; a removed text node's holds empty text. A consumer must not read a zero-size box as content.
