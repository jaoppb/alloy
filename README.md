# 🌐 Alloy

Alloy is a web browser engine written in Rust, on the way to being a browser you can reshape with
[Rhai](https://rhai.rs/) scripts.

The goal is a **Skeleton and Muscle** design: Rust owns the data structures, memory and I/O (the skeleton), and
replaceable scripts decide how the browser behaves (the muscle). That is where the project is heading, not what it does
today. [ADR-0003](docs/adr/0003-skeleton-and-muscle-domain-separation.md) describes the design.

## 🚧 Status

Alloy is pre-1.0 and not ready for everyday browsing.

What works today:

- Opening `http` and `https` pages in a native window, following links, and typing an address or a search in the address
  bar (`Ctrl+L`).
- Scrolling with the wheel, touchpad or keyboard, going back and forward (`Alt+Left`/`Alt+Right`, `Cmd+[`/`Cmd+]` on
  macOS, or the mouse buttons) and reloading (`F5` or `Ctrl+R`, `Cmd+R` on macOS). Back and forward show the last few
  pages from memory.
- Pasting, copying, cutting and selecting all in the address bar (`Ctrl+V`, `C`, `X`, `A`; `Cmd` on macOS).
- Rendering a local HTML file to a PNG, without a window.
- Parsing HTML and laying out a subset of CSS. The supported cut is listed in the
  [HTML](core/html/tests/data/MANIFEST.md) and [CSS](core/css/tests/data/MANIFEST.md) manifests.
- Running a Rhai script that builds or changes a DOM tree.

What does not work yet:

- No JavaScript: scripts in web pages do not run.
- Rendering is on the CPU only. Vulkan and OpenGL backends are planned
  ([ADR-0009](docs/adr/0009-vulkan-rendering-with-opengl-fallback.md)).
- The browser's own behaviour is not scripted yet: the interface, keyboard shortcuts and page loading are written in
  Rust. A scripted UI is planned.

## 🚀 Quick start

Linux and Apple Silicon macOS are supported; on Windows, work inside WSL2. Intel Macs are not supported
([ADR-0029](docs/adr/0029-nix-flake-as-the-required-development-environment.md)).

You need [Nix](https://nixos.org/download) with flakes enabled (`experimental-features = nix-command flakes`). The flake
provides the Rust toolchain, the tools and the native libraries.

```bash
git clone https://github.com/jaoppb/alloy.git
cd alloy
nix develop   # enters the development shell; every command below runs inside it
just setup    # installs the git hooks (only needed to contribute)
```

### Run

Open a page in a window:

```bash
just run https://example.com
```

Render an HTML file to a PNG:

```bash
just run render web-tests/showcase/article-page.html -o target/article.png
```

This reads only the file itself: styles in `<style>` and `style=` apply, but linked stylesheets and images are not
loaded.

Run a script against a DOM tree and print the resulting HTML:

```bash
just run --script scripts/hello_dom.rhai
```

`just run --help` lists the options.

### Test

```bash
just test   # the workspace tests
just gate   # the full local quality gate: formatting, lints, tests, audits and coverage
```

## 📚 Documentation

- [CONTRIBUTING.md](CONTRIBUTING.md): development setup and workflow.
- [docs/](docs/README.md): architecture, requirements and reports.
- [Architecture decision records](docs/adr/README.md): why it is built this way.
- [Roadmap](docs/reports/ROADMAP-IMPLEMENTACAO-V1.md) (in Portuguese) and
  [milestones](https://github.com/jaoppb/alloy/milestones): what is planned.

## 📄 License

[Mozilla Public License 2.0](LICENSE). Third-party files keep their own licenses, such as the
[DejaVu font](core/graphics/tests/data/fonts/LICENSE-DejaVu.txt) and the
[html5lib test data](core/html/tests/data/html5lib/LICENSE).
