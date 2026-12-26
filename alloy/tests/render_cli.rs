//! `alloy render` refuses oversized surfaces before allocating a frame (#242).
//!
//! The accepted side of each limit is asserted on `surface_size`, which only
//! validates, so no test here allocates a frame near the cap.

#![allow(clippy::unwrap_used, clippy::panic, clippy::panic_in_result_fn)]

use std::path::PathBuf;
use std::process::Command;

use alloy::RenderOptions;
use alloy::error::AlloyError;

#[test]
fn render_options_accept_both_limits_inclusively() {
    // 16384 × 4096 × 4 is exactly 256 MiB.
    for (width, height) in [(16_384, 1), (1, 16_384), (16_384, 4_096), (8_192, 8_192)] {
        assert!(
            RenderOptions::new(width, height).surface_size().is_ok(),
            "{width}×{height} is within the limits"
        );
    }
}

#[test]
fn render_options_refuse_anything_over_a_limit() {
    for (width, height) in [
        (16_385, 1),
        (1, 16_385),
        (16_384, 4_097),
        (8_193, 8_192),
        (u32::MAX, u32::MAX),
    ] {
        assert!(
            matches!(
                RenderOptions::new(width, height).surface_size(),
                Err(AlloyError::InvalidDimensions)
            ),
            "{width}×{height} is over a limit"
        );
    }
}

/// A scratch directory holding the input page, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("page.html"), "<p>hi</p>").unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn render_command_fails_on_oversized_dimensions_without_writing_output() {
    let scratch = Scratch::new("render_cli_over_limit");
    let output_path = scratch.0.join("out.png");

    let output = Command::new(env!("CARGO_BIN_EXE_alloy"))
        .arg("render")
        .arg(scratch.0.join("page.html"))
        .arg("-o")
        .arg(&output_path)
        // One pixel over the side limit: if the cap breaks, this renders a
        // small picture and fails here, instead of asking for gigabytes (#480).
        .args(["--width", "16385", "--height", "1"])
        .output()
        .unwrap();

    // A plain failure exit, not the abort an allocation failure raises.
    assert_eq!(output.status.code(), Some(1));
    let log = [output.stdout, output.stderr].concat();
    assert!(
        String::from_utf8_lossy(&log).contains("invalid surface dimensions"),
        "the error must name the cause"
    );
    assert!(!output_path.exists());
}
