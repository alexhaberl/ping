//! App: owns the engine handle and the view state.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use egui::{RichText, Ui};
use pingtool_core::{
    Command, Engine, HostConfigWithoutId, Settings, Snapshot, StartError, State, format,
};

use crate::dialogs::{self, StartErrorAction};
use crate::semantics;
use crate::table::{Column, Table};

/// Number of frame times that the debug overlay keeps.
const FRAME_HISTORY: usize = 120;

/// Returns the window icon: a ring with a dot, in a color that no state uses.
pub fn icon() -> egui::IconData {
    const SIZE: u32 = 64;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    let center = (SIZE as f32 - 1.0) / 2.0;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let r = ((x as f32 - center).powi(2) + (y as f32 - center).powi(2)).sqrt();
            let on = r <= 8.0 || (20.0..=27.0).contains(&r);
            let alpha = if on { 255 } else { 0 };
            rgba.extend_from_slice(&[0x25, 0x63, 0xEB, alpha]);
        }
    }
    egui::IconData {
        rgba,
        width: SIZE,
        height: SIZE,
    }
}

/// Values for the debug overlay.
#[derive(Default)]
struct Debug {
    /// Time of the ui code of the last frames, the newest last.
    frame_times: VecDeque<Duration>,
    /// Start times of the last frames, to compute the frames for each second.
    frame_starts: VecDeque<Instant>,
    /// Number of frames since the start.
    count: u64,
    /// The longest frame time since the start.
    max: Duration,
    /// Number of frames above the target of 8 ms since the start.
    over_target: u64,
}

/// The target for the frame time with 2000 rows. See docs/spec.md section 10.3.
const FRAME_TARGET: Duration = Duration::from_millis(8);

impl Debug {
    fn record(&mut self, start: Instant, time: Duration) {
        if self.frame_times.len() == FRAME_HISTORY {
            self.frame_times.pop_front();
        }
        self.frame_times.push_back(time);
        self.frame_starts.push_back(start);
        self.count += 1;
        self.max = self.max.max(time);
        self.over_target += u64::from(time > FRAME_TARGET);
        while self
            .frame_starts
            .front()
            .is_some_and(|t| start.duration_since(*t) > Duration::from_secs(1))
        {
            self.frame_starts.pop_front();
        }
    }
}

/// The application state of the GUI.
pub struct App {
    engine: Option<Engine>,
    start_error: Option<StartError>,
    exe: String,
    settings: Settings,
    /// The newest snapshot. The engine replaces it at most each `ui.publish_ms`.
    snapshot: Arc<Snapshot>,
    show_detail: bool,
    show_events: bool,
    show_debug: bool,
    debug: Debug,
    started: Instant,
    quit_after: Option<Duration>,
    /// Number of frames since the start. The log at the exit gives it.
    frames: u64,
    /// Text buffer for numbers. The app uses it again in each frame.
    text: String,
    /// The host table.
    table: Table,
    /// Set by Ctrl+F. The filter field takes the focus in the next frame.
    focus_filter: bool,
}

impl App {
    /// Starts the engine. If the engine does not start, the app shows the start error dialog.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        settings: Settings,
        hosts: Vec<HostConfigWithoutId>,
        quit_after: Option<f64>,
        sort: Option<Column>,
    ) -> Self {
        let ctx = cc.egui_ctx.clone();
        // The engine thread calls this after each publish. It is the only cause of a
        // repaint other than user input and the watchdog of `stale_limit`.
        let repaint = Box::new(move || ctx.request_repaint());
        let result = Engine::start(settings.clone(), hosts, repaint);
        let mut app = Self::without_engine(settings);
        app.quit_after = quit_after.map(Duration::from_secs_f64);
        if let Some(column) = sort {
            app.table.sort_by(column);
        }
        match result {
            Ok(engine) => {
                tracing::info!(backend = %engine.backend_info(), "The engine started");
                app.engine = Some(engine);
            }
            Err(err) => {
                tracing::error!(error = %err, "The engine did not start");
                app.start_error = Some(err);
            }
        }
        app
    }

    fn without_engine(settings: Settings) -> Self {
        let table = Table::new(&settings.ui.columns);
        Self {
            engine: None,
            start_error: None,
            exe: dialogs::current_exe(),
            settings,
            snapshot: Arc::new(Snapshot::empty()),
            show_detail: true,
            show_events: true,
            show_debug: false,
            debug: Debug::default(),
            started: Instant::now(),
            quit_after: None,
            frames: 0,
            text: String::with_capacity(256),
            table,
            focus_filter: false,
        }
    }

    /// Returns the time after which the data is too old: `4 * ui.publish_ms`.
    fn stale_limit(&self) -> Duration {
        Duration::from_millis(u64::from(self.settings.ui.publish_ms) * 4)
    }

    /// Returns the age of the data that the GUI shows.
    ///
    /// The engine publishes a snapshot only when something changed. So the data is as new
    /// as the newer of two times: the last snapshot and the last pass of the engine loop.
    fn data_age(&self) -> Option<Duration> {
        let engine = self.engine.as_ref()?;
        let snapshot_age = SystemTime::now()
            .duration_since(self.snapshot.taken_at)
            .unwrap_or(Duration::ZERO);
        Some(snapshot_age.min(engine.loop_age()))
    }

    /// Reports whether the engine does not update the data.
    fn engine_stale(&self) -> bool {
        self.data_age().is_some_and(|age| age > self.stale_limit())
    }

    /// Draws one frame.
    pub fn draw(&mut self, ui: &mut Ui) {
        let start = Instant::now();
        if let Some(engine) = &self.engine {
            self.snapshot = engine.snapshot();
            // Watchdog: if no snapshot arrives, draw again to show the data age and the
            // banner. With a working engine, the snapshots come first and this never fires.
            ui.ctx().request_repaint_after(self.stale_limit());
        }
        let stale = self.engine_stale();
        if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F)) {
            self.focus_filter = true;
        }

        self.menu_bar(ui);
        self.status_bar(ui);
        self.top_panel(ui, stale);
        if self.show_events {
            self.events_panel(ui);
        }
        if self.show_detail {
            egui::Panel::right("detail")
                .resizable(true)
                .default_size(280.0)
                .show(ui, |ui| {
                    ui.heading("Detail");
                    ui.label("No host selected.");
                });
        }
        egui::CentralPanel::default().show(ui, |ui| {
            if self.snapshot.rows.is_empty() {
                ui.label("No hosts. Start pingtool with --hosts FILE.");
                return;
            }
            let changed = self
                .table
                .show(ui, &self.snapshot, &self.settings.state, stale);
            if changed && let Some(engine) = &self.engine {
                engine.send(Command::Select(
                    self.table.selection.first(&self.table.view.ids),
                ));
            }
        });

        if let Some(error) = &self.start_error
            && dialogs::start_error(ui, error, &self.exe) == StartErrorAction::Quit
        {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.show_debug {
            self.debug_window(ui);
        }
        if let Some(limit) = self.quit_after {
            let elapsed = self.started.elapsed();
            if elapsed >= limit {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ui.ctx().request_repaint_after(limit - elapsed);
            }
        }
        self.debug.record(start, start.elapsed());
    }

    fn menu_bar(&mut self, ui: &mut Ui) {
        egui::Panel::top("menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("Quit").clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("View", |ui| {
                    ui.checkbox(&mut self.show_detail, "Detail panel");
                    ui.checkbox(&mut self.show_events, "Event panel");
                    ui.separator();
                    ui.checkbox(&mut self.show_debug, "Debug");
                });
                ui.menu_button("Hosts", |ui| {
                    ui.label("The host actions come with F015.");
                });
                ui.menu_button("Help", |ui| {
                    ui.label(format!("pingtool {}", env!("CARGO_PKG_VERSION")));
                });
            });
        });
    }

    /// The alert area. It is always at the same position, above the table.
    fn top_panel(&mut self, ui: &mut Ui, stale: bool) {
        egui::Panel::top("top").show(ui, |ui| {
            if stale {
                let age = self.data_age().unwrap_or_default().as_secs_f32();
                let color = semantics::color(State::Stale, ui.visuals().dark_mode);
                egui::Frame::new()
                    .stroke(egui::Stroke::new(2.0, color))
                    .inner_margin(6.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            semantics::state_cell(ui, State::Stale);
                            ui.label(
                                RichText::new(format!("Engine not updating - data age {age:.0} s"))
                                    .strong(),
                            );
                        });
                        ui.label(
                            "The values in the table are old. They do not show the current state of the hosts.",
                        );
                    });
            }
            ui.add_space(2.0);
            crate::summary::show(
                ui,
                &self.snapshot.counts,
                stale,
                &mut self.table.filter.state,
            );
            self.filter_row(ui);
            ui.add_space(2.0);
        });
    }

    /// The text filter and the option "Freeze order".
    fn filter_row(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if let Some(state) = self.table.filter.state {
                ui.label(format!("State: {}", state.as_str()));
                if ui.button("Show all states").clicked() {
                    self.table.filter.state = None;
                }
                ui.separator();
            }
            ui.label("Filter:");
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.table.filter.text)
                    .hint_text("target, label, IP, or name")
                    .desired_width(260.0),
            );
            if self.focus_filter {
                response.request_focus();
                self.focus_filter = false;
            }
            if response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                response.surrender_focus();
            }
            if ui
                .add_enabled(
                    !self.table.filter.text.is_empty(),
                    egui::Button::new("Clear"),
                )
                .clicked()
            {
                self.table.filter.text.clear();
            }
            ui.separator();
            ui.checkbox(&mut self.table.freeze, "Freeze order")
                .on_hover_text("The rows keep their order. The values still update.");
            ui.separator();
            let shown = self.table.view.order.len();
            let total = self.snapshot.rows.len();
            let selected = self.table.selection.ids.len();
            ui.label(format!(
                "{shown} of {total} hosts shown, {selected} selected"
            ));
        });
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        egui::Panel::bottom("status").show(ui, |ui| {
            let data_age = self.data_age();
            let text = &mut self.text;
            text.clear();
            match &self.engine {
                Some(engine) => {
                    let diag = &self.snapshot.diag;
                    let _ = write!(
                        text,
                        "{} | {} hosts | {:.0} sent/s | data age ",
                        engine.backend_info(),
                        self.snapshot.rows.len(),
                        diag.sends_per_s
                    );
                    match data_age {
                        Some(age) => {
                            let _ = write!(text, "{:.1} s", age.as_secs_f32());
                        }
                        None => text.push_str(format::MISSING),
                    }
                    let _ = write!(
                        text,
                        " | foreign {} | skipped {} | clock steps {} | send again {}",
                        diag.foreign, diag.skipped, diag.clock_step, diag.send_again
                    );
                }
                None => text.push_str("No ICMP socket | 0 hosts"),
            }
            ui.label(text.as_str());
        });
    }

    fn events_panel(&mut self, ui: &mut Ui) {
        egui::Panel::bottom("events")
            .resizable(true)
            .default_size(120.0)
            .show(ui, |ui| {
                let events = &self.snapshot.events;
                egui::CollapsingHeader::new(format!("Events ({})", events.len()))
                    .default_open(true)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            for event in events.iter().rev().take(50) {
                                ui.horizontal(|ui| {
                                    ui.label(format::rfc3339_utc(event.time));
                                    ui.label(event.target.as_ref());
                                    semantics::state_cell(ui, event.from);
                                    ui.label("->");
                                    semantics::state_cell(ui, event.to);
                                    if let Some(reason) = &event.reason {
                                        ui.label(reason.as_ref());
                                    }
                                });
                            }
                        });
                    });
            });
    }

    fn debug_window(&mut self, ui: &mut Ui) {
        let mut open = self.show_debug;
        egui::Window::new("Debug")
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                let times = &self.debug.frame_times;
                let last = times.back().copied().unwrap_or_default();
                let max = times.iter().max().copied().unwrap_or_default();
                let mean = times.iter().sum::<Duration>() / times.len().max(1) as u32;
                ui.label(format!(
                    "Frame time (ui code): last {:.2} ms, mean {:.2} ms, max {:.2} ms",
                    last.as_secs_f64() * 1000.0,
                    mean.as_secs_f64() * 1000.0,
                    max.as_secs_f64() * 1000.0
                ));
                ui.label(format!(
                    "Frames in the last second: {}",
                    self.debug.frame_starts.len()
                ));
                ui.label(format!(
                    "Frames since start: {}",
                    ui.ctx().cumulative_frame_nr()
                ));
                ui.label(format!("Snapshot: {}", self.snapshot.seq));
                ui.label(format!(
                    "Since start: max {:.2} ms, {} of {} frames above 8 ms",
                    self.debug.max.as_secs_f64() * 1000.0,
                    self.debug.over_target,
                    self.debug.count
                ));
                ui.separator();
                semantics::gallery(ui);
            });
        self.show_debug = open;
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
        self.frames = ui.ctx().cumulative_frame_nr();
    }

    // eframe has the glow renderer on all targets except Windows without the feature `glow`.
    // With glow, on_exit gets the OpenGL context.
    #[cfg(any(not(windows), feature = "glow"))]
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop();
    }

    #[cfg(all(windows, not(feature = "glow")))]
    fn on_exit(&mut self) {
        self.stop();
    }
}

impl App {
    /// Stops the engine thread.
    fn stop(&mut self) {
        if let Some(engine) = self.engine.take() {
            let seconds = self.started.elapsed().as_secs_f64();
            let snapshots = self.snapshot.seq;
            let frames = self.frames;
            let times = &self.debug.frame_times;
            let mean_ms =
                (times.iter().sum::<Duration>() / times.len().max(1) as u32).as_secs_f64() * 1000.0;
            let max_ms = self.debug.max.as_secs_f64() * 1000.0;
            let over_8ms = self.debug.over_target;
            tracing::info!(
                seconds,
                snapshots,
                frames,
                mean_ms,
                max_ms,
                over_8ms,
                "pingtool stops"
            );
            engine.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::Color32;

    use super::*;

    /// Draws `frames` frames of `app` without a window and returns the text of all labels.
    fn render(app: &mut App, frames: usize) -> String {
        let ctx = egui::Context::default();
        let mut text = String::new();
        for _ in 0..frames {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.draw(ui));
            output.textures_delta.clear();
            text = format!("{:?}", output.shapes);
        }
        text
    }

    #[test]
    fn start_error_shows_the_privilege_dialog() {
        let mut app = App::without_engine(Settings::default());
        app.start_error = Some(StartError::NoIcmpPermission {
            detail: "Operation not permitted (os error 1)".into(),
        });
        let shapes = render(&mut app, 2);
        assert!(
            shapes.contains("No permission for ICMP"),
            "the heading is missing"
        );
        assert!(shapes.contains("ping_group_range"));
        assert!(
            shapes.contains(&app.exe),
            "the dialog gives the real binary path"
        );
        assert!(shapes.contains("No ICMP socket | 0 hosts"));
    }

    #[test]
    fn other_start_error_shows_its_text() {
        let mut app = App::without_engine(Settings::default());
        app.start_error = Some(StartError::Thread(
            "Resource temporarily unavailable".into(),
        ));
        let shapes = render(&mut app, 2);
        assert!(shapes.contains("The engine did not start"));
        assert!(shapes.contains("Resource temporarily unavailable"));
    }

    #[test]
    fn stale_limit_is_four_publish_intervals() {
        let app = App::without_engine(Settings::default());
        assert_eq!(app.stale_limit(), Duration::from_millis(1000));
        assert!(!app.engine_stale(), "no engine is not a stale engine");
    }

    #[test]
    fn icon_has_the_size_of_its_pixels() {
        let icon = icon();
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
        assert_eq!(icon.width % 4, 0);
    }

    #[test]
    fn debug_counts_the_frames_of_the_last_second() {
        let mut debug = Debug::default();
        let start = Instant::now();
        for i in 0..200u64 {
            debug.record(
                start + Duration::from_millis(i * 10),
                Duration::from_micros(i),
            );
        }
        assert_eq!(debug.frame_times.len(), FRAME_HISTORY);
        assert_eq!(debug.frame_starts.len(), 101);
    }

    #[test]
    fn color_of_the_icon_is_not_a_state_color() {
        let blue = Color32::from_rgb(0x25, 0x63, 0xEB);
        for state in State::ALL {
            assert_ne!(semantics::color(state, false), blue);
            assert_ne!(semantics::color(state, true), blue);
        }
    }
}
