# ADR-0038: The LGPL Blur Protocol and the `objc2` Note in Released Binaries

- **Status**: Accepted
- **Deciders**: Maintainer
- **Date**: 2026-12-28

---

## Context and Problem Statement

Writing the third-party notices of the release archives
([ADR-0030](0030-releases-are-cut-by-jaoppb-tools-and-published-from-main.md)) left two points open (#523): `winit`
compiles in code generated from an LGPL protocol file, and the `objc2` project says it is unclear whether its crates may
be distributed.

This record is engineering research and a risk decision, **not legal advice**. No lawyer has reviewed it, nobody was
contacted and nothing was posted upstream. Every source was read on 2026-12-28.

## The KDE blur protocol (Linux binaries)

### What was found

- `wayland-protocols-plasma` 0.3.12 (the version in `Cargo.lock` and the newest, revision `a3d7927d`) declares `MIT`.
  Its `plasma-wayland-protocols/src/protocols/blur.xml` is `LGPL-2.1-or-later` (2015 Martin Gräßlin, Marco Martin).
  KDE's `master` carries the same header. `cargo deny` reads the declared licence and so did not see it.
- `winit` 0.30.13 pulls the crate in through its `wayland` feature, and `winit`'s `master` (`winit-wayland`) still
  depends on it unconditionally.
- A stripped Linux x86_64 build made with the flake toolchain holds, of KDE's protocols, only the blur interface and
  request names (`org_kde_kwin_blur`, `org_kde_kwin_blur_manager`, `create`, `unset`, `commit`, `set_region`, `release`)
  with their signature tables. The release runner's build and the arm64 one were not inspected. Alloy never asks for
  blur.
- LGPL 2.1 (February 1999, the text the crate ships), section 5: an object file that uses only "numerical parameters,
  data structure layouts and accessors, and small macros and small inline functions (ten lines or less in length)" is
  unrestricted. Section 6 otherwise applies to an executable that contains the work: a prominent notice and a copy of
  the licence, terms that permit modification for the customer's own use and reverse engineering to debug it, and the
  library's source, for example offered "from the same place" as the binary (6d).

### What upstream says

- `winit` issue 4833 (opened 2026-11-11, open) asks for a feature to leave blur out. The one reply, from a contributor,
  sees no licence problem, on the section 5 argument. No maintainer has decided.
- `wayland-rs` issue 796 (opened 2025-03-15, open) raises the same for `wayland-protocols-misc`. A maintainer holds that
  an interface description is not part of the end binary; a distribution packager replies about the crate's source and
  agrees that the files "do not contribute to compiled artifacts". The names found above mean that Alloy cannot rely on
  "nothing of the file is in the binary" as stated.
- Fedora's spec for `rust-wayland-protocols-plasma` lists `MIT AND BSD-3-Clause AND LGPL-2.1-or-later AND MIT-CMU` for
  the source package.

### What other programs do

Alacritty, Neovide, Lapce, egui and Xilem have no notices file or notices generator that a search of their file names
finds; Servo generates notices with `cargo-about` and lists no LGPL, which is what a tool reading the declared licence
produces. No program found records this file. The search was not exhaustive, and the absence of a complaint is not a
permission.

### Whether it can be left out

| Tried                                             | Result                                                                                                             |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| `winit` `wayland` without `csd-adwaita`, `dlopen` | the crate stays                                                                                                    |
| A feature of `wayland-protocols-plasma`           | it has only `client` and `server`                                                                                  |
| `winit` with `x11` only                           | builds without the crate; no native Wayland window (XWayland instead) and no Adwaita frame                         |
| `winit` patched to drop `kwin_blur`               | builds without the crate; only KWin blur-behind is lost; a `winit` copy (about 35 lines and one file) to carry |

### Decision

Keep the blur protocol and **meet the LGPL as if section 6 applies**, although section 5 may well cover what is in the
binary. `winit` is not patched and the native Wayland window stays.

- The notices of a binary built with it say that it is in there, that it is under the LGPL, and where its public source
  is. The licence text and the file's copyright block were already there.
- Alloy is MPL-2.0 with public source at the release tag, so a user can rebuild it with a changed library; no term of
  Alloy's forbids modification or reverse engineering.
- `deny.toml` records the licence: a `clarify` states `MIT AND LGPL-2.1-or-later`, pinned to the hashes of `LICENSE.txt`
  and `blur.xml`, and an exception allows the LGPL for this crate alone. With `cargo-deny` 0.22.3 a `clarify` whose hash
  no longer matches is ignored in silence and the declared `MIT` is used again, so CI and `just deny` pass
  `-D license-exception-not-encountered`: the then unused exception fails the check.

### The source with each release

- Every release made from #536 on attaches the locked crate as published on crates.io,
  `wayland-protocols-plasma-<version>.crate`, with its `.sha256`. `ci/release.sh publish` takes the version and checksum
  from the release commit's `Cargo.lock` and fails, before the tag exists, when it cannot download that exact file. The
  notices name it. For these releases the source is offered from the same place as the binary (section 6d).
- **v0.6.0** was published with the copyright block and the licence text but without the statement or the source. It
  gets the same two files, which the maintainer uploads; until then 6(d) is not met for it. Its notes and notices stay
  as published.
- Relying on section 5 alone and attaching nothing was considered again (#536) and rejected: no maintainer or copyright
  holder has settled the question, and attaching costs little.

## The `objc2` crates (macOS binary)

### What was found

- The `LICENSE.md` of the revisions behind the locked 0.3 and 0.6 crates (`7b1abfd7`, `d7d2fa23`, `8d214f54`), and of
  `master`, says the crates are derived from Apple SDKs and: "From reading the license, it is unclear whether
  distributing derived works such as these crates are allowed?" The revisions of the 0.5 and 0.2 crates (`5237cbf0`,
  `e282618b`) hold only an MIT `LICENSE.txt`, although they too are bindings to the SDKs.
- The maintainer, on `objc2` issue 895 (2026-11-14): the licences are granted "to the extent that I _can_", ask a lawyer
  about Apple's terms. On 2026-11-22: the SDK-derived generated code is `#[inline]` and does not materially end up in
  the final binary, only the link to Apple's function. This was not checked here: no macOS binary was built.
- Apple's _Xcode and Apple SDKs Agreement_ (EA2002, dated 06/08/2026, <https://www.apple.com/legal/sla/docs/xcode.pdf>):
  section 2.2.A allows using the macOS SDK to develop software; 2.4 says macOS applications may be distributed without a
  separate agreement if they comply with this one; 2.7 forbids redistributing the Apple Software or creating derivative
  works of it. It does not say whether generated bindings are such a work.
- `winit`, `softbuffer` and `arboard` use `objc2` on macOS, so a program built on them ships it.

### Decision

Keep shipping the macOS binary. **Whether the bindings may be derived from the SDKs and redistributed is not settled**,
and the notices do not settle it either: they carry the crates' licence texts only.

A smaller uncertainty remains about those texts. The locked crates ship none, so the archive uses the MIT text of the
last revision that had one (`ci/licenses/objc2-MIT.txt`). Upstream added new texts later (`ee9a7ada`, 2026-03-18) with
another copyright line, and its maintainer says (issue 826) that the old versions are licensed as their `license` field
says but that those lines are probably not a complete list of holders.

## Consequences

- A new `wayland-protocols-plasma` with the same two files keeps passing; one that changes them fails `cargo deny`, and
  its licence has to be read again.
- #537 follows `winit` 4833, `wayland-rs` 796 and `objc2` 895, and rechecks on every `winit` or `objc2` update.
