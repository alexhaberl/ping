//! pingtool - GUI that monitors many hosts with ICMP echo.
//!
//! Usage:
//!
//!     pingtool [--hosts FILE]

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod detail;
mod dialogs;
mod eventlog;
mod semantics;
mod summary;
mod table;

use std::path::PathBuf;

use clap::Parser;
use pingtool_core::{Settings, hostfile};

/// The renderer of this build. See the features in `Cargo.toml`.
#[cfg(any(feature = "wgpu", all(windows, not(feature = "glow"))))]
const RENDERER: eframe::Renderer = eframe::Renderer::Wgpu;
#[cfg(not(any(feature = "wgpu", all(windows, not(feature = "glow")))))]
const RENDERER: eframe::Renderer = eframe::Renderer::Glow;

/// Monitor many hosts with ICMP echo.
#[derive(Parser)]
#[command(name = "pingtool", version)]
struct Cli {
    /// Host list to load at the start: one target for each line, see the README.
    #[arg(long, value_name = "FILE")]
    hosts: Option<PathBuf>,
    /// Close the window after this time in seconds, and log the number of frames. For tests.
    #[arg(long, value_name = "S", hide = true)]
    quit_after: Option<f64>,
    /// Sort the table by the column with this key at the start, for example rtt. For tests.
    #[arg(long, value_name = "KEY", hide = true)]
    sort: Option<String>,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();

    let settings = Settings::default();
    let mut hosts = Vec::new();
    if let Some(path) = &cli.hosts {
        let text = std::fs::read_to_string(path).map_err(|err| {
            anyhow::anyhow!("Cannot read the host list {}: {err}", path.display())
        })?;
        let parsed = hostfile::parse(&text, &settings.defaults);
        for error in &parsed.errors {
            eprintln!("{}:{}: {}", path.display(), error.line, error.message);
        }
        hosts = parsed.hosts;
    }

    let sort = match cli.sort.as_deref() {
        None => None,
        Some(key) => Some(
            table::Column::from_key(key)
                .ok_or_else(|| anyhow::anyhow!("--sort {key}: no column has this key"))?,
        ),
    };

    let options = eframe::NativeOptions {
        renderer: RENDERER,
        viewport: egui::ViewportBuilder::default()
            .with_title("pingtool")
            .with_app_id("pingtool")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 400.0])
            .with_icon(app::icon()),
        ..Default::default()
    };
    eframe::run_native(
        "pingtool",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::App::new(
                cc,
                settings,
                hosts,
                cli.quit_after,
                sort,
            )))
        }),
    )
    .map_err(|err| anyhow::anyhow!("The GUI did not start: {err}"))
}
