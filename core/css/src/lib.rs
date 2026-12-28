//! # `css` — the style-cascade and layout ports
//!
//! The **policy-heavy** stages of the render pipeline
//! `HtmlStream → DomTree → StyledTree → LayoutBoxTree → DisplayList`
//! (`ADR-0010:114-117`): CSS *parsing* stays native Rust (`PRD-007:11-13`), but
//! *cascade resolution* and *layout* are exposed as replaceable ports so an
//! engine developer can substitute a custom specificity/inheritance resolver or
//! a custom layout algorithm — in Rust or as a `.rhai` adapter driven through
//! `RuntimeEngine` — without touching `core/dom`, `core/graphics`, or any
//! consumer (`PRD-007:12-16`).
//!
//! This crate names no engine type and has no script bridge: the `.rhai`
//! cascade adapter of `PRD-007` §3.4 is `core/runtime/rhai-bindings`' job, the
//! same way making a DOM node scriptable was at roadmap point I1. Its only
//! dependencies are `dom`, `thiserror`, and — for the shared fixed-point units
//! `Au` / `Px` / `Color` / `Opacity` / `Rect` alone (`ADR-0016`) — `graphics`.
//!
//! ## Layout (`ADR-0010` §1)
//!
//! - [`domain`] — the four boundary aggregates ([`DomSnapshot`],
//!   [`StyleSheetSet`], [`StyledTree`], [`LayoutBoxTree`]) plus
//!   [`ViewportConstraints`]; the value objects ([`Length`], [`CssColor`],
//!   [`Identifier`], [`Specificity`], [`SnapshotId`], [`SourceSpan`],
//!   [`AttributeKey`], [`AttributeValue`]); the selector family
//!   ([`SelectorList`], [`ComplexSelector`], [`CompoundSelector`],
//!   [`Combinator`], [`PseudoClass`]); the declaration and media vocabulary
//!   ([`Declaration`], [`MediaQuery`]); the computed-value enums ([`Display`],
//!   [`CssStage`], [`Origin`], [`SnapshotNodeKind`]); and the typed
//!   [`CssError`].
//! - [`application`] — the four ports ([`CascadeResolver`], [`LayoutEngine`],
//!   [`TextMeasurer`], [`NaturalSizes`]), the explicit [`snapshot`] mapping
//!   (`dom::DomTree → DomSnapshot`), selector [`matches`]ing,
//!   [`collect_style_sheets`], and the [`conformance`] suite.
//! - [`infrastructure`] — the hand-written CSS Syntax Level 3 parser
//!   ([`parse_stylesheet`], [`parse_inline_style`], [`tokenize`]), the
//!   placeholder Rust adapters ([`UaCascade`], [`BlockLayout`],
//!   [`MonospaceMetrics`]) that B2/B4 replace, and the port mocks
//!   ([`MockCascadeResolver`] and friends).
//!
//! ## Contract record
//!
//! This crate is the `CascadeResolver` / `LayoutEngine` / `TextMeasurer` /
//! `NaturalSizes` port under the `ADR-0011` Replaceable Port Contract. The
//! boundary aggregates and [`PORT_SCHEMA_VERSION`] **freeze at integration
//! point I3** (end of B4);
//! `docs/architecture/style-cascade-port-contract.md` records the state of all
//! seven items from that point on. A change after the freeze also needs a
//! migration note in `PRD-007`.

#![forbid(unsafe_code)]
// Every fallible function documents its failures through the typed `CssError`
// variant it returns; a prose `# Errors` section on each would restate the
// enum. Same call, same reason, as `core/dom/src/lib.rs:24`.
#![allow(clippy::missing_errors_doc)]

pub mod application;
pub mod domain;
pub mod infrastructure;

/// The observable version of this port's boundary aggregates.
///
/// `ADR-0011` item 3. Bumped on any change a resolver, a layout engine or a
/// producer could notice; **frozen at I3** (end of B4), after which a change
/// also needs a migration note in `PRD-007`. `3` was v0.5 Phase B4: `ComputedStyle`
/// gains `border` / `width` / `height` / `box_sizing` / `text_align` /
/// `white_space` / `flex`, `StyledNode` gains `text` and `intrinsic_size`, and
/// `LayoutBox` is constructed from a `BoxEdges` grouping margin/border/padding
/// instead of a bare margin, plus an `IntrinsicSize`.
///
/// `4` is the v0.5 fonts increment: `ComputedStyle` gains an inherited
/// `font_family` (a [`FontFamilyList`]). A new field a consumer could observe,
/// not a value change — nothing here breaks existing `match` arms. Post-freeze,
/// so `PRD-007` carries the migration note.
///
/// `5` widens the parse surface for the v0.7 CSS work, brought forward for the
/// "unstyled real sites" follow-up: the `background` and `border` **shorthands**
/// are now accepted, each narrowed to the one component this cut can act on
/// (`background` → its colour, `border` → its width). No new `ComputedStyle`
/// field — the same computed values a producer already reads, populated from
/// more inputs. Post-freeze, so `PRD-007` carries the migration note.
///
/// `7` adds visual decorations (`border-style`, `border-color`, `border-radius`, `box-shadow`, `opacity`, `background-*`),
/// advanced typography (`font-weight`, `font-style`, `line-height`, `letter/word-spacing`, `text-decoration*`, `text-transform`, `text-overflow`, `overflow-wrap`, `word-break`),
/// CSS grid layout (`grid-template-*`, `grid-auto-*`, `grid-column*`, `grid-row*`, `grid-area`, `gap*`),
/// and logical properties (`writing-mode`, `direction`, `*-inline*`, `*-block*`) — 84 new properties (49 → 133)
/// and the corresponding `VisualStyle`, `TextAdvanceStyle`, `GridStyle`, `LogicalStyle`
/// sub-aggregates on `ComputedStyle`.
///
/// `8` is the PR #19 review round over schema 7's boundary types: `Display`
/// gains `InlineBlock` and `ListItem`; the closed [`InputType`] vocabulary is
/// new; `TrackList::from_tracks` answers `Option` (it refuses more than
/// `TrackList::CAPACITY` tracks); `text_values::apply` takes the parent's
/// `font-weight`; `VariableError` gains `ExpansionLimit`; custom properties
/// are cascaded (in a side table, outside `ComputedStyle`); and
/// `ComputedStyle` is `Clone` but no longer `Copy` — its grid group sits
/// behind a shared `Arc`, [`ComputedStyle::grid`] lends it as `&GridStyle`,
/// and the `with_*` builders and `inheriting_from` are no longer `const fn`;
/// the public cascade helpers `grid_values::{apply, reset, inherit}` and
/// `logical_values::{apply, apply_with_context}` borrow the style they read
/// instead of taking it by value. The review's second pass, still inside `8`
/// (the PR is unmerged): `ComputedStyle::font_size` is the computed absolute
/// size, `TextDecorationLine::adding` replaces the `with_*(bool)` builders,
/// and [`SUPPORTED_PROPERTIES`] gains four legacy aliases (137). `PRD-007`
/// carries the migration note.
///
/// `9` adds the inherited [`Visibility`] property (`visible`, `hidden`,
/// `collapse` treated as `hidden` outside tables; CSS 2.2 §11.2), expanding
/// [`SUPPORTED_PROPERTIES`] from 137 to 138 (issue #63).
///
/// `10` adds the outline properties (`outline`, `outline-offset`,
/// `outline-color`, `outline-width`, `outline-style`; CSS UI 4 §3),
/// expanding [`SUPPORTED_PROPERTIES`] from 138 to 143 (issue #64).
///
/// `11` is **not additive**: an inline box or a text node gets one
/// [`LayoutBox`] fragment per line it touches instead of one bounding box, so
/// a node may own several boxes ([`LayoutBoxTree::fragments_of`]), and a text
/// fragment carries the [`FragmentText`] layout placed on its line (issue
/// #134). `PRD-007` §6 carries the migration note.
///
/// `12` is additive: `StyledNode::is_body_of_root` (with
/// `NodeRef::is_body_of_root`), the structural fact a layout engine needs to
/// apply CSS Overflow L3 §3.3's body-to-viewport propagation as a used value,
/// and `OverflowStyle::is_scroll_container` (issue #135).
///
/// `13` is **not additive**: `ComputedStyle::initial()` and
/// `Display::default()` answer `Display::Inline` (CSS Display L3 §2) instead
/// of `Block`, and [`StyledTree`] blockifies the root element's display for
/// every resolver (§2.7, `Display::blockified`). An element the UA sheet names
/// no display for is now inline (issue #136). `PRD-007` §6 carries the
/// migration note.
///
/// `14` is additive: [`StyledNode::role`] answers a [`NodeRole`] — a `<br>` is
/// [`NodeRole::LineBreak`], which the inline formatting context ends a line
/// at — and [`StyledTree`] keeps a `<br>` `inline` for every resolver unless
/// its display is `none` (WHATWG HTML §15.3.4, issue #82). `PRD-007` §6
/// carries the migration note.
///
/// `15` is **not additive** (issue #83, ADR-0028): a new [`NaturalSizes`] port
/// tells [`BlockLayout`] (`with_natural_sizes`, default [`NoResources`]) what
/// has become of each replaced element's resource; a replaced box is sized from
/// the author's `width`/`height`, its [`NaturalSize`] and its attribute ratio
/// (CSS 2.1 §10.3.2, §10.6.2), and reports `IntrinsicSize::Natural` once
/// loaded; `StyledNode::intrinsic_size` and `IntrinsicSize::is_pending` are
/// gone, [`StyledNode::is_replaced`] and [`StyledNode::is_atomic_inline`] are
/// new, and `Display::is_atomic_inline` is renamed `is_inline_block`; a
/// replaced element with `display: inline` is an atomic inline, so `ua.css`
/// no longer gives `img`, `video`, `canvas`, `iframe`, `object`, `embed` or
/// `svg` a `display`. `PRD-007` §6 carries the migration note.
///
/// `19` is **not additive**: the initial border width is `medium` (3px)
/// instead of `0`, so `ComputedStyle::initial().border()` and a border
/// shorthand with no width answer 3px even where the style is `none` (layout
/// still uses `0` there). The `border-top` / `-right` / `-bottom` / `-left`
/// shorthands join [`SUPPORTED_PROPERTIES`] (143 to 147), and every border
/// `*-width` property accepts `thin` / `medium` / `thick` (issue #65).
/// `16`–`18` were never published. `PRD-007` §6 carries the migration note.
///
/// `20` changes layout behaviour and removes one method (issue #167):
/// [`BlockLayout`] no longer refuses a box tree nested past 256 levels with
/// [`CssError::Unsupported`]; it lays out any depth, from an explicit stack.
/// `NodeRef::is_foreign_descendant` is removed (issue #249):
/// [`StyledNode::is_foreign_descendant`] answers it without an ancestor walk.
/// `PRD-007` §6 carries the migration note.
///
/// `21` changes layout behaviour and adds [`NodeRole::Text`] (issue #234): a
/// flex container wraps each contiguous run of text in one anonymous item sized
/// by its content, and drops a run of nothing but white space. `PRD-007` §6
/// carries the migration note.
///
/// `22` changes layout behaviour, not signatures (issue #441): a flex item with
/// no size of its own is as large as its content, no flex item shrinks below
/// its automatic minimum unless `min-width` / `min-height` or `overflow` says
/// so, and shrink-to-fit reads intrinsic widths. `PRD-007` §6 carries the
/// migration note.
///
/// `23` changes signatures and layout behaviour (issue #221): `rem` resolves
/// against the root element's `font-size`. Every `resolve_to_au`,
/// `Sizing::resolve`, `font_size_au` and `computed_font_size` takes a
/// [`FontContext`] instead of a bare size, and
/// [`StyledTree::root_font_size`] is new.
/// `PRD-007` §6 carries the migration note.
///
/// `24` changes signatures and layout behaviour (issue #54): margins can be
/// `auto`, so `ComputedStyle::margin` / `with_margin` and the logical margin
/// accessors carry [`Sizing`] sides ([`MarginEdges`]); [`LengthEdges`] is
/// generic over its side's value. Layout applies `min-*` / `max-*`, flex
/// `gap` and `auto` margins. `PRD-007` §6 carries the migration note.
///
/// `25` changes signatures (issue #191): CSS parsing has no nesting ceiling and
/// cannot fail, so [`collect_style_sheets`], [`parse_stylesheet`] and
/// [`parse_inline_style`] return their value without a `Result`. `PRD-007` §6
/// carries the migration note.
///
/// `26` is additive plus one layout change (issue #66): the `flex` and
/// `flex-flow` shorthands and `order` (`FlexStyle::order`) join
/// [`SUPPORTED_PROPERTIES`], 147 to 150, and a percentage `flex-basis` of an
/// indefinite main size now sizes the item from its content. `PRD-007` §6
/// carries the migration note.
///
/// `27` changes what a [`StyledTree`] holds (issue #92): a `<details>` with no
/// `<summary>` has a first child the styled tree made up, whose id no
/// [`DomSnapshot`] node answers to; [`StyledNode::is_generated`] marks it. The
/// other children of a closed `<details>` are `display: none` for every
/// resolver, and its `<summary>` is its first child wherever it is written.
/// `PRD-007` §6 carries the migration note.
///
/// `28` changes a public type and behaviour (issue #464): [`Token::Number`] and
/// [`Token::Dimension`] carry their [`NumericType`], `1.0` and `1e2` are no
/// longer integers, a negative or percentage line width is refused, and a
/// percentage `flex-basis` item is measured without its `height`. `PRD-007` §6
/// carries the migration note.
///
/// `29` adds a variant and changes behaviour (issues #488, #489):
/// [`PseudoClass::Root`] joins the selector cut, a `var()` substitution never
/// merges two tokens into one, and `border-block` / `border-inline` set the
/// style and colour with the width, refusing what `border-top` refuses.
/// `PRD-007` §6 carries the migration note.
///
/// `30` changes behaviour (issue #371): an inline box with no content gets a
/// zero-size [`LayoutBox`] where it sits on its line, so it has a position.
/// Nothing else moves. `PRD-007` §6 carries the migration note.
///
/// `31` changes a port signature and behaviour (issue #56, ADR-0031):
/// [`TextMeasurer::measure`] answers a [`ShapedText`] (runs of glyphs with
/// their face and its metrics) instead of one width, `TextMetrics` is gone,
/// [`ComputedText`] carries family, weight and style, and [`FragmentText`]
/// carries the glyphs layout placed. Layout applies `line-height` with a strut
/// on every line box, `letter-spacing` and `word-spacing`, and no longer
/// collapses or breaks at a no-break space. `PRD-007` §6 carries the migration
/// note.
///
/// `32` changes types and behaviour (issue #57, ADR-0032): [`ShapedRun`] and
/// [`PlacedRun`] carry the `FontSize` they were measured at, [`FragmentText`]
/// its baseline, `FontBackedMeasurer::new` takes no `FontId`, and
/// [`FontFamilyList`] keeps up to 32 full names in shared storage, so
/// [`ComputedText`] and [`FontFamily`] are `Clone`, not `Copy`. Text is measured
/// at its computed size in the face its family, weight, style and characters
/// select. `PRD-007` §6 carries the migration note.
///
/// `33` adds list markers (issue #71): the inherited [`ListStyle`] group
/// (`list-style`, `list-style-type`, `list-style-position`), and
/// [`StyledTree`] gives each list item a generated marker node as its first
/// child, which [`StyledNode::marker`] answers. `PRD-007` §6 carries the migration note.
///
/// `34` (issue #57, decorations): `TextDecoration` colours are a
/// [`ColorOrCurrent`], starting as `currentcolor` — `color`, `with_color` and
/// `parse_text_decoration_color` speak it — and `BorderColor` names the same
/// type. [`font_request`] and `ComputedText::of` let a painter ask for the
/// face a style is measured in.
///
/// `35` changes types and behaviour (issue #56, second part): [`WhiteSpace`]
/// gains `pre-wrap` and `pre-line`, [`NodeRole`] `BreakOpportunity` (`<wbr>`)
/// and `WordBreak` `BreakWord`; [`StyledNode::language`] answers a
/// [`Language`]; `TextTransform::apply` is replaced by [`transform_text`].
/// Lines break by UAX #14 over the text of the whole inline run,
/// `overflow-wrap`, `word-break`, `text-transform` and soft hyphens take
/// effect, and a fragment holds its text as transformed. `PRD-007` §6 carries
/// the migration note.
///
/// `36` adds the `font` shorthand and the absolute size keywords of
/// `font-size` (issue #67): [`SUPPORTED_PROPERTIES`] gains `font`, and the new
/// [`SystemFonts`] port answers its system font keywords, `sans-serif` at
/// `16px` ([`DefaultSystemFonts`]) unless [`UaCascade::with_system_fonts`]
/// says otherwise. A `font-family` list with an empty entry is now refused.
/// `PRD-007` §6 carries the migration note.
///
/// `37` changes behaviour only (issue #57, ellipsis): under `text-overflow:
/// ellipsis` a block container may own a text fragment, and what was removed
/// from its lines has empty boxes. `PRD-007` §6 carries the migration note.
pub const PORT_SCHEMA_VERSION: u32 = 37;

/// The CSS properties this crate can parse and resolve to a computed value.
///
/// The single canonical registry: the parser **drops** a declaration whose
/// property is not on this list (with a [`ParseNote`]), and
/// `infrastructure/cascade/values.rs` applies exactly these.
/// `core/css/tests/manifest_runner.rs` asserts this list, the `## Properties`
/// table of `core/css/tests/data/MANIFEST.md`, and what [`parse_stylesheet`]
/// actually accepts all agree — in every direction.
///
/// Jumped from 14 to 33 in v0.5 B4, 34 in the fonts increment, 36 in the
/// "unstyled real sites" follow-up, 49 in v0.5 P1, 133 in v0.5 P2
/// (visual, typography, grid, logical properties), 137 in the PR #19
/// review round (the legacy aliases `word-wrap`, `grid-gap`, `grid-row-gap`
/// and `grid-column-gap`, which real sites still write), 138 in the
/// issue #63 increment (`visibility`), and 143 in the issue #64 increment
/// (`outline`, `outline-offset`, `outline-color`, `outline-width`,
/// `outline-style`), and 147 in the issue #65 increment (`border-top`,
/// `border-right`, `border-bottom`, `border-left`), and 150 in the issue #66
/// increment (`flex`, `flex-flow`, `order`), and 153 in the issue #71 increment
/// (`list-style`, `list-style-type`, `list-style-position`).
pub const SUPPORTED_PROPERTIES: [&str; 154] = [
    "display",
    "color",
    "background-color",
    "background",
    "border",
    "border-top",
    "border-right",
    "border-bottom",
    "border-left",
    "margin",
    "margin-top",
    "margin-right",
    "margin-bottom",
    "margin-left",
    "padding",
    "padding-top",
    "padding-right",
    "padding-bottom",
    "padding-left",
    "font",
    "font-size",
    "font-family",
    "border-width",
    "border-top-width",
    "border-right-width",
    "border-bottom-width",
    "border-left-width",
    "width",
    "height",
    "box-sizing",
    "text-align",
    "white-space",
    "flex-direction",
    "flex-wrap",
    "justify-content",
    "align-items",
    "align-content",
    "align-self",
    "flex-grow",
    "flex-shrink",
    "flex-basis",
    "flex",
    "flex-flow",
    "order",
    "position",
    "top",
    "right",
    "bottom",
    "left",
    "z-index",
    "min-width",
    "max-width",
    "min-height",
    "max-height",
    "overflow",
    "overflow-x",
    "overflow-y",
    "border-style",
    "border-top-style",
    "border-right-style",
    "border-bottom-style",
    "border-left-style",
    "border-color",
    "border-top-color",
    "border-right-color",
    "border-bottom-color",
    "border-left-color",
    "border-radius",
    "border-top-left-radius",
    "border-top-right-radius",
    "border-bottom-right-radius",
    "border-bottom-left-radius",
    "box-shadow",
    "opacity",
    "background-image",
    "background-position",
    "background-size",
    "background-repeat",
    "font-weight",
    "font-style",
    "line-height",
    "letter-spacing",
    "word-spacing",
    "text-decoration",
    "text-decoration-line",
    "text-decoration-color",
    "text-decoration-style",
    "text-transform",
    "text-overflow",
    "overflow-wrap",
    "word-wrap",
    "word-break",
    "grid-template-columns",
    "grid-template-rows",
    "grid-template-areas",
    "grid-auto-columns",
    "grid-auto-rows",
    "grid-auto-flow",
    "grid-column",
    "grid-column-start",
    "grid-column-end",
    "grid-row",
    "grid-row-start",
    "grid-row-end",
    "grid-area",
    "gap",
    "row-gap",
    "column-gap",
    "grid-gap",
    "grid-row-gap",
    "grid-column-gap",
    "writing-mode",
    "direction",
    "inline-size",
    "block-size",
    "min-inline-size",
    "min-block-size",
    "max-inline-size",
    "max-block-size",
    "margin-inline",
    "margin-inline-start",
    "margin-inline-end",
    "margin-block",
    "margin-block-start",
    "margin-block-end",
    "padding-inline",
    "padding-inline-start",
    "padding-inline-end",
    "padding-block",
    "padding-block-start",
    "padding-block-end",
    "border-inline",
    "border-inline-width",
    "border-inline-start-width",
    "border-inline-end-width",
    "border-block",
    "border-block-width",
    "border-block-start-width",
    "border-block-end-width",
    "inset-inline",
    "inset-inline-start",
    "inset-inline-end",
    "inset-block",
    "inset-block-start",
    "inset-block-end",
    "visibility",
    "outline",
    "outline-offset",
    "outline-color",
    "outline-width",
    "outline-style",
    "list-style",
    "list-style-type",
    "list-style-position",
];

/// The selector and `@media` forms this crate parses and matches against a
/// [`DomSnapshot`] — the "Dentro" column of `relatório §2.8:342-345`, verbatim.
///
/// Written in the `E` / `F` element notation the CSS specifications use, so one
/// entry names one grammatical form rather than one example. Everything outside
/// this list is **refused** by the parser, never accepted and ignored;
/// `core/css/tests/manifest_runner.rs` proves both halves of that sentence.
pub const SUPPORTED_SELECTORS: [&str; 20] = [
    "E",
    "*",
    ".class",
    "#id",
    "[attr]",
    "[attr=value]",
    "E, F",
    "E F",
    "E > F",
    "E + F",
    "E ~ F",
    ":hover",
    ":active",
    ":focus",
    ":first-child",
    ":last-child",
    ":nth-child()",
    ":root",
    "@media (min-width)",
    "@media (max-width)",
];

pub use application::collect_sheets::collect_style_sheets;
pub use application::conformance;
pub use application::matching::{matches, strongest_match};
pub use application::ports::{
    CascadeResolver, LayoutEngine, NaturalSizes, SystemFonts, TextMeasurer,
};
pub use application::snapshot::snapshot;
pub use domain::color::{ColorOrCurrent, CssColor, ParseColorError};
pub use domain::computed::display::ParseDisplayError;
pub use domain::computed::outline::ParseOutlineStyleError;
pub use domain::computed::style::INITIAL_FONT_SIZE;
pub use domain::computed::{
    ComputedStyle, Display, FamilyName, FontFamily, FontFamilyList, GenericFamily, IntrinsicSize,
    LengthEdges, ListStyle, ListStylePosition, ListStyleType, MarginEdges, Outline, OutlineStyle,
    Overflow, OverflowStyle, PositionStyle, PositionType, Sizing, SizingConstraints, Visibility,
    ZIndex,
};
pub use domain::declaration::{Declaration, DeclarationBlock, DeclarationValue, Importance};
pub use domain::dom_snapshot::{
    AttributeKey, AttributeList, AttributeValue, ChildIds, DomSnapshot, NodeRef, SnapshotId,
    SnapshotNodeKind,
};
pub use domain::error::{CssError, CssStage, SourceSpan};
pub use domain::font_context::{ElementFontSize, FontContext, RootFontSize};
pub use domain::identifier::Identifier;
pub use domain::input_type::InputType;
pub use domain::language::Language;
pub use domain::layout_box_tree::{EdgeSizes, FragmentText, LayoutBox, LayoutBoxTree, PlacedRun};
pub use domain::length::Length;
pub use domain::list_marker::{MarkerKind, MarkerShape};
pub use domain::media::{MediaCondition, MediaFeature, MediaQuery};
pub use domain::node_role::NodeRole;
pub use domain::parse_notes::{ParseNote, ParseNotes};
pub use domain::replaced::{NaturalSize, ReplacedResource};
pub use domain::selector::{
    AttributeMatch, AttributeSelector, AttributeSelectors, Combinator, ComplexSelector,
    CompoundSelector, IdentifierList, NthFormula, PseudoClass, PseudoClasses, SelectorList,
    SelectorStep, TypeSelector,
};
pub use domain::specificity::Specificity;
pub use domain::styled_tree::{StyledNode, StyledTree};
pub use domain::stylesheet_set::{InlineStyles, Origin, StyleRule, StyleSheetSet};
pub use domain::system_font::{SystemFont, SystemFontStyle};
pub use domain::text::{ComputedText, ShapedGlyph, ShapedRun, ShapedText, TextRun};
pub use domain::viewport::ViewportConstraints;
pub use infrastructure::cascade::UaCascade;
pub use infrastructure::default_system_fonts::DefaultSystemFonts;
pub use infrastructure::font_backed_measurer::{FontBackedMeasurer, font_request};
pub use infrastructure::layout::{BlockLayout, transform_text};
pub use infrastructure::mock::{MockCascadeResolver, MockLayoutEngine, MockTextMeasurer};
pub use infrastructure::no_resources::NoResources;
pub use infrastructure::parser::{
    NumericType, SpannedToken, Token, TokenStream, parse_inline_style, parse_media_attribute,
    parse_stylesheet, tokenize,
};
pub use infrastructure::text_metrics::MonospaceMetrics;
