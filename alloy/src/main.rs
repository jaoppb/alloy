//! Alloy CLI — entry point.
//!
//! Features:
//! - `alloy` with no arguments opens the page saved by the last session (#501),
//!   or prints help and exits cleanly (code 0) when there is none.
//! - `alloy --script <path>` compiles the file with [`RhaiEngine`], runs it
//!   under the execution-limit sandbox with a bound DOM tree (`DOM_READ | DOM_MUTATE`),
//!   logs any non-unit return value via [`tracing`], and prints serialized HTML.
//! - `alloy render <file.html> -o <out.png> [--width W] [--height H]` renders
//!   HTML directly to a PNG file using the headless pipeline.
//! - `alloy <url>` opens a native window and renders the page at `url`
//!   (v0.5 Phase I4) — real network I/O and a real display, so this path has
//!   no automated coverage; the golden e2e suite (`alloy/tests/e2e_golden.rs`)
//!   exercises the same [`alloy::BrowserApp`] loop over mocks instead.
//!   `ALLOY_LOG=alloy=debug,network=debug alloy <url> 2>alloy.log` reports how
//!   much author CSS survived the v0.5 cut (stylesheet fetches, rules kept vs.
//!   dropped, the final `css cascade input`).

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use alloy::error::AlloyError;
use alloy::infrastructure::{
    DefaultKeymapSource, HistoryFile, SessionClock, SleepPause, ThreadClipboard,
    ThreadFetchExecutor, ThreadHistoryWriter,
};
use alloy::logging;
use alloy::{
    BrowserApp, BrowserServices, ClipboardAccess, HISTORY_VARIABLE, NoClipboard, RenderOptions,
    Start, default_runtime_font_provider, history_wanted, initial_window_attributes,
    render_html_with_font_provider, resolve_keymap, software_compositor,
};
use clap::{Args, CommandFactory, Parser, Subcommand};
use clipboard::{ClipboardError, open_system_clipboard};
use dom::serialize_html;
use engine::profiles;
use network::{AllowAllPolicy, RealHttpTransport, Url};
use platform::HostPlatform;
use rhai_bindings::run_dom_with_fallback;
use rhai_runtime::RhaiEngine;
use window::{SoftbufferPresenter, WindowSystem, WinitSystem};

/// The embedded default DOM script (C-09 fallback): built into the binary so a
/// muscle-script failure always has something to fall back to.
const DEFAULT_DOM_SCRIPT: &str = include_str!("../../scripts/default_dom.rhai");

/// The infinitely malleable web browser.
#[derive(Debug, Parser)]
#[command(name = "alloy", version, long_about = None, args_conflicts_with_subcommands = true)]
struct Cli {
    /// Compile and run a Rhai muscle script, then log its result.
    #[arg(long, value_name = "PATH")]
    script: Option<PathBuf>,

    /// Open a native window and render this page (v0.5 Phase I4).
    #[arg(value_name = "URL")]
    url: Option<String>,

    /// Neither restore nor save the history in this run; `ALLOY_HISTORY=off`
    /// does the same for every run.
    #[arg(long)]
    no_history: bool,

    /// Delete the saved history and exit.
    #[arg(long, conflicts_with_all = ["url", "script", "no_history"])]
    clear_history: bool,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Render an HTML file to a PNG image.
    Render(RenderArgs),
}

#[derive(Debug, Args)]
struct RenderArgs {
    /// Path to the input HTML file.
    #[arg(value_name = "FILE")]
    file: PathBuf,

    /// Output PNG path.
    #[arg(short = 'o', long = "output", value_name = "OUT")]
    output: PathBuf,

    /// Viewport width in pixels, at most 16384. The frame (width × height × 4
    /// bytes) may take at most 256 MiB.
    #[arg(long, value_name = "W", default_value_t = RenderOptions::DEFAULT_WIDTH)]
    width: u32,

    /// Viewport height in pixels, at most 16384. The frame (width × height × 4
    /// bytes) may take at most 256 MiB.
    #[arg(long, value_name = "H", default_value_t = RenderOptions::DEFAULT_HEIGHT)]
    height: u32,
}

fn main() -> ExitCode {
    logging::init();
    let cli = Cli::parse();
    match run(&cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "alloy exited with an error");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: &Cli) -> Result<(), AlloyError> {
    if let Some(Commands::Render(args)) = &cli.command {
        return run_render_command(args);
    }
    if cli.clear_history {
        HistoryFile::open(HostPlatform::new())?.clear()?;
        tracing::info!("the saved history was deleted");
        return Ok(());
    }
    if let (None, Some(path)) = (cli.url.as_deref(), cli.script.as_deref()) {
        return run_script(path);
    }
    let address = cli.url.as_deref().map(Url::parse).transpose()?;
    run_browse_command(address, cli.no_history)
}

/// The saved history, unless it is off, held by another process or unusable.
fn open_history(no_history: bool) -> Option<HistoryFile<HostPlatform>> {
    let setting = std::env::var_os(HISTORY_VARIABLE);
    if !history_wanted(no_history, setting.as_deref()) {
        return None;
    }
    match HistoryFile::open(HostPlatform::new()) {
        Ok(file) => Some(file),
        Err(error) => {
            tracing::warn!(%error, "the history is neither restored nor saved in this run");
            None
        }
    }
}

/// `alloy [url]`: a real window, real network I/O, `AllowAllPolicy` (the
/// scriptable `RequestPolicy` of v0.5 Phase M is a `rhai-bindings` concern,
/// not this binary's default). Runs until the window closes.
fn run_browse_command(address: Option<Url>, no_history: bool) -> Result<(), AlloyError> {
    let history = open_history(no_history);
    let saved = history.as_ref().map(HistoryFile::shown).unwrap_or_default();
    let crashed = history.as_ref().is_some_and(HistoryFile::crashed);
    let start = Start::of(address, &saved, crashed);
    if start == Start::Help {
        let _ = Cli::command().print_help();
        return Ok(());
    }
    let font_provider = default_runtime_font_provider();
    let compositor = software_compositor(&font_provider);
    let (fetch_executor, fetch_inbox) =
        ThreadFetchExecutor::connected(RealHttpTransport::new()?, AllowAllPolicy::new());
    let services = BrowserServices::new(
        font_provider,
        fetch_executor,
        fetch_inbox,
        SleepPause,
        Box::new(SessionClock::default()),
    );

    let mut system = WinitSystem::new()?;
    let attributes = initial_window_attributes()?;
    system.create_window(&attributes)?;
    let window_id_and_handle = system
        .window_handle()
        .map(|handle| (window::WindowId::from_raw(u64::from(handle.id())), handle));
    let Some((window_id, handle)) = window_id_and_handle else {
        return Err(AlloyError::from(window::WindowError::creation_failed(
            "no window handle after create_window succeeded",
        )));
    };
    let mut presenter = SoftbufferPresenter::new(window_id, handle)?;

    let keymap = resolve_keymap(&DefaultKeymapSource, HostPlatform::new().os());
    let mut app = BrowserApp::new(attributes.initial_size(), services, compositor, keymap)
        .with_clipboard(clipboard_of(&system));
    // Last, so that a failure to open the window is not taken for a crash.
    if let Some(file) = history {
        match ThreadHistoryWriter::spawn(file) {
            Ok(writer) => app = app.with_history(Box::new(writer), saved),
            Err(error) => tracing::warn!(%error, "the history is not saved"),
        }
    }
    let stats = match start {
        Start::Address(url) => app.run(&url, &mut system, &mut presenter)?,
        Start::Saved | Start::Help => app.resume(&mut system, &mut presenter)?,
    };
    tracing::info!(relayouts = stats.relayouts(), "browser session ended");
    Ok(())
}

/// The system clipboard of the window's display, on its own threads. A session
/// without one still browses.
fn clipboard_of(system: &WinitSystem) -> Box<dyn ClipboardAccess> {
    let display = system.display_handle();
    let opened = open_system_clipboard(Arc::clone(&display))
        .and_then(|reader| Ok((reader, open_system_clipboard(display)?)))
        .and_then(|(reader, writer)| {
            ThreadClipboard::spawn(reader, writer).map_err(|error| ClipboardError::Unavailable {
                reason: error.to_string(),
            })
        });
    match opened {
        Ok(clipboard) => Box::new(clipboard),
        Err(error) => {
            tracing::warn!(%error, "copy and paste are off");
            Box::new(NoClipboard)
        }
    }
}

fn run_render_command(args: &RenderArgs) -> Result<(), AlloyError> {
    let html = std::fs::read_to_string(&args.file).map_err(|source| AlloyError::HtmlRead {
        path: args.file.clone(),
        source,
    })?;

    let options = RenderOptions::new(args.width, args.height);
    let font_provider = default_runtime_font_provider();
    let png_bytes = render_html_with_font_provider(&html, &options, &font_provider)?;

    std::fs::write(&args.output, &png_bytes).map_err(|source| AlloyError::OutputWrite {
        path: args.output.clone(),
        source,
    })?;

    tracing::info!(
        path = %args.output.display(),
        bytes = png_bytes.len(),
        "rendered HTML to PNG"
    );

    Ok(())
}

fn run_script(path: &Path) -> Result<(), AlloyError> {
    let source = std::fs::read_to_string(path).map_err(|source| AlloyError::ScriptRead {
        path: path.to_path_buf(),
        source,
    })?;

    let engine = RhaiEngine::new();
    let (tree, value) = run_dom_with_fallback(
        &engine,
        profiles::dom_parser(),
        &source,
        Some(path),
        DEFAULT_DOM_SCRIPT,
    );

    if let Some(value) = value.filter(|value| !value.is_unit()) {
        tracing::info!(%value, "script result");
    }

    let html = serialize_html(&tree, tree.document())?;
    if !html.is_empty() {
        println!("{html}");
    }
    Ok(())
}
