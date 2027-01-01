//! pingtool - GUI that monitors many hosts with ICMP echo.
//!
//! Usage:
//!
//!     pingtool [--hosts FILE]

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod detail;
mod dialog;
mod dialogs;
mod eventlog;
mod filepicker;
mod semantics;
mod summary;
mod table;
mod theme;
mod thread_time;

use std::fmt::Write as _;
use std::path::PathBuf;

use clap::Parser;
use pingtool_core::Settings;
use pingtool_core::config::{self, Paths};

/// The renderer of this build. See the features in `Cargo.toml`.
#[cfg(any(
    feature = "wgpu",
    all(any(windows, target_os = "macos"), not(feature = "glow"))
))]
const RENDERER: eframe::Renderer = eframe::Renderer::Wgpu;
#[cfg(not(any(
    feature = "wgpu",
    all(any(windows, target_os = "macos"), not(feature = "glow"))
)))]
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
    /// Write the window as a binary PPM image to FILE 1 s before --quit-after closes it.
    /// For the screenshots of the README.
    #[arg(long, value_name = "FILE", hide = true, requires = "quit_after")]
    screenshot: Option<PathBuf>,
    /// Select the host with this target when it shows in the table. For screenshots.
    #[arg(long, value_name = "TARGET", hide = true)]
    select: Option<String>,
    /// Open a dialog at the start: settings, add, edit, or import. For screenshots.
    #[arg(long, value_name = "DIALOG", hide = true)]
    open: Option<String>,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();

    let startup = load(&cli);
    for notice in &startup.notices {
        tracing::warn!("{notice}");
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
        #[cfg(any(windows, target_os = "macos"))]
        wgpu_options: {
            let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
            #[cfg(windows)]
            let default = eframe::wgpu::Backends::DX12;
            #[cfg(target_os = "macos")]
            let default = eframe::wgpu::Backends::METAL;
            setup.instance_descriptor.backends =
                eframe::wgpu::Backends::from_env().unwrap_or(default);
            eframe::WgpuConfiguration {
                wgpu_setup: setup.into(),
                ..Default::default()
            }
        },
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
            let mut app = app::App::new(cc, startup, cli.quit_after, sort);
            app.screenshot = cli.screenshot.map(|path| (path, false));
            app.select_target = cli.select;
            app.open_dialog = cli.open;
            Ok(Box::new(app))
        }),
    )
    .map_err(|err| anyhow::anyhow!("The GUI did not start: {err}"))
}

/// Reads the settings and the host list.
///
/// With `--hosts`, the hosts come from that file, and pingtool does not write `hosts.csv`.
/// Without it, the hosts come from `hosts.csv`. A problem with a file gives a notice and
/// the defaults. pingtool does not write a broken `settings.toml`.
fn load(cli: &Cli) -> app::Startup {
    let mut notices = Vec::new();
    let paths = Paths::platform();
    let mut settings_broken = false;
    let settings = match &paths {
        Some(paths) => config::load_settings(&paths.settings()).unwrap_or_else(|err| {
            settings_broken = true;
            notices.push(format!(
                "The settings were not loaded. pingtool uses the defaults and does not change the file. {err}"
            ));
            Settings::default()
        }),
        None => {
            notices.push("The operating system gave no home directory. pingtool does not keep the host list.".to_owned());
            Settings::default()
        }
    };

    let (path, hosts_file) = match (&cli.hosts, &paths) {
        (Some(path), _) => (Some(path.clone()), None),
        (None, Some(paths)) => (Some(paths.hosts()), Some(paths.hosts())),
        (None, None) => (None, None),
    };
    let mut hosts = Vec::new();
    if let Some(path) = &path {
        match config::load_hosts(path, &settings.defaults) {
            Ok(parsed) => {
                for error in &parsed.errors {
                    eprintln!("{}:{}: {}", path.display(), error.line, error.message);
                }
                if !parsed.errors.is_empty() {
                    let count = parsed.errors.len();
                    let mut notice = if count == 1 {
                        format!(
                            "1 line of {} has an error. pingtool did not add it.",
                            path.display()
                        )
                    } else {
                        format!(
                            "{count} lines of {} have an error. pingtool did not add them.",
                            path.display()
                        )
                    };
                    // The next write of hosts.csv does not have these lines. Keep a copy.
                    if hosts_file.is_some() {
                        match config::backup(path) {
                            Ok(copy) => {
                                let _ =
                                    write!(notice, " A copy of the file is in {}.", copy.display());
                            }
                            Err(err) => {
                                let _ = write!(notice, " The copy of the file failed: {err}");
                            }
                        }
                    }
                    notices.push(notice);
                }
                hosts = parsed.hosts;
            }
            Err(err) => notices.push(format!("The host list was not loaded. {err}")),
        }
    }
    app::Startup {
        settings,
        hosts,
        hosts_file,
        notices,
        settings_file: paths.as_ref().map(Paths::settings),
        event_dir: paths.map(|paths| paths.data_dir),
        settings_broken,
    }
}
