# `CascadeResolver` / `LayoutEngine` / `TextMeasurer` / `NaturalSizes` / `SystemFonts` port — ADR-0011 contract record

The `CascadeResolver` / `LayoutEngine` / `TextMeasurer` / `NaturalSizes` seam in `core/css` is a
**Replaceable Subsystem Port** under `ADR-0011` (a "Mechanism + policy" port per the ADR's port table). This document is
its contract record: the state of all seven mandatory items at the `I3` freeze point (end of v0.5 B4).

| Item | Contract requirement                                                      | State                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| ---- | ------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1    | Seam PRD with variation + threat model                                    | ✅ `PRD-007` §2 (variation model: an author's style cascade and layout algorithm may be replaced without touching a consumer; §2 threat model: hostile author CSS, never a trusted-code boundary)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 2    | Port traits: assoc types only, no adapter types, object-safe or companion | ✅ All four traits (`CascadeResolver`, `LayoutEngine`, `TextMeasurer`, `NaturalSizes` since schema `15`) are already object-safe — no generic method, no associated type, every signature speaks only this crate's own types plus the shared `graphics` units. No companion needed. See §2 below                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 3    | Boundary aggregates: domain-owned, `#[non_exhaustive]`, schema version    | ✅ `DomSnapshot`, `StyledTree`, `LayoutBoxTree`, `ComputedStyle`, `StyledNode`, `LayoutBox` all domain-owned in `core/css`, `#[non_exhaustive]`; `css::PORT_SCHEMA_VERSION` is the single version knob. **`= 36`** — B4 reshaped `ComputedStyle` / `StyledNode` / `LayoutBox`, the fonts increment added `ComputedStyle::font_family`, `5` widened `SUPPORTED_PROPERTIES` to accept the `background` / `border` shorthands, `6` added `PositionStyle`, `SizingConstraints`, `OverflowStyle` (49 properties), `7` added `VisualStyle`, `TextAdvanceStyle`, `GridStyle`, `LogicalStyle`, expanding to 133 properties, `8` (the PR #19 review round) made `ComputedStyle` `Clone` but not `Copy`, its grid group behind a shared `Arc` (§3), `9` (issue #63) added the inherited `visibility` (`Visibility`), `10` (issue #64) the outline properties, and `11` (issue #134) one `LayoutBox` fragment per line for inline boxes and text, with `FragmentText`, `12` (issue #135) `StyledNode::is_body_of_root` and `OverflowStyle::is_scroll_container`, `13` (issue #136) `inline` as the initial `display`, with the root blockified, `14` (issue #82) `StyledNode::role` and `NodeRole` for `<br>`, `15` (issue #83) the `NaturalSizes` port and replaced-element sizing, `19` (issue #65) the `medium` initial border width and the per-side border shorthands, `20` to `28` what §3 lists, `29` (issues #488, #489) `:root`, separated `var()` values and logical border shorthands, `30` (issue #371) zero-size boxes for empty inline elements, `31` (issue #56) glyphs placed by layout, `32` (issue #57) real font sizes and installed faces, `33` (issue #71) list markers, `34` (issue #57) the `currentcolor` decoration colour, `35` (issue #56) Unicode line breaking, `pre-wrap` / `pre-line`, `<wbr>`, `text-transform` and `lang`, and `36` (issue #67) the `font` shorthand and the `SystemFonts` port. |
| 4    | Exactly one typed error, source location                                  | ✅ `CssError`, `#[non_exhaustive]`, one enum shared by the three fallible traits (`NaturalSizes::resource_of` is infallible); `CssStage` names which stage raised it, `SourceSpan` carries line/column where the parser produced one                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 5    | Written lifecycle & concurrency contract                                  | ✅ §5 below                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 6    | Conformance suite + reference adapter + `no-<adapter>`                    | ✅ `css::application::conformance::run_css_conformance`; `UaCascade` / `BlockLayout` / `FontBackedMeasurer` (real adapters) and `MockCascadeResolver` / `MockLayoutEngine` / `MockTextMeasurer` (reference mocks) both pass it (`tests/css_conformance.rs`). `NaturalSizes` (schema `15`) has no conformance check yet: the suite's fixture holds no replaced element. Its reference adapter `NoResources` (`BlockLayout`'s default) and the sizing rules are covered by `tests/replaced_sizing.rs` and `tests/initial_display.rs`; `alloy`'s `ImageSizes` is the real adapter. `--no-default-features` builds and tests the crate with no script-facing adapter linked (`core/css/Cargo.toml`'s `builtin-adapters` feature — see §6 below)                                                                                                                                                                                                                                                                                                                     |
| 7    | Frozen-API milestone                                                      | ✅ Frozen at `I3` (end of B4). `css::PORT_SCHEMA_VERSION = 37` is that surface (B4 froze it at `3`; fonts bumped to `4`; unstyled sites bumped to `5`; positioning/constraints/overflow bumped to `6`; visual/typography/grid/logical parallel tracks bumped to `7`; the PR #19 review round bumped to `8`; issue #63 bumped to `9`; issue #64 bumped to `10`; issue #134 bumped to `11`; issue #135 bumped to `12`; issue #136 bumped to `13`; issue #82 bumped to `14`; issue #83 bumped to `15`; issue #65 bumped to `19`; issue #167 bumped to `20`; issue #234 bumped to `21`; issue #441 bumped to `22`; issue #221 bumped to `23`; issue #54 bumped to `24`; issue #191 bumped to `25`; issue #66 bumped to `26`; issue #92 bumped to `27`; issue #464 bumped to `28`; issues #488 and #489 bumped to `29`; issue #371 bumped to `30`; issue #56 bumped to `31`; issue #57 bumped to `32`; issue #71 to `33`; issue #57 again to `34`; issue #56 again to `35`; issue #67 to `36`; issue #57 once more to `37`); any further boundary change bumps it and adds a `PRD-007` migration note                                                                                                                                                                                                                                                                                                                      |

---

## 2. Object-safety (item 2)

Unlike `RuntimeEngine` (`core/engine`), none of the four CSS traits needed a `dyn`-dispatch companion — the first three
were designed object-safe from `B0`, and `NaturalSizes` (schema `15`) follows them:

- `CascadeResolver::resolve(&self, dom: &DomSnapshot, sheets: &StyleSheetSet) -> Result<StyledTree, CssError>`
- `LayoutEngine::layout(&self, styled: &StyledTree, constraints: &ViewportConstraints) -> Result<LayoutBoxTree, CssError>`
- `TextMeasurer::measure(&self, run: &TextRun, style: &ComputedText) -> Result<ShapedText, CssError>`
- `NaturalSizes::resource_of(&self, node: SnapshotId) -> ReplacedResource` (since schema `15`, issue #83, ADR-0028 —
  infallible: a node the source knows nothing about is `ReplacedResource::Unavailable`)

Every parameter and return type is a concrete, `#[non_exhaustive]` boundary aggregate — no `impl Trait`, no generic
method, no associated type. `&dyn CascadeResolver`, `&dyn LayoutEngine`, `&dyn TextMeasurer` and `&dyn NaturalSizes` all
compile. `application/conformance.rs` takes the first two as `dyn`; `core/css/src/infrastructure/layout/context.rs`'s
`LayoutContext` holds the measurer generically (`measurer: &'tree M`) and the natural-size source as
`natural_sizes: &'tree dyn NaturalSizes`. `ADR-0011` item 2 is satisfied with no companion trait, the same shape
`graphics::RenderBackend` uses.

---

## 3. Boundary aggregates and the schema bumps after the freeze

`css::PORT_SCHEMA_VERSION` moved `2 → 3` in v0.5 B4, `3 → 4` in the v0.5 fonts increment, `4 → 5` in the "unstyled real
sites" follow-up, `5 → 6` (positioning, constraints, overflow), `6 → 7` (visual, typography, grid, logical), `7 → 8` in
the PR #19 review round, `8 → 9` in the issue #63 increment (`visibility`), `9 → 10` for the outline properties
(issue #64), `10 → 11` for per-line inline fragments (issue #134), `11 → 12` for the body-of-root and scroll-container
facts (issue #135), `12 → 13` for `inline` as the initial `display` (issue #136), `13 → 14` for `<br>` as a forced line
break (issue #82), `14 → 15` for the `NaturalSizes` port and replaced-element sizing (issue #83), `15 → 19` for the
`medium` initial border width (issue #65), `19 → 20` for layout without a nesting ceiling (issue #167), `20 → 21` for
text in a flex container (issue #234), `21 → 22` for content-based flex item sizes (issue #441), `22 → 23` for `rem`
against the root font size (issue #221), `23 → 24` for `auto` margins, min/max sizes and flex gap (issue #54), `24 → 25`
for parsing that cannot fail (issue #191), `25 → 26` for `flex`, `flex-flow` and `order` (issue #66), `26 → 27` for the
generated `<details>` summary (issue #92), and `27 → 28` for typed numeric tokens (issue #464). Every change up to `7`
is **additive** — a new field, a new grouping, or (for `5`) a wider set of accepted inputs for fields that already exist
— never a removed or renarrowed one, so no existing `match` arm anywhere in the workspace needed to change. `8` is the
first that is not: it removes `ComputedStyle`'s `Copy` and changes several public signatures (its row, and the `PRD-007`
§6 migration note). `9` and `10` are additive; `11` is not (its row); `12` is additive; `13` is not (its row); `14` is
additive; `15` is not (its row); `19` is not (`PRD-007` §6); `20` changes layout behaviour and removes
`NodeRef::is_foreign_descendant` (its row); `21` changes layout behaviour and adds a variant (its row); `22` changes
layout behaviour only (its row); `23` is not additive (its row); `24` is not additive (its row); `25` is not additive
(its row); `26` is additive and changes layout behaviour (its row); `27` is not additive (its row); `28` is not additive
(its row):

| Version | Aggregate                                                                              | What it added or changed                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| ------- | -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `4`     | `ComputedStyle`                                                                        | `font_family: FontFamilyList` — inherited (CSS Fonts L4), a fixed-capacity `Copy` list (`core/css/src/domain/computed/font.rs`); the two size cuts are declared in `tests/data/MANIFEST.md`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `5`     | _(none)_                                                                               | No aggregate field. `SUPPORTED_PROPERTIES` gains the `background` and `border` **shorthands** (34 → 36), each narrowed to the one component this cut resolves — `background` → its colour (`background_color`), `border` → its width (`border` edges). A producer feeding the same CSS now gets those fields populated from shorthand inputs it previously dropped. Brought forward from the v0.7 CSS widening for the "unstyled real sites" follow-up (`docs/reports/DIAGNOSTICO-JANELA-BRANCA-WAYLAND.md` §3, `DIAGNOSTICO-CSS-EM-SITES-REAIS.md`).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `6`     | `ComputedStyle`                                                                        | `position: PositionStyle`, `constraints: SizingConstraints`, `overflow: OverflowStyle`. `SUPPORTED_PROPERTIES` gains 13 properties (36 → 49): `position`, `top`, `right`, `bottom`, `left`, `z-index`, `min-width`, `max-width`, `min-height`, `max-height`, `overflow`, `overflow-x`, `overflow-y`. Grouped into three sub-aggregates to preserve ADR-0010 rule 7.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `7`     | `ComputedStyle`                                                                        | `visual: VisualStyle`, `text_advance: TextAdvanceStyle`, `grid: GridStyle`, `logical: LogicalStyle`. `SUPPORTED_PROPERTIES` gains 84 properties (49 → 133): visual decorations and borders, advanced typography, CSS Grid Layout L1/L2, and CSS Logical Properties L1. Custom properties (`--*`) and `var()` are cascaded too, but outside `ComputedStyle` and outside `SUPPORTED_PROPERTIES` — see "Cascade semantics of schema 7" below. Preserved `Copy` and `const fn initial()` (`8` gives up the former).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `8`     | `ComputedStyle`, `Display`, `InputType`, `TrackList`, `VariableError`, cascade helpers | The PR #19 review round. **Not additive.** `ComputedStyle` is `Clone` but no longer `Copy`: the grid group is stored as `Option<Arc<GridStyle>>` (`None` while every grid property is `initial`), `grid()` lends `&GridStyle`, and the `with_*` builders and `inheriting_from` are no longer `const fn` (`initial()` still is) — 3756 → 856 bytes per style, 3824 → 920 per `StyledNode`, pinned by `tests/computed_style_footprint.rs`. `TrackList::from_tracks` answers `Option` (refuses more than 16 tracks). `text_values::apply` takes the parent's `font-weight`; `grid_values::{apply, reset, inherit}` and `logical_values::{apply, apply_with_context}` borrow their input. Additive: `Display::InlineBlock` / `ListItem`, the closed `InputType` enum, `VariableError::ExpansionLimit` (`VariableError` is not `#[non_exhaustive]`, so an exhaustive `match` on it outside `core/css` needs the arm), and the custom-property cascade semantics recorded below. The second review pass: `ComputedStyle::font_size()` reports the computed absolute size (`Length::Pixels`), no longer the authored length; `TextDecorationLine::with_underline` / `with_overline` / `with_line_through(bool)` are replaced by `adding(TextDecorationLine)`; `SUPPORTED_PROPERTIES` is `[&str; 137]` (the legacy aliases `word-wrap`, `grid-gap`, `grid-row-gap`, `grid-column-gap`); `VariableValue::is_empty` is no longer `const fn`. |
| `9`     | `ComputedStyle`, `Visibility`                                                          | Issue #63: adds the inherited `visibility` property (CSS 2.2 §11.2). `ComputedStyle` gains `visibility: Visibility`, `visibility(&self)` and `with_visibility(self, Visibility)`. `Visibility` enum added (`Visible`, `Hidden`, `Collapse` treated as `Hidden` outside tables). `SUPPORTED_PROPERTIES` expands 137 → 138. `alloy::paint_single_box` skips painting backgrounds, borders, text, and images for non-visible boxes while layout is unchanged. |
| `10`    | `ComputedStyle`, `Outline`, `OutlineStyle`                                             | Issue #64: adds the non-inherited outline properties (`outline`, `outline-offset`, `outline-color`, `outline-width`, `outline-style`; CSS UI 4 §3). `ComputedStyle` gains `outline: Outline`, `outline(&self) -> Outline` and `with_outline(self, Outline)`. `OutlineStyle` enum added (`None`, `Auto`, `Hidden`, `Dotted`, `Dashed`, `Solid`, `Double`, `Groove`, `Ridge`, `Inset`, `Outset`). `SUPPORTED_PROPERTIES` expands 138 → 143. `alloy::paint_single_box` paints the outline frame expanded by `outline-offset` outside the border box while layout remains invariant. |
| `11`    | `LayoutBoxTree`, `LayoutBox`, `FragmentText`                                           | Issue #134 (#81). **Not additive.** An inline box or a text node gets one `LayoutBox` fragment per line it touches instead of one bounding box, so a node may own several boxes: `LayoutBoxTree::fragments_of` lists them, `box_of` answers the first. A text fragment carries the `FragmentText` layout placed on its line (`LayoutBox::text`), which paint draws as one line instead of re-wrapping the whole run. See `PRD-007` §6.                                                                                                                                           |
| `12`    | `StyledNode`, `NodeRef`, `OverflowStyle`                                               | Issue #135 (#81). Additive. `StyledNode::is_body_of_root` (from `NodeRef::is_body_of_root`) records whether a node is the root `<html>`'s first `<body>`, the structural fact a layout engine needs to apply CSS Overflow L3 §3.3 (body's `overflow` goes to the viewport while the root's is `visible`) as a used value without changing the computed one; `OverflowStyle::is_scroll_container` answers `hidden`/`scroll`/`auto`. See `PRD-007` §6.                                                                                                                             |
| `13`    | `ComputedStyle`, `Display`                                                             | Issue #136 (#81). **Not additive.** `ComputedStyle::initial()` and `Display::default()` are `Display::Inline` (CSS Display L3 §2), no longer `Block`; `StyledTree` blockifies the root element for every resolver (`Display::blockified`, §2.7). An element `ua.css` names no display for — the replaced elements aside, which keep a stopgap `inline-block` until #83 — is inline. See `PRD-007` §6.                                                                                                                                                                            |
| `14`    | `StyledTree`, `StyledNode`, `NodeRole`                                                 | Issue #82. Additive. `StyledNode::role()` answers a new `#[non_exhaustive]` `NodeRole` (`Ordinary`, `LineBreak`); a `<br>` is `LineBreak`, and the inline formatting context ends the current line box at it, keeping a strut-high empty line when the line holds nothing else. `StyledTree` coerces a `<br>`'s computed `display` to `inline` unless it is `none`, for every resolver. See `PRD-007` §6.                                                                                                                                                                        |
| `15`    | `NaturalSizes`, `BlockLayout`, `LayoutBox`, `StyledNode`, `IntrinsicSize`              | Issue #83, ADR-0028. **Not additive.** A new `NaturalSizes` port (`resource_of(node) -> ReplacedResource`: `Loaded(NaturalSize)` / `Loading` / `Unavailable`), injected into `BlockLayout` with `with_natural_sizes` (default `NoResources`). A replaced box is sized from the author's `width` / `height`, its natural size and its attribute ratio (CSS 2.1 §10.3.2, §10.6.2); an unsized `<img>` with none is 0×0, every other replaced element 300×150. `LayoutBox::intrinsic_size()` gains `Natural(NaturalSize)`; an `Unavailable` replaced box is `Resolved`, no longer `Pending`. `StyledNode::intrinsic_size` and `IntrinsicSize::is_pending` are removed; `StyledNode::is_replaced` is new. A replaced element with `display: inline` is an atomic inline (`StyledNode::is_atomic_inline`; `Display::is_atomic_inline` is renamed `is_inline_block`), so `ua.css` gives the replaced elements no `display`. See `PRD-007` §6. |
| `19` | `ComputedStyle`, `LogicalStyle`, `SUPPORTED_PROPERTIES` | Issue #65. **Not additive.** The initial border width is `medium` (3px), and a `none` / `hidden` style does not zero the computed width, only the used one. `border-top` / `-right` / `-bottom` / `-left` are supported. See `PRD-007` §6. |
| `20`    | `BlockLayout` | Issue #167. No `BlockLayout` signature changes; `NodeRef::is_foreign_descendant` is removed (issue #249). A box tree nested past 256 levels is no longer refused with `CssError::Unsupported`: layout runs from an explicit stack and lays out any depth. See `PRD-007` §6. |
| `21`    | `BlockLayout`, `NodeRole` | Issue #234. `NodeRole::Text` marks a text node. A flex container wraps each contiguous run of text in one anonymous item sized by its content, and renders nothing for a run of only white space. See `PRD-007` §6. |
| `22`    | `BlockLayout` | Issue #441. No signature changes. Flex items are sized from their content and keep their automatic minimum (CSS Flexbox L1 §4.5); shrink-to-fit reads min- and max-content widths. See `PRD-007` §6. |
| `23` | `FontContext`, `ElementFontSize`, `RootFontSize`, `StyledTree` | Issue #221. **Not additive.** Every length resolution takes a `FontContext` instead of a bare size, so `rem` reads the root element's `font-size`; `StyledTree::root_font_size` is new. See `PRD-007` §6. |
| `24` | `MarginEdges`, `LengthEdges<T>`, `LogicalEdges<T>` | Issue #54. **Not additive.** A margin may be `auto`, so the margin accessors carry `Sizing` sides. `BlockLayout` applies `min-*` / `max-*`, flex `gap` and `auto` margins. `PRD-007` §6 carries the migration note. |
| `25` | parser facade, `collect_style_sheets` | Issue #191. **Not additive.** The 32-level nesting limit is gone, so parsing cannot fail: `collect_style_sheets`, `parse_stylesheet` and `parse_inline_style` return `StyleSheetSet` / `DeclarationBlock` without `Result`. See §5.6 and `PRD-007` §6. |
| `26`    | `FlexStyle`, `FlexOrder`, `BlockLayout` | Issue #66. Additive plus one layout change. `flex`, `flex-flow` and `order` are supported; `BlockLayout` sizes, places and lists a flex container's items in order-modified document order, and a percentage `flex-basis` of an indefinite main size sizes the item from its content. See `PRD-007` §6. |
| `27`    | `StyledTree`, `StyledNode` | Issue #92. **Not additive.** A `<details>` with no `<summary>` gets a generated first child reading "Details", with an id past the snapshot's; `StyledNode::is_generated` marks it, and a consumer mapping it to the DOM goes to its parent. The rest of a closed `<details>` is `display: none`; its `<summary>` is its first child. See `PRD-007` §6. |
| `28` | `Token`, `NumericType`, value parsers, `BlockLayout` | Issue #464. **Not additive.** `Token::Number` and `Token::Dimension` carry a `NumericType`, so an `<integer>` refuses `1.0` and `1e2`; a `<line-width>` refuses negative values and percentages; a `column` item sized by its content for a percentage `flex-basis` is measured without its `height`. See `PRD-007` §6. |

The full normative inventory of all 490 W3C/MDN CSS properties and the multi-agent parallel implementation roadmap is
recorded in [`css-properties-complete-inventory.md`](./css-properties-complete-inventory.md).

### Cascade semantics of schema 7

These are behaviours of `UaCascade::resolve` (`infrastructure/cascade/author_rules.rs`), not fields, so they did not
need a version bump of their own; they are recorded here because a replacement `CascadeResolver` must reproduce them.
Each element's cascade-ordered declarations (matched rules sorted, then the `style=` block) are folded in three passes:

1. **Custom properties** (CSS Variables L1 §2). A `--*` name bypasses `SUPPORTED_PROPERTIES` (the set is open) and keeps
   its case (`--C` and `--c` are two properties). Each element's map starts as its parent's — custom properties always
   inherit — overlaid in cascade order (`!important` and `style=` precedence apply as for any declaration); `initial`
   removes the property (the guaranteed-invalid value), `inherit` / `unset` take the parent's value. A locally declared
   value's own `var()` references are substituted **where it is declared**, so descendants inherit the substituted text.
   A value whose substitution fails is removed. Neither a chain of references nor nested fallbacks recurse: variables
   are resolved in dependency order from an explicit stack, so no chain length can overflow the native one and none is
   refused for being long (#168). Each reading of a value is a single pass over its text, so nesting costs linear time
   (#457), and a value carrying `var()` larger than `MAX_VAR_VALUE_BYTES` (128 KiB) is invalid at computed-value time,
   custom property or not; it contributes no references, and values without `var()` are not limited. The text an element
   substitutes into its own custom properties is capped at 4 MiB together; past it every `var()`-bearing custom property
   the element declares is invalid, whichever way the names sort (literal and inherited values are not counted). Every
   property on a reference cycle is invalid — a `var()` inside a fallback counts as a reference, and the cycle's members
   are found up front (strongly connected components), so a fallback cannot hide one and the outcome never depends on
   how the names sort (CSS Variables L1 §2.3). The map lives in a per-node side table (`Rc`-shared with the parent when
   an element declares none; otherwise a copy whose names and values are `Arc`-shared text), never in `ComputedStyle`.
2. **Writing context** — `writing-mode` and `direction`, including `initial` / `inherit` and `var()`. Every logical
   property then maps to its physical counterpart through the element's **final** context, whatever the declaration
   order (CSS Logical L1 §4); between a logical and a physical longhand of the same side, the later one in cascade order
   wins. `initial` / `inherit` reach every logical property; `inherit` reads the parent's value through the **parent's**
   context. Only the writing context inherits — flow-relative margins, paddings, borders, insets and sizes do not.
3. **Everything else.** A value containing `var()` (the name matched ASCII case-insensitively; `myvar(` and text inside
   a string are not calls) is substituted from the element's map (fallbacks, cycle detection, memoization per
   substitution). Substitution fails on an undefined variable without a fallback, a cycle, a malformed `var()`, or
   output past `MAX_SUBSTITUTED_BYTES` (64 KiB) — the cap that makes a chain of doubling references
   (`--a: var(--b) var(--b)`, thirty deep) fail in microseconds instead of growing to `2^30` copies. A declaration whose
   substitution fails, or whose substituted value does not parse, is **invalid at computed-value time** (CSS Variables
   L1 §3) and computes to `unset`: the parent's value for an inherited property, `initial` otherwise — never the value a
   lower-precedence declaration left behind. A value without `var()` that does not parse is still dropped at parse time,
   leaving the previous value standing.

Finally `font-weight: bolder` / `lighter` are resolved against the **parent's** computed weight through the CSS Fonts 4
§2.2 table (`bolder` never lightens, `lighter` never emboldens); `font-size` is stored as its computed, absolute value
in pixels, so a descendant of `font-size: 2em` inherits `32px` rather than resolving `2em` again (CSS Fonts 4 §2.5); and
`em` / `%` `line-height` and `em` / `%` `letter-spacing` / `word-spacing` are made absolute against that size (CSS 2.1
§10.8.1, CSS Text L3 §8), so a descendant inherits the length; a unitless `line-height` still inherits as a factor.

`30 → 31` (issue #56, ADR-0031) changed what `TextMeasurer` answers and what `FragmentText` carries: the measurer
shapes, layout places, paint draws. `PRD-007` §6 has the note.

`31 → 32` (issue #57, ADR-0032) put a `FontSize` on every run, gave `FragmentText` its baseline and made the family list
shared storage. `PRD-007` §6 has the note.

`33 → 34` (issue #57) made the decoration colour `currentcolor` or a colour and let a painter ask for a style's face.
`PRD-007` §6 has the note.

`34 → 35` (issue #56) broke lines by UAX #14 over the whole inline run, added `pre-wrap`, `pre-line`, `<wbr>`,
`text-transform` and `lang`, and replaced `TextTransform::apply` with `transform_text`. `PRD-007` §6 has the note.

`35 → 36` (issue #67) added the `font` shorthand, the `font-size` keywords and the `SystemFonts` port, which `UaCascade`
holds and asks during a resolution; `DefaultSystemFonts` is its adapter until a host one exists. `SystemFonts` is
object-safe and speaks only this crate's types and `graphics` units. It has no conformance check in the suite;
`tests/font_shorthand.rs` covers it with a fake.

`36 → 37` (issue #57) cut overflowing lines with an ellipsis: a block container may own a text fragment, and removed
content has empty boxes. No type changed. `PRD-007` §6 has the note.

### The B4 bump (`2 → 3`)

| Aggregate       | What B4 added                                                                                                                                                                                    |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `ComputedStyle` | `border`, `width`, `height`, `box_sizing`, `text_align`, `white_space`, `flex` (grouped into `FlexStyle` per `ADR-0010` rule 7)                                                                  |
| `StyledNode`    | `text: Option<TextRun>`, `intrinsic_size: IntrinsicSize`                                                                                                                                         |
| `LayoutBox`     | Constructed from a `BoxEdges` (margin + border + padding grouped) instead of a bare margin, plus `intrinsic_size: IntrinsicSize`                                                                 |
| `TextMetrics`   | `baseline: Au` — the alignment line the inline formatting context's line boxes share; `TextMetrics::new` keeps the pre-B4 reading (baseline on the bottom edge) so a B3-era caller is unaffected |

`PRD-007` migration note: a consumer that pattern-matches `ComputedStyle`, `StyledNode` or `LayoutBox` by exhaustive
field list would have needed updating, but all three are `#[non_exhaustive]` (or accessed only through methods), so no
in-tree consumer needed a change. `core/css/tests/pipeline.rs`'s document-order assumption did change (a text node now
gets its own box — see `core/css/src/infrastructure/layout/block.rs`'s `push_own_text`), which is a **behavioural**
consequence of the new layout engine, not a boundary-aggregate break; the fix looks the box up by node
(`LayoutBoxTree::box_of`) rather than by a fixed index.

---

## 5. Lifecycle and concurrency contract (item 5)

### 5.1 Ownership of durable state

**The Skeleton (Rust) owns all durable state** (`ADR-0003`). None of the adapters (`UaCascade`, `BlockLayout`,
`FontBackedMeasurer`, `NoResources`) hold document state between calls — `UaCascade` caches only its own parsed,
immutable UA stylesheet (`assets/ua.css`, parsed once in `UaCascade::new`); `BlockLayout` and `FontBackedMeasurer` hold
no state at all beyond their measurer/font configuration and, for `BlockLayout`, the `NaturalSizes` source it was built
with (since schema `15`), which it only reads. A `DomSnapshot`, `StyledTree` and `LayoutBoxTree` are plain immutable
values the caller owns; nothing survives inside an adapter between one `resolve`/`layout`/`measure` call and the next.

### 5.2 Threading model

- All four traits are `Send + Sync`. One adapter value may be shared across threads (`&dyn CascadeResolver`, etc.) with
  no interior mutability to race on.
- Every method takes `&self` — `resolve`, `layout`, `measure` and `resource_of` may all be called concurrently from
  multiple threads on the same adapter instance, because each call is a pure function of its arguments (§5.3); a
  `NaturalSizes` source answers the same for a node for as long as an engine holds it.
- There is no context object analogous to `ExecutionContext` on this port: a `CascadeResolver`/`LayoutEngine` call takes
  everything it needs as arguments and returns everything it produced as its `Result`. No handle to keep alive across
  calls, so no lifecycle beyond "construct the adapter once, call it as often as needed."

### 5.3 Purity and determinism

- `PRD-007:52` (cascade) and `:79-80` (layout): identical inputs — the same `DomSnapshot` + `StyleSheetSet`, or the same
  `StyledTree` + `ViewportConstraints` — MUST produce a field-for-field identical output. No adapter may read wall-clock
  time, randomness, or any ambient state.
- `core/css/src/application/conformance.rs` enforces this mechanically (`check_cascade_is_deterministic`,
  `check_layout_is_deterministic`, 100 repeated runs — `DETERMINISM_RUNS`). `core/css/tests/determinism.rs` runs the
  same 100-repetition proof against a document exercising all three B4 formatting contexts (margin collapse, inline
  text, Flexbox) together.
- Determinism is what makes re-entrancy moot: since no call reads or writes shared state, two calls on the same adapter
  from two threads never observe each other.

### 5.4 Re-entrancy and suspension

There is no suspend/resume point and no re-entrancy hazard: `resolve`/`layout`/`measure` are ordinary recursive
functions over an immutable input tree, never yielding control back to a caller-supplied callback mid-call. Unlike
`RuntimeEngine`'s native-binding re-entrancy concern, nothing on this port ever calls back into script; `layout`'s only
outward calls are to the two Rust lookup ports it was built with, `TextMeasurer` and `NaturalSizes`, which never call
back into it.

### 5.5 Cancellation

There is no cooperative cancellation. A call runs to completion; parsing always returns its value, and cascade or layout
may return a typed `CssError` (§5.6).

### 5.6 Resource ceilings and fault behaviour

- **Parse-time**: no depth ceiling and no refusal. The tokenizer and `infrastructure/parser/` count bracket nesting in a
  loop, so `(`, `[`, `{` and function tokens nested to any depth cost heap and linear time, never native call stack
  (issue #191). `collect_style_sheets`, `parse_stylesheet` and `parse_inline_style` cannot fail: a malformed rule or
  declaration is dropped with a `ParseNote` and parsing continues (`§2.8:350-354`, `core/css/tests/data/MANIFEST.md`). A
  well-formed but meaningless value, however deep, is kept and then ignored by the cascade — except where function calls
  and braces are nested together, which can still lose the rest of the block (#299).
- **Layout-time**: no depth ceiling. `BlockLayout` runs every formatting context as a frame on an explicit stack
  (`infrastructure/layout/driver.rs`, issue #167), so nesting costs heap, never native call stack. The 256-level refusal
  of earlier versions is gone.
- **Fault behaviour**: `CssError` is `#[non_exhaustive]` with `CssStage`-tagged variants (`UnknownNode`,
  `MissingComputedStyle`, `Unsupported`, …) and an optional `SourceSpan`. No adapter shipped in this crate calls
  `.unwrap()`/`.expect()`/`panic!` on a caller-reachable path (`clippy::unwrap_used` / `clippy::expect_used` /
  `clippy::panic` are workspace-denied outside test code and the documented "genuinely impossible state" carve-out —
  `conformance.rs`'s own assertions). A resolver/layout/measure failure is always a typed `Result::Err`, never a
  host-process abort — the same trapping discipline `PRD-003:62-70` establishes for the script engine, applied here to
  hostile author input instead of hostile script.
- There is no hot-reload story on this port yet (unlike `RuntimeEngine`'s §5.7): `UaCascade`/`BlockLayout` carry no
  swappable compiled artifact — a document is re-resolved and re-laid-out from scratch on every call, which is already
  the cheap path for a `DomSnapshot`-sized input.

### 5.7 Memory ceilings

Not enforced at this port: a pathological stylesheet or document can grow the `DomSnapshot`/`StyledTree`/`LayoutBoxTree`
arbitrarily. This mirrors `RuntimeEngine`'s v0.1 gap (`runtime-engine-port-contract.md` §5.5) and is deferred the same
way. Depth is bounded by memory only: no stage of layout recurses on it (§5.6).

---

## 6. Conformance suite, reference adapters and `no-<adapter>` (item 6)

- `css::application::conformance::run_css_conformance(&dyn CascadeResolver, &dyn LayoutEngine)` — panics on the first
  violated rule, naming it. Checks: cascade determinism, layout determinism, whole-tree granularity (one call styles the
  whole snapshot, `PRD-007:78`), no foreign type escaping the `StyledTree`, and graceful handling of an empty document.
- `core/css/tests/css_conformance.rs` runs it against **both** pairs: the real adapters (`UaCascade` + `BlockLayout`)
  and the reference mocks (`MockCascadeResolver` + `MockLayoutEngine`, `infrastructure/mock.rs`) —
  `the_builtin_rust_adapters_pass_conformance` and `the_port_mocks_pass_conformance`. `NaturalSizes` is not in the
  suite: its fixture holds no replaced element, so `resource_of` is never called there. Its reference adapter
  `NoResources` (every replaced element `Unavailable`, `BlockLayout`'s default) and the sizing it drives are covered by
  `core/css/tests/replaced_sizing.rs` and `core/css/tests/initial_display.rs`; `alloy`'s `ImageSizes`
  (`alloy/src/application/image_sizes.rs`) is the adapter over a page's images. `core/css/tests/port_swap.rs`
  (`swapping_the_resolver_needs_no_change_to_the_other_aggregates`) additionally proves an adapter is swappable without
  touching the boundary aggregates.
- `core/css/Cargo.toml`'s `builtin-adapters` feature (default-on) gates nothing yet — every adapter this crate ships is
  Rust, and the scriptable `.rhai` cascade adapter of `PRD-007` §3.4 lives in `core/runtime/rhai-bindings`, never here.
  `cargo test -p css --no-default-features` therefore already builds and tests exactly the same code as the default
  feature set, which is the `no-<adapter>` proof this crate can offer today; the feature exists so a later phase that
  adds script-facing content has a switch to gate it behind.

---

## Audit

Re-run `cargo test -p css` (conformance is `tests/css_conformance.rs`; determinism is `tests/determinism.rs`),
`cargo test -p css --no-default-features` (item 6's `no-<adapter>` proof), and check `css::PORT_SCHEMA_VERSION` against
the last recorded value (item 7 of the table at the top) when reviewing any change to `ComputedStyle` / `StyledNode` /
`LayoutBox` / `CssError` / a trait signature (items 3/4/7). `just no-engine` additionally proves `core/css` links
neither `engine` nor `rhai`.
