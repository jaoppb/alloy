# PRD-012: Clipboard Port

- **Status**: Accepted
- **Author**: Core Architecture Team
- **Date**: 2026-12-26
- **Target Release**: v0.7.0

---

## 1. Executive Summary

`core/clipboard` reads and writes the system clipboard as text (`Clipboard`), under the `ADR-0011` Replaceable Port
Contract. The first consumer is the address bar (#498). The adapters and the reason for them are in `ADR-0033`.

---

## 2. Variation and Threat Models

### 2.1 Variation model

A consumer may replace the adapter behind `Clipboard`. Shipped: `smithay-clipboard` on Wayland, `arboard` on X11,
Windows and macOS, and `MemoryClipboard`, the headless reference. Alloy's own backends are #514.

### 2.2 Threat model

What is read is another program's text, possibly copied from a hostile page: **untrusted**. It may be huge, may hold
line breaks, control and bidirectional characters, and the program offering it may never answer. It may also be a
password, so it is never logged. The port carries it unchanged; what may enter a field is the consumer's rule
(`ui::PastedText` for the address bar).

---

## 3. Port

```rust
pub trait Clipboard: Send {
    fn read_text(&mut self) -> Result<ClipboardText, ClipboardError>;
    fn write_text(&mut self, text: &ClipboardText) -> Result<(), ClipboardError>;
}
```

- `ClipboardText` owns a `String`; its `Debug` shows neither the text nor its length.
- `ClipboardError` is `NoText`, `Unavailable` or `Failed`; reasons never repeat contents. The Wayland adapter reports an
  empty clipboard as `Failed`, since its library does not tell the cases apart.

### 3.1 Lifecycle and concurrency

Both calls block on another program. `alloy` runs one handle for reading and one for writing, each on its own thread
(`ADR-0019`), so a program that never answers a read holds up later pastes and nothing else. There is no cancellation:
the address bar drops a late answer by its ticket. On Linux the copied text lasts as long as the process, unless a
clipboard manager kept it. Neither library bounds what it reads.

---

## 4. Acceptance Criteria

- [x] `MemoryClipboard` passes `conformance::run_clipboard_suite`.
- [x] `--no-default-features` builds and tests with no system clipboard library linked.
- [x] A read that never returns blocks neither the event loop, writes nor exit.

---

## 5. Boundary-schema migrations (`clipboard::PORT_SCHEMA_VERSION`)

| Version | Change                                  | Migration |
| ------- | --------------------------------------- | --------- |
| **1**   | `read_text` and `write_text` (#498).    | New port. |
