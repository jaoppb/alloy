# ADR-0032: A `FontId` Is a Face, and the Provider Chooses It

- **Status**: Accepted
- **Deciders**: Architecture Team
- **Date**: 2026-12-26

---

## Context and Problem Statement

Every run of text on a page was measured and painted in one face at 16px (issue #57): `FontProvider` was built with its
faces registered at fixed sizes under ids the caller picked. Real sizes, installed bold and italic faces and characters
a face lacks all need something to turn a style into a face, at any size. What does a `FontId` name, where does the size
go, and who chooses?

---

## Decision Drivers

- A page chooses its sizes and families, so nothing per page may grow without limit.
- The compositor keeps a `DisplayList` and rasters strips of it later (#371): nothing in it may expire.
- `core/css` and `core/graphics` share only value types (ADR-0010).
- Goldens must not depend on installed fonts (ADR-0016).

---

## Considered Options

- **Option 1**: a `FontId` is a face; the size travels beside it; the provider chooses faces.
- **Option 2**: one `FontId` per (face, size), registered on demand.

---

## Decision Outcome

Option 1. A page can use more (face, size) pairs than a `FontId` has numbers, and freeing numbers would break kept
display lists.

- `DrawText` and every size-dependent `FontProvider` method take a `FontSize` (0 to 10,000px).
- A `FontId` is one (file, face number, weight setting), numbered when first used and never reused. The parsed bytes
  behind it may be dropped (256 MiB, least recently used first) and read again.
- `FontProvider::face` answers the face a `FontRequest` (families, weight, slant) selects, and `face_for_char` the face
  for a character that one lacks: the listed families, the default serif face, then every installed family in index
  order taking the face that best matches weight and slant, then any face.
- `SystemFontProvider` indexes the font directories once, reading table directories and the tables it needs, never whole
  files, with every count and length limited: font files are hostile input.
- A mask over 256px on a side is filled only where it is seen (`rasterize_within`) and not cached.
- `SyntheticFontProvider` has one face for every request, every character and every size.

### Consequences

- **Positive**: sizes, weights, styles and fallback work, with bounded memory whatever a page asks for.
- **Negative**: the first page pays for the font scan; a variable face is parsed once per weight used, each with its own
  copy of the file.
- **Neutral**: text in real fonts differs between machines, as in any browser.
