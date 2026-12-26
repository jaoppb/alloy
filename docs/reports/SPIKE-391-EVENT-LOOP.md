# Spike #391: where the browser spends its time

Measured on 2026-12-24 on `main` at `3efa5e1` plus the phase spans of this spike, without the then-open PRs #422
(selector matching) and #423 (flex relayout). Nothing was optimized. Since then, items 1 and 2 of
[What to do](#what-to-do-in-order) were done on `main` (#442 and #450), so the figures are a baseline at `3efa5e1`.

The `idle` and `resize-images` scenarios were recorded again on 2026-12-25, on the same code and machine: the first
`idle` profile held no page load and the first `resize-images` profile was incomplete. The cause was not found.

## Summary

- **Glyph rasterization is the bottleneck.** It is 86–98% of CPU in every profile.
- **The whole document is rasterized, not only what is visible.** A relayout costs 0.6 s for 4 sections of text, 4.5 s
  for 30 and 22.5 s for 150, on the same 800x600 window: about 0.15 s per section, visible or not.
- **The loop is blocked while it rasterizes.** For those seconds no key, click, resize or close request is handled.
- **The loop's polling is not what makes the browser slow.** Idle costs 243 wake-ups per second and 0.53% of one core.

## Environment

- Remote virtual machine: 8 vCPUs (Xeon E5-2680 v4), 7.7 GiB, Linux 7.3.6, no desktop session.
- `sway` 1.12 on the virtual GPU (`bochs-drm`, 1280x800 at 75 Hz), pixman renderer, one floating 800x600 window.
  `bochs-drm` has no hardware vblank, so "page flip" below is not paced by a real monitor.
- Real font (DejaVu Sans), given to `alloy` through a private mount. Without a system font `alloy` falls back to block
  glyphs and hides the cost measured here.
- Running at the same time: `sway`, `swaybg`, an SSH session and the page server. Load average stayed under 0.9, and
  that includes the measured process.

## Reproducing

From the repository root on a Linux machine with a free virtual terminal:

```bash
nix shell --inputs-from path:. nixpkgs#sway nixpkgs#seatd nixpkgs#perf nixpkgs#inferno nixpkgs#bubblewrap
sudo "$(command -v seatd)" -u "$USER" &
LIBSEAT_BACKEND=seatd WLR_RENDERER=pixman sway -c docs/reports/391/sway.conf &
sudo sysctl -w kernel.perf_event_paranoid=1   # DWARF call graphs; put the old value back afterwards
nix develop path:. -c docs/reports/391/run.sh /some/output/directory
```

`run.sh` builds the `profiling` profile (release plus debug symbols), generates and serves the pages (`pages.py`) and
runs `bench.py`. Each scenario runs three times: CPU use with nothing attached, then phase spans, then
`perf record -e cpu-clock:u -F 199 --call-graph dwarf,8192`.

For latency, start `alloy` on `short.html`, focus it, and run `sudo python3 -I docs/reports/391/latency.py PID 200` (or
`... PID 200 40` for 40 characters in the omnibox).

The phase split needs no profiler: `ALLOY_LOG=info,alloy::phase=trace alloy <url>` logs each phase's `time.busy`. `pump`
includes the event fold; `relayout` contains `cascade`, `layout`, `paint` and `raster`.

## Cost per frame

Median milliseconds. `text` pages are sections of one heading and a 60-word paragraph; `images` is 120 numbered 160x160
images.

| Page                 | cascade | layout | paint | raster | convert | compose | present |
| -------------------- | ------: | -----: | ----: | -----: | ------: | ------: | ------: |
| text, 4 sections     |     1.6 |    2.6 |   2.0 |    591 |     1.6 |     1.2 |     1.2 |
| text, 30 sections    |     4.3 |     18 |    15 |  4 470 |     1.6 |     1.0 |     1.2 |
| text, 150 sections   |      18 |     92 |    74 | 22 500 |     1.7 |     1.3 |     1.2 |
| 120 images           |     7.0 |    2.1 |   1.4 |    502 |     0.8 |     0.2 |     0.4 |

The omnibox (`chrome`) costs 11–17 ms each time it is rasterized with a URL in it. An idle `pump` costs 0.012 ms.

## Scenarios

| Scenario                       | CPU (% of one core) | Full relayouts | Time in relayout | Profile |
| ------------------------------ | ------------------: | -------------: | ---------------: | ------- |
| load, 4 sections (10 s)        |                  12 |              2 |            1.2 s | [svg](391/short-load.svg) |
| load, 30 sections (30 s)       |                  30 |              2 |            9.0 s | [svg](391/medium-load.svg) |
| load, 150 sections (90 s)      |                  50 |              2 |             45 s | [svg](391/text-load.svg) |
| load, 120 images (30 s)        |                  25 |             13 |            6.7 s | [svg](391/images-load.svg) |
| same, images 0–600 ms late     |                  25 |             15 |            7.7 s | [svg](391/images-delayed-load.svg) |
| idle (30 s)                    |                0.53 |              0 |                0 | [svg](391/idle.svg) |
| pointer moving at 125 Hz (20 s)|                 1.3 |              0 |                0 | [svg](391/mouse.svg) |
| resizing at 20 Hz, text (20 s) |                 100 |             33 |             19 s | [svg](391/resize-text.svg) |
| resizing at 20 Hz, images      |                 100 |             37 |             19 s | [svg](391/resize-images.svg) |

A profile covers the whole process, so `idle` and `mouse` also contain the initial load, and their graphs are mostly
that load. The profiler samples user space only.

The measured numbers of each scenario are in `391/<scenario>.json`, for example [idle.json](391/idle.json). Its
`relayouts_before_window` counts the `relayout` spans before the measured window: 3 for `idle`, so the page was up. Only
the two re-recorded files have that field. The phase counts there include relayouts that raster nothing, which "Full
relayouts" above leaves out. A meaningless wake-up count was removed from `resize-text.json`.

## Input-to-scanout latency

A virtual keyboard (`uinput`) types into the focused omnibox. The kernel trace gives, on one clock, the key press,
`alloy`'s next `sendmsg` (its surface commit) and the next page flip. 200 samples each, milliseconds.

| Omnibox text      | press to commit, median / p95 / max | press to page flip, median / p95 / max |
| ----------------- | ----------------------------------: | -------------------------------------: |
| 0–1 characters    |                   4.5 / 6.7 / 8.4   |                     11.8 / 17.9 / 21.2 |
| about 40          |                  30 / 32 / 45       |                          38 / 44 / 56  |

The difference between the rows is omnibox rasterization. While a relayout runs, latency is the rest of that relayout:
up to 22 s on the long page.

## Hypotheses

| Hypothesis | Verdict | Evidence |
| ---------- | ------- | -------- |
| Polling, not blocking | **Confirmed, small cost** | 243 wake-ups/s and 0.53% CPU idle. The 4 ms sleep adds at most 4 ms to an input; rasterization adds tens to thousands. |
| Any event counts as work, so moving the mouse keeps the loop from idling | **Ruled out as a problem** | `did_work` is set by any event, but a cycle with none still sleeps: at 125 Hz of motion CPU is 1.3% and wake-ups 484/s, with no raster. |
| `request_redraw` may keep itself going | **Ruled out** (on `sway`) | No `present` span in 30 idle seconds. Each new frame of a text load is presented twice (render, then one repaint), about 1 ms extra. |
| Cost per frame | **Raster dominates** | `raster` is over 95% of a relayout. `winding_number` and `accumulate_edge` under `fill_outline` hold most samples. |

Not checked: Hyprland, or any compositor other than `sway`.

## Other findings

- **A resize to the same size relayouts again.** Every load above does two full relayouts: the compositor configures the
  window at 800x600 after the first frame, and `BrowserApp::resize` records viewport damage without comparing.
- **Coalescing works but cannot help enough.** 400 resize requests became 33 relayouts, still about 1.7 frames per
  second on a one-screen page.
- On this commit page images decode only from RGBA PNGs with stored (uncompressed) `DEFLATE` blocks, so the image pages
  use those. #162 covers the decoder.

## Scrolling (#371)

Scrolling was not measured: `alloy` cannot scroll yet. What the numbers say for its design: showing an already composed
frame costs about 1 ms (`compose` plus `present`), but the content layer is only as tall as the viewport, so a scroll
that rasterizes again would cost what a relayout's `raster` costs today, 0.5 s or more. #371 needs either cached content
taller than the viewport or much cheaper rasterization.

## What to do, in order

1. [#235](https://github.com/jaoppb/alloy/issues/235), cache rasterized glyphs and parsed faces. It attacks almost all
   of the measured time. Done in #442.
2. [#436](https://github.com/jaoppb/alloy/issues/436): do not rasterize glyphs that fall outside the surface or the
   clip. Cost then follows the screen, not the document. Done in #450.
3. [#437](https://github.com/jaoppb/alloy/issues/437): skip the relayout when the viewport size did not change.
4. [#439](https://github.com/jaoppb/alloy/issues/439): keep the loop answering input during a long render. This changes
   ADR-0019 and matters only if 1 and 2 are not enough.
5. [#440](https://github.com/jaoppb/alloy/issues/440): block on the window and wake on fetch results instead of sleeping
   4 ms (ADR-0019 amendment). Low priority.
6. [#438](https://github.com/jaoppb/alloy/issues/438): once #371 lands, measure the per-frame cost of scrolling.

For the other audits named in #391: on the 150-section page `cascade` (#210) is 18 ms and `layout` 92 ms per relayout,
against 22 500 ms of raster.
