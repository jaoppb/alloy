# `core/css` support manifest

The declared cut of `docs/reports/IMPLEMENTACAO-DETALHADA-V0-5.md` §2.8, property by property and selector by selector —
plus the handful of tokens brought forward from the v0.7 CSS widening, marked `ddg` in the `since` column and recorded
in `docs/requirements/PRD-007-*.md` §6. Everything **not** listed here is refused by the parser and recorded as a
`ParseNote` — never accepted and silently ignored, which is the shrinkage this file exists to prevent (§2.8:350-354).

`core/css/tests/manifest_runner.rs` checks three things and fails loudly on any of them:

1. this file and `css::SUPPORTED_PROPERTIES` / `css::SUPPORTED_SELECTORS` name the same sets, **in both directions**;
2. every listed token has a probe that the parser really accepts, and — for a property — that really changes the
   computed style the cascade produces;
3. a battery of forms declared **out** is really refused, each with a note.

There is **no bless path**: this file is hand-maintained, because the `notes` column carries reasons no generator can
invent. A new supported token means editing the registry in `core/css/src/lib.rs`, this table, and the probe table in
the runner — all three, or CI is red.

`since` is the phase of `~/.claude/plans/…-fancy-dijkstra.md` that landed the token; `ddg` marks a token brought forward
from v0.7 for the "unstyled real sites" follow-up (`docs/reports/DIAGNOSTICO-JANELA-BRANCA-WAYLAND.md` §3).

## Properties

The CSS properties the parser accepts inside a declaration block and the cascade resolves to a computed value. A
declaration naming anything else is dropped on its own, with a note, leaving the rest of its rule intact.

| token                        | since | notes                                                                                                                                                                                      |
| ---------------------------- | ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `display`                    | B1    | `none` / `block` / `inline` / `flex` (B4) / `inline-block` (atomic; shrink-to-fit by measuring layout; baseline = bottom margin edge) / `list-item` (a `block` with a marker)                |
| `color`                      | B1    | inherited; `#rgb`, `#rrggbb`, the 17 basic colour names, and `rgb()` / `rgba()` (B2)                                                                                                       |
| `background-color`           | B1    | not inherited; same value grammar as `color`                                                                                                                                               |
| `background`                 | ddg   | shorthand narrowed to the background **colour**; `url()`, gradients, position/size/repeat scanned past, `none` clears; the image is not fetched (v0.7)                                     |
| `margin`                     | B1    | the 1–4 component shorthand (CSS Box Model §8.3); a component may be `auto` (see "Auto margins" below) |
| `margin-top`                 | B1    | longhand; overwrites only its own side                                                                                                                                                     |
| `margin-right`               | B1    | longhand                                                                                                                                                                                   |
| `margin-bottom`              | B1    | longhand                                                                                                                                                                                   |
| `margin-left`                | B1    | longhand                                                                                                                                                                                   |
| `padding`                    | B1    | the 1–4 component shorthand                                                                                                                                                                |
| `padding-top`                | B1    | longhand                                                                                                                                                                                   |
| `padding-right`              | B1    | longhand                                                                                                                                                                                   |
| `padding-bottom`             | B1    | longhand                                                                                                                                                                                   |
| `padding-left`               | B1    | longhand                                                                                                                                                                                   |
| `font-size`                  | B1    | inherited; `px` / `em` / `rem` / `%` / `pt`, and the unitless `0`; `rem` reads the root element's size                                                                                                                          |
| `font-family`                | fonts | inherited; comma list of quoted / bare names and `serif` / `sans-serif` / `monospace` — see the font simplifications below                                                                 |
| `border-width`               | B4    | the 1–4 component shorthand; lengths or `thin` / `medium` / `thick`, as every border `*-width` property                                                                                     |
| `border`                     | ddg   | shorthand setting width, style and colour; omitted style defaults to `none`, omitted colour to `currentColor` (see border simplifications)                                                  |
| `border-top` | #65 | `border`'s grammar, setting the top side only |
| `border-right` | #65 | `border`'s grammar, setting the right side only |
| `border-bottom` | #65 | `border`'s grammar, setting the bottom side only |
| `border-left` | #65 | `border`'s grammar, setting the left side only |
| `width`                      | B4    | `Sizing::Auto` or a `Length`; the flow content width when auto                                                                                                                             |
| `height`                     | B4    | `Sizing::Auto` or a `Length`; a `%` against an indefinite container computes to auto                                                                                                       |
| `box-sizing`                 | B4    | `content-box` (initial) / `border-box` (CSS Box Sizing L3 §5)                                                                                                                              |
| `text-align`                 | B4    | inherited; `left` (initial) / `right` / `center` / `justify`                                                                                                                               |
| `white-space`                | B4    | inherited; `normal` (initial) / `pre` / `nowrap`                                                                                                                                       |
| `border-top-width`           | B4    | longhand; overwrites only its own side                                                                                                                                                     |
| `border-right-width`         | B4    | longhand                                                                                                                                                                                   |
| `border-bottom-width`        | B4    | longhand                                                                                                                                                                                   |
| `border-left-width`          | B4    | longhand                                                                                                                                                                                   |
| `flex-direction`             | B4    | `row` (initial) / `row-reverse` / `column` / `column-reverse`                                                                                                                              |
| `flex-wrap`                  | B4    | `nowrap` (initial) / `wrap` / `wrap-reverse` — see the Flexbox simplifications below                                                                                                       |
| `justify-content`            | B4    | `flex-start` (initial) / `flex-end` / `center` / `space-between` / `space-around` / `space-evenly`                                                                                         |
| `align-items`                | B4    | `stretch` (initial) / `flex-start` / `flex-end` / `center` / `baseline`                                                                                                                    |
| `align-content`              | B4    | `stretch` (initial) / `flex-start` / `flex-end` / `center` / `space-between` / `space-around`                                                                                              |
| `align-self`                 | B4    | `auto` (initial, defers to `align-items`) / same keywords as `align-items`                                                                                                                 |
| `flex-grow`                  | B4    | a non-negative number; initial `0`                                                                                                                                                         |
| `flex-shrink`                | B4    | a non-negative number; initial `1`                                                                                                                                                         |
| `flex-basis`                 | B4    | `auto` (initial) or a `Sizing` length/percentage                                                                                                                                           |
| `flex`                       | v0.7  | `none` / `auto` / `[<grow> <shrink>? \|\| <basis>]`; omitted factors are `1`, an omitted basis `0%`; `content` is refused (CSS Flexbox L1 §7.1.1) |
| `flex-flow`                  | v0.7  | `flex-direction` and `flex-wrap` in either order (§5.3) |
| `order`                      | v0.7  | an integer; initial `0`; lays out, paints and hit-tests in order-modified document order (§5.4) |
| `position`                   | P1    | `static` (initial) / `relative` / `absolute` / `fixed` / `sticky` (CSS Positioned Layout L3 §2)                                                                                            |
| `top`                        | P1    | `auto` (initial) or a `Sizing` length/percentage                                                                                                                                           |
| `right`                      | P1    | `auto` (initial) or a `Sizing` length/percentage                                                                                                                                           |
| `bottom`                     | P1    | `auto` (initial) or a `Sizing` length/percentage                                                                                                                                           |
| `left`                       | P1    | `auto` (initial) or a `Sizing` length/percentage                                                                                                                                           |
| `z-index`                    | P1    | `auto` (initial) or an integer level                                                                                                                                                       |
| `min-width`                  | P1    | `auto` (initial) or a `Sizing` length/percentage; clamps blocks, inline-blocks, replaced boxes and flex items (CSS 2.2 §10.4) |
| `max-width`                  | P1    | `auto`/`none` (initial) or a `Sizing` length/percentage; as `min-width`, which wins over it |
| `min-height`                 | P1    | `auto` (initial) or a `Sizing` length/percentage (CSS 2.2 §10.7); a percentage is ignored, outside flex items of a `column` of definite height (#195) |
| `max-height`                 | P1    | `auto`/`none` (initial) or a `Sizing` length/percentage; as `min-height`, which wins over it |
| `overflow`                   | P1    | 1–2 component shorthand (`visible`, `hidden`, `clip`, `scroll`, `auto`)                                                                                                                    |
| `overflow-x`                 | P1    | `visible` (initial) / `hidden` / `clip` / `scroll` / `auto`                                                                                                                                |
| `overflow-y`                 | P1    | `visible` (initial) / `hidden` / `clip` / `scroll` / `auto`                                                                                                                                |
| `border-style`               | P2    | 1–4 value shorthand (`none`, `solid`, `dashed`, `dotted`, `double`, etc.)                                                                                                                  |
| `border-top-style`           | P2    | longhand                                                                                                                                                                                   |
| `border-right-style`         | P2    | longhand                                                                                                                                                                                   |
| `border-bottom-style`        | P2    | longhand                                                                                                                                                                                   |
| `border-left-style`          | P2    | longhand                                                                                                                                                                                   |
| `border-color`               | P2    | 1–4 value shorthand (`#rgb`, `#rrggbb`, named colours)                                                                                                                                     |
| `border-top-color`           | P2    | longhand                                                                                                                                                                                   |
| `border-right-color`         | P2    | longhand                                                                                                                                                                                   |
| `border-bottom-color`        | P2    | longhand                                                                                                                                                                                   |
| `border-left-color`          | P2    | longhand                                                                                                                                                                                   |
| `border-radius`              | P2    | 1–4 corner shorthand                                                                                                                                                                       |
| `border-top-left-radius`     | P2    | longhand corner radius                                                                                                                                                                     |
| `border-top-right-radius`    | P2    | longhand corner radius                                                                                                                                                                     |
| `border-bottom-right-radius` | P2    | longhand corner radius                                                                                                                                                                     |
| `border-bottom-left-radius`  | P2    | longhand corner radius                                                                                                                                                                     |
| `box-shadow`                 | P2    | offsets, blur, spread, colour, inset                                                                                                                                                       |
| `opacity`                    | P2    | clamped `0.0`..`1.0`                                                                                                                                                                       |
| `background-image`           | P2    | `none` or `url(...)`                                                                                                                                                                       |
| `background-position`        | P2    | keywords, lengths, percentages                                                                                                                                                             |
| `background-size`            | P2    | `auto`, `cover`, `contain`, explicit                                                                                                                                                       |
| `background-repeat`          | P2    | `repeat`, `no-repeat`, `repeat-x`, `repeat-y`                                                                                                                                              |
| `font-weight`                | P2    | `normal` (400), `bold` (700), numeric weights, `bolder`, `lighter`                                                                                                                         |
| `font-style`                 | P2    | `normal`, `italic`, `oblique`                                                                                                                                                              |
| `line-height`                | P2    | `normal`, lengths, unitless factor, percentages                                                                                                                                            |
| `letter-spacing`             | P2    | `normal` or lengths                                                                                                                                                                        |
| `word-spacing`               | P2    | `normal` or lengths                                                                                                                                                                        |
| `text-decoration`            | P2    | shorthand combining line, style, and colour                                                                                                                                                |
| `text-decoration-line`       | P2    | `none`, `underline`, `overline`, `line-through`                                                                                                                                            |
| `text-decoration-color`      | P2    | decoration colour                                                                                                                                                                          |
| `text-decoration-style`      | P2    | `solid`, `double`, `dotted`, `dashed`, `wavy`                                                                                                                                              |
| `text-transform`             | P2    | `none`, `capitalize`, `uppercase`, `lowercase`                                                                                                                                             |
| `text-overflow`              | P2    | `clip`, `ellipsis`                                                                                                                                                                         |
| `overflow-wrap`              | P2    | `normal`, `break-word`, `anywhere`                                                                                                                                                         |
| `word-wrap`                  | P2    | legacy alias of `overflow-wrap`                                                                                                                                                            |
| `word-break`                 | P2    | `normal`, `break-all`, `keep-all`                                                                                                                                                          |
| `grid-template-columns`      | P2    | track sizing (`px`, `%`, `fr`, `auto`, `minmax()`, `repeat()`)                                                                                                                             |
| `grid-template-rows`         | P2    | track sizing                                                                                                                                                                               |
| `grid-template-areas`        | P2    | named area rectangles                                                                                                                                                                      |
| `grid-auto-columns`          | P2    | implicit track sizing                                                                                                                                                                      |
| `grid-auto-rows`             | P2    | implicit track sizing                                                                                                                                                                      |
| `grid-auto-flow`             | P2    | `row`, `column`, `dense`, etc.                                                                                                                                                             |
| `grid-column`                | P2    | line placement shorthand                                                                                                                                                                   |
| `grid-column-start`          | P2    | line index or span                                                                                                                                                                         |
| `grid-column-end`            | P2    | line index or span                                                                                                                                                                         |
| `grid-row`                   | P2    | line placement shorthand                                                                                                                                                                   |
| `grid-row-start`             | P2    | line index or span                                                                                                                                                                         |
| `grid-row-end`               | P2    | line index or span                                                                                                                                                                         |
| `grid-area`                  | P2    | area placement shorthand                                                                                                                                                                   |
| `gap`                        | P2    | row and column gutters shorthand, applied to flex containers (CSS Box Alignment L3 §8) |
| `row-gap`                    | P2    | row gutter, applied to flex containers |
| `column-gap`                 | P2    | column gutter, applied to flex containers |
| `grid-gap`                   | P2    | legacy alias of `gap`                                                                                                                                                                      |
| `grid-row-gap`               | P2    | legacy alias of `row-gap`                                                                                                                                                                  |
| `grid-column-gap`            | P2    | legacy alias of `column-gap`                                                                                                                                                               |
| `writing-mode`               | P2    | `horizontal-tb`, `vertical-rl`, `vertical-lr`                                                                                                                                              |
| `direction`                  | P2    | `ltr`, `rtl`                                                                                                                                                                               |
| `inline-size`                | P2    | logical sizing mapped to physical axis                                                                                                                                                     |
| `block-size`                 | P2    | logical sizing mapped to physical axis                                                                                                                                                     |
| `min-inline-size`            | P2    | logical min constraint                                                                                                                                                                     |
| `min-block-size`             | P2    | logical min constraint                                                                                                                                                                     |
| `max-inline-size`            | P2    | logical max constraint                                                                                                                                                                     |
| `max-block-size`             | P2    | logical max constraint                                                                                                                                                                     |
| `margin-inline`              | P2    | logical margin shorthand                                                                                                                                                                   |
| `margin-inline-start`        | P2    | logical margin                                                                                                                                                                             |
| `margin-inline-end`          | P2    | logical margin                                                                                                                                                                             |
| `margin-block`               | P2    | logical margin shorthand                                                                                                                                                                   |
| `margin-block-start`         | P2    | logical margin                                                                                                                                                                             |
| `margin-block-end`           | P2    | logical margin                                                                                                                                                                             |
| `padding-inline`             | P2    | logical padding shorthand                                                                                                                                                                  |
| `padding-inline-start`       | P2    | logical padding                                                                                                                                                                            |
| `padding-inline-end`         | P2    | logical padding                                                                                                                                                                            |
| `padding-block`              | P2    | logical padding shorthand                                                                                                                                                                  |
| `padding-block-start`        | P2    | logical padding                                                                                                                                                                            |
| `padding-block-end`          | P2    | logical padding                                                                                                                                                                            |
| `border-inline`              | P2    | logical border shorthand                                                                                                                                                                   |
| `border-inline-width`        | P2    | logical border width shorthand                                                                                                                                                             |
| `border-inline-start-width`  | P2    | logical border width                                                                                                                                                                       |
| `border-inline-end-width`    | P2    | logical border width                                                                                                                                                                       |
| `border-block`               | P2    | logical border shorthand                                                                                                                                                                   |
| `border-block-width`         | P2    | logical border width shorthand                                                                                                                                                             |
| `border-block-start-width`   | P2    | logical border width                                                                                                                                                                       |
| `border-block-end-width`     | P2    | logical border width                                                                                                                                                                       |
| `inset-inline`               | P2    | logical insets shorthand                                                                                                                                                                   |
| `inset-inline-start`         | P2    | logical inset                                                                                                                                                                              |
| `inset-inline-end`           | P2    | logical inset                                                                                                                                                                              |
| `inset-block`                | P2    | logical insets shorthand                                                                                                                                                                   |
| `inset-block-start`          | P2    | logical inset                                                                                                                                                                              |
| `inset-block-end`            | P2    | logical inset                                                                                                                                                                              |
| `visibility`                 | ddg   | inherited; `visible` (initial) / `hidden` / `collapse` (treated as `hidden` outside tables; CSS 2.2 §11.2)                                                                                |
| `outline`                    | ddg   | shorthand; `outline-color`, `outline-style`, `outline-width` (CSS UI 4 §3)                                                                                                                 |
| `outline-offset`             | ddg   | non-inherited; `<length>` distance from border edge (CSS UI 4 §3.4)                                                                                                                        |
| `outline-color`              | ddg   | non-inherited; `<color>` (CSS UI 4 §3.1)                                                                                                                                                   |
| `outline-width`              | ddg   | non-inherited; `<length>` or `thin` / `medium` / `thick` (CSS UI 4 §3.2)                                                                                                                   |
| `outline-style`              | ddg   | non-inherited; `none` (initial) / `auto` / `solid` / etc. (CSS UI 4 §3.3)                                                                                                                 |
| `list-style`                 | #71   | shorthand: type, position and `none`; `list-style-image` is refused, so a `url()` drops the declaration (CSS Lists L3 §3) |
| `list-style-type`            | #71   | inherited; `disc` (initial) / `circle` / `square` / `disclosure-open` / `disclosure-closed` / `decimal` / `decimal-leading-zero` / `lower-alpha` / `upper-alpha` (`-latin`) / `lower-roman` / `upper-roman` / `lower-greek` / `none` / a string; any other counter style shows as `decimal` |
| `list-style-position`        | #71   | inherited; `outside` (initial) / `inside` |

Every property above also accepts the CSS-wide keywords `initial` and `inherit` (B2, CSS Cascade L4 §7.1): `initial`
resets to the value `ComputedStyle::initial()` gives it, `inherit` copies the parent's computed value even for a
property that does not normally inherit. `unset` and `revert` are not recognised.

Declared **out** for v0.5, and refused with a note: `float`, `clear`, and every other property. (`background` and
`border` are now **in**, narrowed to one component each — see the rows above and `PORT_SCHEMA_VERSION = 5`; the
`background`/`border` _longhands_ other than `-width` stay out.) `!important` is parsed, preserved on the declaration,
**and** wins the cascade as of B2 (`plano:435-443`): CSS Cascade L4 §4.2's origin/importance ordering, `User` origin
included by construction even though nothing sources it yet.

### Flexbox simplifications (B4)

The Flexbox algorithm (`core/css/src/infrastructure/layout/flex.rs`) is deliberately not the full CSS Flexbox L1 §9
algorithm. Four cuts, each pre-approved by the v0.5 B4 handoff as an explicit relief valve rather than a silent
shrinkage:

| gap                                                                                                    | behaviour instead                                                                                                                                                                  | tracked for |
| ------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- |
| multi-line wrapping of a `column` container with an auto main size                                     | `flex-wrap: wrap` / `wrap-reverse` only break lines when the main axis has a **definite** size to overflow against; an auto-sized `column` container never wraps                   | v0.7        |
| `wrap-reverse` also reverses the paint order of the lines | overlapping items of different lines paint last line first | v0.7 |
| no first-baseline-of-line algorithm                                                                    | `align-items: baseline` / `align-self: baseline` behave like `flex-start`                                                                                                          | v0.7        |
| intrinsic widths of a flex container are not the full flex-fraction algorithm (CSS Flexbox L1 §9.9) | a row adds up its items' widths (a wrapping row takes its widest item at min-content), a column takes the widest; a percentage `width` counts as `auto` and percentage edges as zero | v0.7 |

### Auto margins and min/max sizes

Block-level boxes in normal flow share the free width between `auto` side margins (CSS 2.2 §10.3.3), a vertical `auto`
margin is zero there (§10.6.3), and flex items take free space on both axes (CSS Flexbox L1 §8.1). `min-*` / `max-*`
clamp used sizes, keeping a replaced box's ratio where it can (§10.4).

| gap                                                                  | behaviour instead                                                            | tracked for |
| -------------------------------------------------------------------- | ---------------------------------------------------------------------------- | ----------- |
| the used value of a flex item's `auto` margin in the layout box      | the item is placed by it, but `LayoutBox::margin` reports 0                  | v0.7        |
| an over-constrained box in an `rtl` containing block (§10.3.3)       | as in `ltr`: it overflows to the right                                       | v0.7        |
| percentage `min-height` / `max-height`, against a definite height too | ignored; flex items in a `column` of definite height do resolve them        | #195        |
| percentages inside a height that only `min-height` / `max-height`, or the flexing of an outer `column` with no definite height, gave a flex container | they resolve against it, although CSS Flexbox L1 §9.8 treats it as indefinite; `flex: 1` there splits the height instead of following the content | #484 |

### Inline formatting simplifications

The inline formatting context (`core/css/src/infrastructure/layout/inline.rs`) gives an inline box or a text node one
fragment per line it touches (#134); a text fragment carries the text on its line, which is what paint draws. A
block-level box inside an inline box splits the run around it (CSS 2.1 §9.2.1.1, #135). A `<br>` (`NodeRole::LineBreak`,
kept inline-level unless `display: none`) ends its line, and holds a strut-high empty line when nothing else is on it
(#82).

| gap                                                                                                                                                                   | behaviour instead                                                                                                                                                                | tracked for |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- |
| an inline box's own `margin`, `border` and `padding` (CSS 2.1 §10.3.1, §10.6.1)                                                                                       | an inline box's fragments are the bounds of its content; its edges are not laid out                                                                                              | v0.7        |
| a `<br>` that is a flex item (WHATWG HTML §15.3.4)                                                                                                                    | blockified like any empty inline: an empty item, no break                                                                                                                        | v0.7        |
| grapheme clusters for `letter-spacing` (UAX #29) | a letter keeps only the combining marks of the general blocks, joiners, variation selectors and emoji modifiers; other scripts' marks are spaced as letters | #56 |
| line breaking beyond spaces and hyphens (UAX #14) | a word, also one split across elements, breaks only after a hyphen | #56 |

### Font simplifications (fonts increment, issue #57)

`font-family` is shared storage in `ComputedStyle` (`core/css/src/domain/computed/font.rs`), so inheriting it copies a
pointer. Text is measured and painted at its computed size in an installed face chosen as CSS Fonts 4 §5.2 says. The
limits and cuts, silent (the value is parsed only at cascade time, which has no `ParseNote` channel):

| gap                                                              | behaviour instead                                                                                                      | tracked for |
| ---------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | ----------- |
| the list has no length limit in CSS                              | at most `FontFamilyList::CAPACITY` (32) families are kept; a generic past them takes the last place                    | —           |
| a family name has no length limit in CSS                         | a name longer than `FamilyName::MAXIMUM_BYTES` (256) is skipped                                                        | —           |
| `font-size` has no upper limit                                   | text is measured and painted at 10,000px at most; boxes and `em` lengths keep the computed size                        | —           |
| faces synthesized for a missing bold or italic (CSS Fonts 4 §5.2) | never faked: the closest installed face of the family is used                                                          | —           |
| `system-ui`, `ui-monospace`, `cursive`, `fantasy`, vendor names  | treated as names that are not installed                                                                                | v0.7        |
| fallback by grapheme cluster                                     | a face is chosen per character                                                                                         | #56         |
| colour-bitmap fonts (emoji)                                      | only faces with outlines are indexed                                                                                   | —           |
| variable axes other than `wght`                                  | left at their default; `wght` is rounded to a multiple of 100                                                          | —           |

### Text decoration simplifications (issue #57)

The lines are drawn by `alloy`, under, over and through the text of each fragment (CSS Text Decoration L3 §2).

| CSS says                                                             | This engine does                                                                             | When |
| -------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- | ---- |
| the line also crosses the margins, borders and padding of inline boxes inside the decorating box | it covers text fragments only, so it breaks there                  | —    |
| `text-decoration-skip-ink: auto`                                     | lines run through descenders                                                                 | —    |
| `text-decoration-thickness`, `text-underline-offset` and `-position` | not supported: the face's metrics decide                                                     | —    |
| every decorating box draws its lines                                 | at most 32 per fragment, the outermost                                                       | —    |
| the line's shape in each style is the UA's                           | rectangles; a line of one fragment needing more than 4,096 of them is solid                  | —    |
| decorations do not reach out-of-flow boxes                           | `absolute` and `fixed` are left out; there are no floats                                     | —    |

### Grid storage caps

The grid computed values (`core/css/src/domain/computed/grid/`) are `Copy` and fixed-capacity, so a `GridStyle` is one
flat value; `ComputedStyle` keeps it behind a shared `Arc` that stays empty while every grid property is `initial`, so
the caps cost nothing on a node that sets no grid property. Unlike the font cuts, exceeding a cap
**refuses the whole declaration** (the previous value stands) and the cascade parser emits a `tracing::warn!` — a
truncated track list or area map would lay out a different grid, which is worse than no grid. Names are case-sensitive
`<custom-ident>`s (CSS Values 4 §4.2): `Nav` and `nav` are two areas.

| gap                                                       | behaviour instead                                                                              | tracked for |
| --------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ----------- |
| a track list has no length limit in CSS                   | more than `TrackList::CAPACITY` (16) tracks, after `repeat()` expansion, is refused            | v0.7        |
| `grid-template-areas` has no cell limit in CSS            | more than `GridTemplateAreas::CAPACITY` (64) cells is refused                                  | v0.7        |
| area and line names have no length limit in CSS           | a name longer than `GridAreaName::CAPACITY` / `GridLineName::CAPACITY` (32) bytes is refused   | v0.7        |
| `repeat()` takes `auto-fill` / `auto-fit` and named lines | only an integer count and plain track sizes; a nested `repeat()` is invalid CSS and is refused | v0.7        |

`box-shadow` follows the same rule: more than `BoxShadowList::CAPACITY` (4) shadows is refused with a warning, never
truncated.

### Border simplifications

The `border-style` keywords `dashed`, `dotted`, `double`, `groove`, `ridge`, `inset`, and `outset` are parsed and stored
in the domain model (`core/css/src/domain/computed/visual/border_style.rs`), but are rendered as solid rectangles by the
software rasterizer (`alloy/src/application/paint.rs`).

| gap                                                               | behaviour instead                                                                                                                                                        | tracked for |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------- |
| stroke pattern rasterization (`dashed`, `dotted`, `double`, etc.) | rendered as solid filled rectangles                                                                                                                                      | v0.7        |

### Overflow simplifications

| gap | behaviour instead |
| --- | --- |
| scrolling a scroll container (`overflow: scroll` / `auto`) | the box clips as with `hidden`: no scrollbar, nothing scrolls inside it |

### Custom properties

Custom properties (`--*`, CSS Variables L1) are the one deliberate exception to "everything not listed is refused": the
set of names is open by definition, so the parser accepts any valid `--name` (case preserved — `--C` and `--c` are two
properties) **without** an entry in the table above or in `css::SUPPORTED_PROPERTIES`, and `manifest_runner.rs` has no
probe for them. They are cascaded per element outside `ComputedStyle` and feed `var()` in any listed property; a `var()`
that cannot be substituted (undefined without a fallback, a cycle, more than 64 KiB of output, a value over 128 KiB)
makes its declaration invalid at computed-value time, i.e. `unset`. The full rules are in
`docs/architecture/style-cascade-port-contract.md` ("Cascade semantics of schema 7"); the regression tests are
`core/css/tests/cascade_semantics.rs`.

### Form controls and fieldset/legend

Form controls receive UA default styles according to WHATWG HTML §15.5 and §15.3.12 (issue #87).

| gap                                                | behaviour instead                                                                        | tracked for |
| -------------------------------------------------- | ---------------------------------------------------------------------------------------- | ----------- |
| `<fieldset>` / `<legend>` border-notch clipping    | `<fieldset>` renders standard rectangular borders; `<legend>` is rendered in normal flow | v0.7        |

### Replaced elements

A replaced element (`img`, `video`, `canvas`, `iframe`, `object`, `embed`, `svg`) is sized from the author's `width` /
`height`, the natural size the `NaturalSizes` port reports, then the ratio of its `width` / `height` attributes, then
the default — 0×0 for `img`, 300×150 otherwise (CSS 2.1 §10.3.2, §10.6.2; issue #83, ADR-0028). A `<canvas>`'s natural
size is its bitmap: its `width` / `height` attributes, 300×150 by default. An unavailable `<img>` with a non-empty `alt`
is laid out as that text.

| gap                                                                 | behaviour instead                                                                                          | tracked for |
| ------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | ----------- |
| `object-fit` / `object-position`                                    | the image is stretched to the content box                                                                  | #70         |
| the public `aspect-ratio` property                                  | refused; only the attribute ratio of `img` and `video` (and a `canvas`'s bitmap) is honoured                  | v0.7        |
| `srcset` / `sizes`, image density                                   | one image pixel is one CSS pixel                                                                           | v0.7        |
| clipping an `alt` text to a sized box; the broken-image icon        | a long `alt` overflows the box the `width` / `height` give it; an unavailable image without `alt` is empty | v0.7        |
| an image stretched in a `row` with a definite height (CSS Flexbox L1 §9.2 step 3) | its main size stays the natural width; the ratio is not applied to the stretched height | v0.7 |
| a natural ratio with no natural size (an SVG with only a `viewBox`) | the default object size                                                                                    | v0.7        |
| an `<object>` with no usable resource represents its children (HTML §15.4.6) | an unavailable `<object>` takes the 300×150 default object size and its fallback content is not laid out | v0.7        |

### UA sheet rules the cascade cannot express yet

`core/css/assets/ua.css` follows WHATWG HTML §15.3 section by section (#133, part of #81). The rows below name the rules
of §15.3.1–§15.3.12 that the sheet does not carry, or carries only in part, and what stops them: a property, value or
selector the parser refuses with a note, or a value the cascade drops silently (it leaves the computed style unchanged).
The list was built by parsing the spec's CSS blocks and cascading each declaration; it is kept honest by review, not
proven exhaustive, so a rule found missing is a bug to fix, not a contradiction of a guarantee. A whole rule is left out
where carrying the rest without the refused part would render something neither the spec nor the previous sheet did (the
`<dialog>` and popover boxes, `table[border]`, the cell and group borders of `table[rules]`). Where the spec's selector
is refused, the sheet carries a stand-in: `a[href]` for `:link`, plain `[hidden]` for the `:not()` form, `dialog` /
`dialog[open]` for `dialog:not([open])`, plain `[popover]` for the closed popover, `h1`–`h6` for `:heading` /
`:heading(n)` (it ignores `headingoffset`, so an `<hN>` under an offset keeps its own rank's style), the spelled-out
lists of `:is()` (nested-list margins, `table > form`, the button `align-content`), and attribute selectors without the
spec's `i` flag (case-sensitive). The spec's prose-only hints (presentational hints written as sentences, not CSS) are
listed per category.

| gap                                                                                                                                                                                                                                                                                                                                                                                            | behaviour instead                                                                                                                                                                                                                                                                                               | tracked for |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- |
| `:link` / `:visited` (no link-state pseudo-class)                                                                                                                                                                                                                                                                                                                                              | `a[href]` stands for `:link` (and `a[href]:active` for `:link:active`, which parses but never matches until there is pointer state); a visited link keeps `#0000ee` instead of `#551a8b`                                                                                                                        | v0.7        |
| `display: table` and the `table-*` values (§15.3.8)                                                                                                                                                                                                                                                                                                                                            | `table`, `caption`, `thead`, `tbody`, `tfoot`, `tr`, `td`, `th` stack as blocks; `col` / `colgroup` generate nothing                                                                                                                                                                                            | v0.7        |
| `vertical-align` (`sub`, `sup`; `middle` and `valign` on table parts, §15.3.8; `meter`, `progress`, §15.5.14–15)                                                                                                                                                                                                                                                                               | `<sub>` / `<sup>` / `<meter>` / `<progress>` sit on the baseline; table cells stack as blocks, so there is nothing to align                                                                                                                                                                                     | v0.7        |
| `font-size: smaller` / `larger` (`sub`, `sup`, `small`, `big`)                                                                                                                                                                                                                                                                                                                                 | the element keeps its parent's font size                                                                                                                                                                                                                                                                        | v0.7        |
| `::before` / `::after` with `content: open-quote` (`q`)                                                                                                                                                                                                                                                                                                                                        | no quotation marks are generated                                                                                                                                                                                                                                                                                | v0.7        |
| `:not()` (`[hidden]:not([hidden=until-found i]):not(embed)`)                                                                                                                                                                                                                                                                                                                                   | `[hidden]` hides every element, including `hidden=until-found`; `<embed hidden>` is carried by `embed[hidden]`; `[hidden=until-found i]:not(embed) { content-visibility: hidden }` is refused, both the selector and `content-visibility`                                                                       | v0.7        |
| `:first-of-type` and `counter-increment` on `details > summary` (§15.5.5) | a second `summary` is a list item with a triangle too; no summary advances a list count; a closed `<details>` renders its first `summary` only, and nothing toggles it; one without a `summary` shows "Details", which is no DOM node, so no selector matches it; the rest of an open one is not one box, so with `display: flex` each child is an item | v0.7 |
| `display: ruby` / `ruby-text` (`ruby`, `rt`)                                                                                                                                                                                                                                                                                                                                                   | no ruby layout: the `<rt>` annotation follows its base text in normal flow                                                                                                                                                                                                                                      | v0.7        |
| `cursor: pointer` (`:link`, `:visited`)                                                                                                                                                                                                                                                                                                                                                        | the pointer never changes over a link (`cursor` is refused)                                                                                                                                                                                                                                                     | v0.7        |
| `display: contents` (`slot`, §15.3.3)                                                                                                                                                                                                                                                                                                                                                          | `<slot>` generates a box of its own                                                                                                                                                                                                                                                                             | v0.7        |
| the popover box (`[popover]`: `inset: 0` is refused, and `width` / `height: fit-content` and the `Canvas` / `CanvasText` system colours are dropped silently, so its `margin: auto`, `position: fixed`, border and padding are cut with them) and `:popover-open` (§15.3.3)                                                                                                                    | every popover is closed — nothing here can open one — so plain `[popover] { display: none }` stands in for the spec's `:not(:popover-open)` rule; an `<embed hidden popover>` stays the zero-size inline box `embed[hidden]` gives it, where the spec's heavier popover rule hides it — nothing visible changes | v0.7        |
| the open `<dialog>` box (`width` / `height: fit-content` and the `Canvas` / `CanvasText` system colours are dropped silently, so its `margin: auto`, `position: absolute`, insets, border and padding are cut with them), `dialog:modal` and `::backdrop` (§15.3.3)                                                                                                                            | an open `<dialog>` is a plain block in normal flow, with no backdrop                                                                                                                                                                                                                                            | v0.7        |
| `:focus-visible { outline: auto }` (§15.3.4)                                                                                                                                                                                                                                                                                                                                                   | no focus ring is drawn                                                                                                                                                                                                                                                                                          | v0.7        |
| §15.3.5 bidirectional text (`:dir()`, `unicode-bidi` on `bdi`, `bdo`, `[dir]`, …)                                                                                                                                                                                                                                                                                                              | no bidi isolation or override                                                                                                                                                                                                                                                                                   | v0.7        |
| `li { text-align: match-parent }` (§15.3.7) | `<li>` inherits `text-align` as is | v0.7 |
| presentational hints whose value comes from the attribute, which a selector cannot read: `body[bgcolor]` / `[text]` / `[link]` / margins, `font[color]` / `[face]` / `[size]`, and the length, colour and image attributes of the table family (`width`, `height`, `cellspacing`, `cellpadding`, `bgcolor`, `background`, `border` widths) (§15.3.2–§15.3.8)                                   | the attributes are ignored                                                                                                                                                                                                                                                                                      | v0.7        |
| presentational hints whose property is refused: `br[clear]` (`clear`), `table[align]` (`float` is refused, and its centring by `margin-inline: auto` is not written), the `[valign]` hints (`vertical-align`), `caption[align=bottom]` (`caption-side`), `legend[align]` (`justify-self`); `ol[start]` / `li[value]` are prose only | the attributes are ignored; carried are the `[align]` hints of `div`, `p`, `h1`–`h6` and the table parts, the table's own border style and colour for `table[frame]` and `table[rules]` and `td` / `th` `[nowrap]`, all case-sensitively                                    | v0.7        |
| presentational hints left out whole: `table[border]` with its cell borders — the spec applies them only when the attribute is not equivalent to zero, which `[border]` cannot express, and `border="0"` is common — and the cell and group borders of `table[rules]`, which need `border-collapse` (refused); the table's own `rules` border style and colour are carried                      | no `border` table borders and no `rules` cell borders                                                                                                                                                                                                                                                           | v0.7        |
| `white-space: pre-wrap` (`pre[wrap]`, §15.3.3; `textarea`, §15.3.10)                                                                                                                                                                                                                                                                                                                           | `<pre wrap>` keeps `pre`; a `<textarea>` keeps the `white-space` it inherits                                                                                                                                                                                                                                    | v0.7        |
| `border-spacing`, `border-collapse` (`table`, §15.3.8)                                                                                                                                                                                                                                                                                                                                         | no table layout, so no spacing between cells                                                                                                                                                                                                                                                                    | v0.7        |
| `text-indent`, `text-shadow`, `appearance` (`table`, §15.3.8; controls, §15.3.10)                                                                                                                                                                                                                                                                                                              | not resetting them is invisible: none of the three is supported anywhere                                                                                                                                                                                                                                        | v0.7        |
| the §15.3.10 control rules behind `:not()`: `input:not(…) { overflow: clip !important; overflow-clip-margin: 0 !important }` and `input:not(…) { align-content: unsafe center }` (`unsafe` is dropped too); and the `::file-selector-button` member of the button `align-content: center` rule (pseudo-element refused)                                                                        | a control's content may overflow its box; the carried `align-content: center` of buttons only takes effect in a flex container, so a label sits at the top                                                                                                                                                      | v0.7        |
| the §15.3.11 `hr` hints: `hr[align]` (not written yet), and `[color]` (as a colour), `[size]` and `[width]`, whose value a selector cannot read                                                                                                                                                                                                                      | the attributes are ignored; `hr[color]` / `hr[noshade]` only make the border solid                                                                                                                                                                                                                              | v0.7        |
| quirks-mode rules (§15.3.3 `form`, §15.3.7 `li`, §15.3.8 `table` fonts, §15.3.9, §15.3.10 controls)                                                                                                                                                                                                                                                                                            | there is no quirks mode: every document is styled in no-quirks mode                                                                                                                                                                                                                                             | v0.7        |
| prose-only rules: `th` centring when its parent's `text-align` is `initial` (§15.3.8), ruby anonymous boxes (§15.3.4); the "align descendants" half of the `div` and table-part `[align]` hints (legacy centring of block children such as `<div align=center><table width=50%>`), whose `text-align` half is carried                                                                          | a `<th>` starts at the left; no ruby boxes                                                                                                                                                                                                                                                                      | v0.7        |
| `wbr { display-outside: break-opportunity }` (§15.3.4)                                                                                                                                                                                                                                                                                                                                         | `display-outside` is refused                                                                                                                                                                                                                                                                                    | v0.7        |
| `@media (scripting) { noscript { display: none !important } }` (§15.3.1)                                                                                                                                                                                                                                                                                                                       | scripting is off, so `<noscript>` renders, as the spec intends; `@media (scripting)` is refused anyway                                                                                                                                                                                                          | v0.7        |
| `counter-reset` / `counter-increment` / `list-item` as a CSS counter (§15.3.7) | items are numbered from the document: the nearest `ol` / `ul` / `menu` (else the parent) owns them, with `start`, `value` and `reversed` | v0.7 |
| `:autofill { field-sizing: fixed !important }`, `input[type=image i] { overflow-clip-margin: content-box !important }` (§15.3.10)                                                                                                                                                                                                                                                              | neither property exists here                                                                                                                                                                                                                                                                                    | v0.7        |
| `fieldset { min-inline-size: min-content }` (§15.3.12)                                                                                                                                                                                                                                                                                                                                         | `min-content` is dropped silently; a fieldset can shrink below its content                                                                                                                                                                                                                                      | v0.7        |
| `fieldset { border: groove 2px ThreeDFace }` (§15.3.12): the `ThreeDFace` system colour is dropped silently                                                                                                                                                                                                                                                                                    | the border keeps `2px solid #767676` (#87); `groove` would paint solid anyway (border simplifications)                                                                                                                                                                                                          | v0.7        |

## Computed-only properties

Properties of the table above that the cascade computes and neither layout nor paint reads: declaring one changes no
pixel. Every other property is laid out or painted for at least some of its values; value-level cuts, such as
`position: absolute` / `fixed` / `sticky` leaving the box in flow, are in the simplification tables. `writing-mode` acts
through the mapping of the logical properties only.

| token | what happens instead | tracked for |
| --- | --- | --- |
| `z-index` | boxes paint in document order |  |
| `border-radius` | corners paint square |  |
| `border-top-left-radius` | corners paint square |  |
| `border-top-right-radius` | corners paint square |  |
| `border-bottom-right-radius` | corners paint square |  |
| `border-bottom-left-radius` | corners paint square |  |
| `box-shadow` | no shadow is painted |  |
| `background-image` | no background image is fetched or painted |  |
| `background-position` | no background image is fetched or painted |  |
| `background-size` | no background image is fetched or painted |  |
| `background-repeat` | no background image is fetched or painted |  |
| `text-transform` | text is measured and painted without it |  |
| `text-overflow` | text is measured and painted without it |  |
| `overflow-wrap` | text is measured and painted without it |  |
| `word-wrap` | text is measured and painted without it |  |
| `word-break` | text is measured and painted without it |  |
| `grid-template-columns` | `display: grid` is refused | #60 |
| `grid-template-rows` | `display: grid` is refused | #60 |
| `grid-template-areas` | `display: grid` is refused | #60 |
| `grid-auto-columns` | `display: grid` is refused | #60 |
| `grid-auto-rows` | `display: grid` is refused | #60 |
| `grid-auto-flow` | `display: grid` is refused | #60 |
| `grid-column` | `display: grid` is refused | #60 |
| `grid-column-start` | `display: grid` is refused | #60 |
| `grid-column-end` | `display: grid` is refused | #60 |
| `grid-row` | `display: grid` is refused | #60 |
| `grid-row-start` | `display: grid` is refused | #60 |
| `grid-row-end` | `display: grid` is refused | #60 |
| `grid-area` | `display: grid` is refused | #60 |

## Selectors

Written in the `E` / `F` element notation of the CSS specifications: one row is one grammatical form, not one example.
`@media` is listed here because §2.8's table puts it in the same column — it gates a rule the same way a selector
chooses its subjects.

| token                | since | notes                                                                                                                                                                                                              |
| -------------------- | ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `E`                  | B1    | type selector, ASCII-lowercased for HTML; specificity `(0,0,1)`                                                                                                                                                    |
| `*`                  | B1    | universal; specificity `(0,0,0)`                                                                                                                                                                                   |
| `.class`             | B1    | matches a whole name in the whitespace-separated `class` list; `(0,1,0)`                                                                                                                                           |
| `#id`                | B1    | matches the `id` attribute exactly; `(1,0,0)`                                                                                                                                                                      |
| `[attr]`             | B1    | presence, whatever the value; `(0,1,0)`                                                                                                                                                                            |
| `[attr=value]`       | B1    | exact value, quoted or bare; `^=` / `$=` / `*=` / `~=` are refused                                                                                                                                                 |
| `E, F`               | B1    | selector list; refused members are skipped with a note, the rule keeps the ones that parse (deviates from Selectors L4 §3.1 — see `parser/selectors.rs`); the rule is dropped whole only when **no** member parses |
| `E F`                | B1    | descendant combinator                                                                                                                                                                                              |
| `E > F`              | B1    | child combinator                                                                                                                                                                                                   |
| `E + F`              | B1    | next-sibling combinator; counts element siblings only                                                                                                                                                              |
| `E ~ F`              | B1    | subsequent-sibling combinator                                                                                                                                                                                      |
| `:hover`             | B1    | parses and weighs `(0,1,0)`; **never matches** — a `DomSnapshot` has no interaction state                                                                                                                          |
| `:active`            | B1    | parses and weighs; never matches                                                                                                                                                                                   |
| `:focus`             | B1    | parses and weighs; never matches                                                                                                                                                                                   |
| `:first-child`       | B1    | 1-based among **element** siblings                                                                                                                                                                                 |
| `:last-child`        | B1    | 1-based among element siblings                                                                                                                                                                                     |
| `:root`              | B1    | the document's root element only; weighs `(0,1,0)`                                                                                                                                                                 |
| `:nth-child()`       | B1    | `an+b`, `odd`, `even`, `n`, `-n+3`, a bare integer                                                                                                                                                                 |
| `@media (min-width)` | B1    | evaluated by the producer via `StyleSheetSet::matching_viewport`, never by the resolver                                                                                                                            |
| `@media (max-width)` | B1    | same; a rule still carrying a condition is skipped by the cascade                                                                                                                                                  |

Declared **out** for v0.5, and refused with a note rather than ignored:

| form                                        | why                                                          |
| ------------------------------------------- | ------------------------------------------------------------ |
| `:has()`                                    | needs reverse matching; cost is out of proportion (§2.8:344) |
| `:not()`, `:nth-of-type()`, every other `:` | not in the §2.8 column; arrives behind `PseudoClass`         |
| `::before`, `::after`                       | generate a box with no node; v0.7 (§2.8:346)                 |
| `svg\|rect` and every namespace             | no foreign content until v1.0 (§2.8:345)                     |
| `[attr^=v]`, `[attr$=v]`, `[attr*=v]`       | substring matchers are not in the §2.8 column                |
| `@supports`, `@font-face`, `@import`        | §2.8:347; the block is skipped whole and noted               |
| `@keyframes`                                | §2.8:347; animation has no phase before v0.7                 |
