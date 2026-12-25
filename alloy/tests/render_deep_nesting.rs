//! `alloy render` on a deeply nested page (issue #167): no stage of the
//! pipeline — parse, styled tree, cascade, layout, link regions, paint, or
//! dropping the trees — may recurse on the nesting depth. This runs the real
//! binary on a small main-thread stack.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::process::Command;

const DEPTH: usize = 5_000;

fn page(open: &str, close: &str) -> String {
    format!(
        "<!doctype html><html><body><a href=/next>{}deep{}</a></body></html>",
        open.repeat(DEPTH),
        close.repeat(DEPTH)
    )
}

/// The binary under test. On Unix its main thread gets a 1 MiB stack —
/// Windows' own default — so that recursion overflows at this depth on every
/// platform.
fn alloy() -> Command {
    let binary = env!("CARGO_BIN_EXE_alloy");
    if cfg!(unix) {
        let mut command = Command::new("sh");
        command.args(["-c", "ulimit -s 1024 && exec \"$0\" \"$@\"", binary]);
        return command;
    }
    Command::new(binary)
}

fn renders(name: &str, markup: &str) {
    let directory = std::env::temp_dir().join(format!("alloy-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("page.html");
    let output = directory.join("page.png");
    std::fs::write(&input, markup).unwrap();
    let status = alloy()
        .arg("render")
        .arg(&input)
        .arg("-o")
        .arg(&output)
        .status()
        .unwrap();
    let rendered = output.exists();
    std::fs::remove_dir_all(&directory).unwrap();
    assert!(status.success() && rendered, "{name}: {status}");
}

#[test]
fn nested_inline_elements_render() {
    renders("deep-inline", &page("<span>", "</span>"));
}

#[test]
fn nested_blocks_render() {
    renders("deep-block", &page("<div>", "</div>"));
}

#[test]
fn nested_inline_blocks_and_flex_containers_render() {
    let open = "<span style=display:inline-block><div style=display:flex>";
    renders("deep-mixed", &page(open, "</div></span>"));
}
