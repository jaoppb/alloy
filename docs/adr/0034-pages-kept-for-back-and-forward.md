# ADR-0034: The Browsing Context Keeps Recent Pages for Back and Forward

- **Status**: Accepted
- **Deciders**: Architecture Team
- **Date**: 2026-12-26

---

## Context and Problem Statement

Going back or forward fetched the document and everything it referenced again (#372): slow, dependent on the network,
and possibly different from what the user saw (issue #500). What is kept, where, and who decides?

---

## Decision Drivers

- `core/browser` stays pure (ADR-0026): no clock, thread or transport.
- Memory is bounded by a named limit.
- A server can keep content out (`Cache-Control: no-store`).
- What is kept is policy, which a script should be able to take over later (ADR-0003).

---

## Considered Options

1. Keep the parsed document, its sheets and its images, and lay it out again on return.
2. Keep the layout and display list as well.
3. Leave it to an HTTP cache (#510).

---

## Decision Outcome

Option 1. A layout depends on the window size and lives in the compositor, and an HTTP cache would still parse the page
again and answer only what the server allowed.

- The browsing context owns the cache: 6 pages and 256 MiB besides the page shown, the least recently shown dropped
  first. The bytes are decoded pictures plus HTML and CSS source sizes. A picture that several pages show is held once
  and counted once.
- A `CachePolicy` port decides whether a document is kept, whether a sheet or image stays in a kept page, and, on
  return, whether the page is restored or fetched, given the time it was left for. The default discards `no-store` and
  expires nothing. No script is wired to it yet.
- A kept page may be incomplete. On return the context asks only for what is unanswered, failed or discarded, under a
  new `NavigationId`, so answers to the old requests are still dropped.
- Error pages are never kept. Links, typed addresses and reload always fetch.
- The context has no clock: its owner passes the time in with `set_time`.
- A document's external sheets now cascade in document order, not in the order they arrive, so that a sheet fetched
  again takes its old place.

### Consequences

- A page restored with missing sheets or images changes as they arrive.
- The byte count underestimates: the parsed tree and sheets are larger than their sources.
