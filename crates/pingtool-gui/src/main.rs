//! pingtool - GUI that monitors many hosts with ICMP echo.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod detail;
mod dialogs;
mod eventlog;
mod semantics;
mod summary;
mod table;

/// The renderer of this build. See the features in `Cargo.toml`.
#[cfg(any(feature = "wgpu", all(windows, not(feature = "glow"))))]
const RENDERER: eframe::Renderer = eframe::Renderer::Wgpu;
#[cfg(not(any(feature = "wgpu", all(windows, not(feature = "glow")))))]
const RENDERER: eframe::Renderer = eframe::Renderer::Glow;

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();

    let options = eframe::NativeOptions {
        renderer: RENDERER,
        ..Default::default()
    };
    eframe::run_native(
        "pingtool",
        options,
        Box::new(|_cc| Ok(Box::new(app::App::default()))),
    )
    .map_err(|err| anyhow::anyhow!("The GUI did not start: {err}"))
}
