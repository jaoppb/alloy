# `HttpTransport` / `RequestPolicy` port — ADR-0011 contract record

The `HttpTransport` / `RequestPolicy` seam in `core/network` is a **Replaceable Subsystem Port** under `ADR-0011`. This
document is its contract record: the state of all seven mandatory items at the `I4` freeze point (v0.5 Phase I4,
`alloy <url>` native-window rendering — `alloy/src/application/{browser_app,effects,event_loop}`).

| Item | Contract requirement                                                      | State                                                                                                                                                                                                                                                                                                                                                                                                                             |
| ---- | ------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1    | Seam PRD with variation + threat model                                    | ✅ `PRD-009` §2 (variation model: `HttpTransport`/`RequestPolicy` each independently replaceable; threat model: every byte off the wire is hostile by construction, `ADR-0018` row 1)                                                                                                                                                                                                                                             |
| 2    | Port traits: assoc types only, no adapter types, object-safe or companion | ✅ Both `HttpTransport` and `RequestPolicy` are object-safe from the start — no generic method, no associated type, every signature speaks only this crate's own boundary types. No companion needed, same shape as `graphics::RenderBackend`/`css::CascadeResolver`                                                                                                                                                              |
| 3    | Boundary aggregates: domain-owned, `#[non_exhaustive]`, schema version    | ✅ `HttpRequest`, `HttpResponse`, `NetworkError`, `PolicyVerdict` all domain/application-owned in `core/network`, `#[non_exhaustive]`; `network::PORT_SCHEMA_VERSION = 5`, frozen — see item 7                                                                                                                                                                                                                                    |
| 4    | Exactly one typed error, source location                                  | ✅ `NetworkError`, `#[non_exhaustive]`, one `thiserror` enum; every variant carries a `ProtocolPhase` (the location metadata) and, where the cause is a closed set, a typed defect enum (`UrlDefect`, `FramingDefect`, `MalformedPart`, `RedirectDefect`, `DecodeDefect`, `WireLimit`)                                                                                                                                            |
| 5    | Written lifecycle & concurrency contract                                  | ✅ §5 below                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 6    | Conformance suite + reference adapter + `no-<adapter>`                    | ✅ `network::conformance::run_transport_suite`; `MockTransport` + `AllowAllPolicy` (reference) and `RealHttpTransport` (real, feature `real-transport`) both pass it; `run_transport_suite_at` repeats it for `RealHttpTransport` over a loopback server. `cargo test -p network --no-default-features` builds and tests with no real transport linked — the `layering` CI job holds this. `alloy/tests/e2e_golden.rs` additionally proves `MockTransport` drives the real `alloy::BrowserApp::run_until` loop end to end |
| 7    | Frozen-API milestone                                                      | ✅ **Frozen at `I4`.** `network::PORT_SCHEMA_VERSION` (now 5, see §4) is that surface. Any future boundary change bumps it and adds a row to §4's migration table below                                                                                                                                                                                                                                                                       |

---

## 2. Object-safety (item 2)

Neither trait needed a `dyn`-dispatch companion — both were designed object-safe from `C1`:

- `HttpTransport::execute(&self, request: &HttpRequest, policy: &dyn RequestPolicy) -> Result<HttpResponse, NetworkError>`
- `RequestPolicy::decide(&self, request: &HttpRequest, hop: &Hop) -> Result<PolicyVerdict, NetworkError>`

Every parameter and return type is a concrete, `#[non_exhaustive]` boundary aggregate — no `impl Trait`, no generic
method. What a transport sends is what the verdict says: a `Rewrite` goes out with exactly the headers it carries,
`Authorization` and `Cookie` included, even to another origin (`PRD-009` §3.3). `&dyn HttpTransport` and
`&dyn RequestPolicy` both compile and are exactly what `core/network/src/application/conformance.rs` takes.

---

## 3. Boundary aggregates and threat surface (items 3/4)

`HttpRequest` is built from validated value objects (`Url`, `Method`, `HeaderMap`, `Body`); `HttpResponse` carries a
**fully decoded** body — content-coding and charset already undone by `infrastructure::decode` and
`infrastructure::charset` — so no consumer of this port ever sees compressed bytes or foreign-charset text. No `rustls`,
`TcpStream`, or `webpki` type appears in `application::ports` or in any boundary aggregate; those names exist only
inside `infrastructure`, which is exactly what keeps a future transport swap (HTTP/2, a caching layer, a proxy) from
touching a consumer.

`NetworkError` is one `#[non_exhaustive]` `thiserror` enum. Every variant carries a `ProtocolPhase` — the "where on the
wire it broke" location metadata `ADR-0011:93-95` requires — and, wherever the failure is a closed set of causes, a
typed defect enum rather than a free-form string: `UrlDefect` (malformed URL text), `MalformedPart` (a bad HTTP head),
`FramingDefect` (a body that lied about its own length or chunking), `RedirectDefect` (a cycle or a bound exceeded),
`DecodeDefect` (an unsupported charset or content-coding), `WireLimit` (a hostile size hit a cap).

---

## 4. Boundary-schema migrations (`network::PORT_SCHEMA_VERSION`)

| Version | Change                                                                                                                                                                   | Adapter action |
| ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------- |
| **1**   | Surface introduced in v0.5 Phase C1 (transport) and Phase M (policy); frozen at integration point `I4` (v0.5 Phase I4, `alloy::BrowserApp`). | —              |
| **2**   | `PolicyVerdict::request_to_send(&self, &HttpRequest) -> Option<&HttpRequest>` removed; `PolicyVerdict::into_request(self, HttpRequest) -> Result<HttpRequest, NetworkError>` replaces it and turns a `Deny` into `NetworkError::PolicyDenied` (#114, epic #110). | None — no transport or policy adapter called it; a consumer matching on the verdict is unaffected. |
| **3**   | `HttpTransport::execute` takes `&dyn RequestPolicy` and `RequestPolicy::decide` takes `&Hop` (`First` or `Redirect { from }`), so the policy judges every redirect hop; `HttpResponse::url` / `answered_from` report the final URL; the conformance suite requires denials to be honoured (#222). | Transports call `decide` per hop and mark the final URL; policies take `hop`; consumers no longer call `decide` themselves. |
| **4**   | `NetworkError::PolicyDenied` gains `url`, the denied URL (boxed, shown in the message); `NetworkError::policy_denied(url, reason)` (#465). | A transport that builds the error by hand passes the judged URL; `into_request` already does. Consumers matching with `..` are unaffected. |
| **5**   | `Url` keeps its fragment (`fragment()`, `without_fragment()`, shown by `to_text()`); `join` takes the reference's and never the base's. Redirect cycles and mock fixtures ignore it, and a `Location` without one keeps the requested one (#371). | Compare `without_fragment()` to identify a resource; never send `to_text()` on a request line (`target()` already excludes it). |

**Not a migration — `OmniboxClassifier`, `OmniboxDestination` and `SearchTemplate` left the crate (#109, epic #110
decision 11).** They moved to `core/ui` with `core/network/tests/omnibox_classifier.rs`, and `network` no longer
re-exports them. They were never part of this port: the boundary aggregates of item 3 are `HttpRequest`, `HttpResponse`,
`NetworkError` and `PolicyVerdict`, and the classifier is address-bar policy that only consumes `Url`/`NetworkError`. No
transport or policy adapter names them, so `PORT_SCHEMA_VERSION` did not move for them.

---

## 5. Lifecycle and concurrency contract (item 5)

### 5.1 Ownership of durable state

**The Skeleton (Rust) owns all durable state** (`ADR-0003`). `RealHttpTransport` holds no state between calls beyond its
own connection-pool configuration (if any); `MockTransport` holds an immutable fixture map set at construction. Neither
adapter remembers anything about one `execute` call when the next one arrives. `RequestPolicy` implementations are
required to be pure — see §5.3.

### 5.2 Threading model

- Both traits are `Send + Sync`. One adapter value may be shared across threads (`&dyn HttpTransport`,
  `&dyn RequestPolicy`) with no interior mutability to race on.
- Both methods take `&self` and may be called concurrently from multiple threads on the same adapter instance.
- **Synchronous and blocking, by `ADR-0019` decision.** There is no async runtime in this workspace and the window event
  loop owns the main thread. A consumer runs `HttpTransport::execute` on a worker of a `std::thread` pool and receives
  the `HttpResponse` back over `std::sync::mpsc` as one more loop event — Phase I4's
  `alloy/src/application/event_loop/`, not this crate's job. `RequestPolicy::decide` is required to be cheap enough to
  run inline on whichever thread calls it (§5.3).

### 5.3 Purity and determinism

`RequestPolicy::decide` must be pure and I/O-free by contract: it opens nothing and blocks on nothing. This is what lets
"policy runs before mechanism" (§3.2 of `PRD-009`) cost nothing when it denies — a policy that needed I/O to decide
would belong on the other side of the seam. `HttpTransport::execute` is **not** required to be pure (a real transport
does I/O by definition); it is required to be **total** (§5.6) instead.

### 5.4 Re-entrancy and suspension

There is no suspend/resume point on this port. `execute` and `decide` are ordinary blocking calls to completion.
`execute` calls back into one other port: it asks `RequestPolicy::decide` about each hop, on its own thread, under the
exchange's deadline. A scripted policy therefore runs inside `execute`; it gets no handle on the transport, so it cannot
re-enter it.

### 5.5 Cancellation

There is no cooperative cancellation token. An exchange, redirects included, runs under one total deadline
(`infrastructure::deadline::{Deadline, PhaseTimeouts}`), the only hard limit: line and body reads and the TLS handshake
check it between socket operations, and each socket read or write waits no longer than what is left of it
(`infrastructure::socket::BoundedSocket`, under TLS), as does each TCP connect attempt. The handshake, header and body
budgets limit how long a single operation may wait, not how long its phase lasts, and the connect budget limits each
address's attempt. A socket read or write timeout is `NetworkError::Timeout` naming the phase; a connect that spends its
own budget is `NetworkError::Unreachable`, and only a spent total makes it a `Timeout`. A transport never hangs waiting
for an external cancel signal. Two steps are outside the deadline: DNS resolution, which `std::net` cannot bound
(`ADR-0019`), and content decoding after the last read, which only the wire limits of §5.6 bound.

### 5.6 Resource ceilings and fault behaviour

- **Wire limits**: `infrastructure::limits::{ByteCap, FieldCap, WireLimits}` bound header size, body size, and field
  count — a peer that tries to exhaust memory with an unbounded head or body hits a typed `WireLimit` refusal, never an
  unbounded allocation.
- **Redirect limits**: `infrastructure::redirect::RedirectLimit` bounds a redirect chain; a cycle or an excessive chain
  is `NetworkError::Redirect { defect: RedirectDefect::.. }`, never an infinite loop.
- **Fault behaviour**: `execute`/`decide` are always `Result`; a hostile or broken peer, a lying `Content-Length`, a
  malformed chunk, a rejected TLS handshake — all typed `NetworkError`, never a panic (pinned against a real server in
  `core/network/tests/hostile_responses.rs`). This is the same trapping discipline `PRD-003:62-70` establishes for the
  script engine, applied here to hostile network input instead of hostile script.
- A `.rhai` `RequestPolicy` (Phase M) that panics is trapped by `rhai-bindings/tests/fault_injection.rs`'s matrix and
  falls back to the built-in Rust policy via `run_with_fallback` — the same fallback contract every muscle script gets.

### 5.7 Memory ceilings

Bounded by the wire limits of §5.6 — unlike `RuntimeEngine`'s v0.1 gap (unbounded script-local memory), this port's
attacker-facing surface (the HTTP head and body) is capped by construction, because that is exactly the surface
`ADR-0018` row 1 exists to protect.

---

## Audit

Re-run `cargo test -p network` (conformance is `application::conformance::run_transport_suite`, exercised from
`core/network/tests/`), `cargo test -p network --no-default-features` (item 6's `no-<adapter>` proof),
`cargo test -p rhai-bindings --test fault_injection -- --test-threads=1` (Phase M's policy-panic row), and
`cargo test -p alloy --test e2e_golden` (the full `navigate → subresource → render` path over this port's reference
adapters). `just layering` additionally proves `core/network` links neither `engine`, a script runtime, nor
`dom`/`css`/`graphics`. Check `network::PORT_SCHEMA_VERSION` against the last recorded value here whenever
`HttpRequest`/`HttpResponse`/`NetworkError`/a trait signature changes, and add a row to §4 for the bump — this boundary
is frozen as of `I4`.
