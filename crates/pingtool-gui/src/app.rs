//! App: owns the engine handle and the view state.

use std::collections::{HashSet, VecDeque};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use egui::{RichText, Ui};
use pingtool_core::{
    Command, Engine, HostConfigWithoutId, HostId, RowSnapshot, Settings, Snapshot, StartError,
    State, format, target,
};

use crate::dialog::{Dialog, Icon, Part};
use crate::dialogs::{self, AddDialog, EditDialog, SettingsDialog, StartErrorAction};
use crate::filepicker;
use crate::semantics;
use crate::table::{Column, MenuTarget, RowAction, Table};
use crate::theme;

/// Number of frame times that the debug overlay keeps.
const FRAME_HISTORY: usize = 120;

/// Draws a text field with a magnifier at the start and a clear button at the end. The
/// clear button shows only when the field has text. Returns the response of the text.
fn search_field(ui: &mut Ui, text: &mut String, hint: &str) -> egui::Response {
    let visuals = ui.visuals().clone();
    let palette = theme::palette(visuals.dark_mode);
    let height = ui.spacing().interact_size.y;
    let mut text_response = None;
    let frame = egui::Frame::new()
        .fill(visuals.text_edit_bg_color())
        .stroke(visuals.widgets.inactive.bg_stroke)
        .corner_radius(theme::RADIUS)
        .inner_margin(egui::Margin::symmetric(4, 0))
        .show(ui, |ui| {
            ui.set_width(theme::WIDTH_FILTER);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let side = height * 0.6;
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(side, height), egui::Sense::hover());
                let stroke = egui::Stroke::new(1.5, palette.text_muted);
                let center = rect.center() - egui::vec2(side * 0.1, side * 0.1);
                let radius = side * 0.32;
                ui.painter().circle_stroke(center, radius, stroke);
                let from = center + egui::vec2(radius, radius) * 0.75;
                ui.painter()
                    .line_segment([from, from + egui::vec2(side, side) * 0.28], stroke);
                let clear_width = if text.is_empty() { 0.0 } else { height };
                let response = ui.add(
                    egui::TextEdit::singleline(text)
                        .hint_text(hint)
                        .frame(egui::Frame::NONE)
                        .desired_width(ui.available_width() - clear_width - 4.0),
                );
                if !text.is_empty() {
                    let (rect, clear) =
                        ui.allocate_exact_size(egui::vec2(height, height), egui::Sense::click());
                    let color = if clear.hovered() {
                        palette.text
                    } else {
                        palette.text_muted
                    };
                    let c = rect.center();
                    let h = height * 0.18;
                    let stroke = egui::Stroke::new(1.5, color);
                    ui.painter()
                        .line_segment([c - egui::vec2(h, h), c + egui::vec2(h, h)], stroke);
                    ui.painter()
                        .line_segment([c + egui::vec2(-h, h), c + egui::vec2(h, -h)], stroke);
                    if clear.on_hover_text("Clear the filter").clicked() {
                        text.clear();
                    }
                }
                text_response = Some(response);
            });
        });
    let response = text_response.expect("the frame draws the field");
    if response.has_focus() {
        ui.painter().rect_stroke(
            frame.response.rect,
            theme::RADIUS,
            visuals.selection.stroke,
            egui::StrokeKind::Inside,
        );
    }
    response
}

/// Writes `image` to `path` as a binary PPM image (P6). The format needs no library. The
/// screenshots of the README are converted from it.
fn write_ppm(path: &std::path::Path, image: &egui::ColorImage) -> std::io::Result<()> {
    let [width, height] = image.size;
    let mut data = format!("P6\n{width} {height}\n255\n").into_bytes();
    data.reserve(width * height * 3);
    for pixel in &image.pixels {
        data.extend_from_slice(&[pixel.r(), pixel.g(), pixel.b()]);
    }
    std::fs::write(path, data)
}

/// Returns the logo part at the point (`x`, `y`) of the 64 x 64 area of
/// `packaging/pingtool.svg`: 1 for blue, 2 for teal, 0 for nothing.
///
/// The shapes are those of the SVG: an arc of radius 24 and width 5.5 from 0 to 270
/// degrees (clockwise from 3 o'clock) with round caps, a dot of radius 7 in the center,
/// and a teal dot of radius 5 at (49, 15).
fn logo_part(x: f32, y: f32) -> u8 {
    // At 4x supersampling this runs 262,144 times before the first window.
    // Compare squared radii and omit the open upper-right quadrant of the arc.
    let dist2 = |cx: f32, cy: f32| (x - cx).powi(2) + (y - cy).powi(2);
    const HALF: f32 = 5.5 / 2.0;
    if dist2(49.0, 15.0) <= 5.0 * 5.0 {
        return 2;
    }
    let r2 = dist2(32.0, 32.0);
    if r2 <= 7.0 * 7.0 || dist2(56.0, 32.0) <= HALF * HALF || dist2(32.0, 8.0) <= HALF * HALF {
        return 1;
    }
    let arc = (24.0 - HALF).powi(2)..=(24.0 + HALF).powi(2);
    u8::from((x <= 32.0 || y >= 32.0) && arc.contains(&r2))
}

/// Returns the window icon: the logo of `packaging/pingtool.svg`, 128 x 128 pixels, with
/// smooth edges from 4 x 4 samples for each pixel.
pub fn icon() -> egui::IconData {
    const SIZE: u32 = 128;
    const SAMPLES: u32 = 4;
    let scale = 64.0 / SIZE as f32;
    let colors = [theme::ICON, theme::ICON_DOT];
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for py in 0..SIZE {
        for px in 0..SIZE {
            let mut sum = [0u32; 3];
            let mut covered = 0u32;
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = (px as f32 + (sx as f32 + 0.5) / SAMPLES as f32) * scale;
                    let y = (py as f32 + (sy as f32 + 0.5) / SAMPLES as f32) * scale;
                    let part = logo_part(x, y);
                    if part > 0 {
                        covered += 1;
                        for (s, c) in sum.iter_mut().zip(colors[usize::from(part) - 1]) {
                            *s += u32::from(c);
                        }
                    }
                }
            }
            let [r, g, b] = sum.map(|s| s.checked_div(covered).unwrap_or(0) as u8);
            let alpha = (covered * 255 / (SAMPLES * SAMPLES)) as u8;
            rgba.extend_from_slice(&[r, g, b, alpha]);
        }
    }
    egui::IconData {
        rgba,
        width: SIZE,
        height: SIZE,
    }
}

/// A file that the user selected in a file dialog.
enum Picked {
    /// Import the hosts of this file.
    Import(PathBuf),
    /// Write these hosts to this file.
    Export(PathBuf, Vec<HostConfigWithoutId>),
    /// The user closed the dialog without a file.
    Cancel,
}

/// The result of the last import, for the import dialog.
struct ImportReport {
    path: PathBuf,
    parsed: pingtool_core::hostfile::Parsed,
}

/// The smallest and the largest zoom factor. The limits of `ui.zoom` in `Settings::validate`.
const ZOOM: (f32, f32) = (0.5, 3.0);

/// Time between the last change of the host list and the write of `hosts.csv`.
const SAVE_DELAY: Duration = Duration::from_secs(2);

/// What `main` loaded before the start of the window.
pub struct Startup {
    /// The settings.
    pub settings: Settings,
    /// The hosts for the engine.
    pub hosts: Vec<HostConfigWithoutId>,
    /// The file to write the host list to. `None` if the hosts came from `--hosts`.
    pub hosts_file: Option<PathBuf>,
    /// Problems with the files, for the alert area.
    pub notices: Vec<String>,
    /// The directory of the events files, or `None`.
    pub event_dir: Option<PathBuf>,
    /// The file to write the settings to, or `None`.
    pub settings_file: Option<PathBuf>,
    /// `settings.toml` was not valid at the start. The app copies it before a write.
    pub settings_broken: bool,
}

/// Time for which the bar "Removed n hosts - Undo" stays.
const UNDO_TIME: Duration = Duration::from_secs(10);

/// The hosts of the last remove, for the undo.
struct Undo {
    hosts: Vec<HostConfigWithoutId>,
    until: Instant,
}

/// Returns the configuration of the host of `row`, without the identifier.
fn config_of(row: &RowSnapshot) -> HostConfigWithoutId {
    HostConfigWithoutId {
        target: row.target.to_string(),
        label: row.label.as_deref().map(str::to_owned),
        interval_ms: row.config.interval_ms,
        timeout_ms: row.config.timeout_ms,
        payload_len: row.config.payload_len,
        ttl: row.config.ttl,
        dont_fragment: row.config.dont_fragment,
        paused: row.config.paused,
        family: row.config.family,
    }
}

#[derive(Clone, Copy, Default)]
struct FrameTiming {
    number: u64,
    wall: Duration,
    thread_cpu: Option<Duration>,
}

impl FrameTiming {
    fn log(self) {
        let cpu = self.thread_cpu.map_or_else(
            || "unavailable".to_owned(),
            |t| format!("{:.6}", t.as_secs_f64() * 1000.0),
        );
        tracing::info!(
            frame = self.number,
            wall_ms = self.wall.as_secs_f64() * 1000.0,
            thread_cpu_ms = %cpu,
            "UI frame timing"
        );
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
    /// Keep the slowest draw even when it leaves the rolling history.
    slowest: FrameTiming,
    /// Number of frames that took at least 8 ms since the start.
    over_target: u64,
}

/// The target for the frame time with 2000 rows. See docs/spec.md section 10.3.
const FRAME_TARGET: Duration = Duration::from_millis(8);

impl Debug {
    fn record(
        &mut self,
        start: Instant,
        time: Duration,
        thread_cpu: Option<Duration>,
    ) -> FrameTiming {
        if self.frame_times.len() == FRAME_HISTORY {
            self.frame_times.pop_front();
        }
        self.frame_times.push_back(time);
        self.frame_starts.push_back(start);
        self.count += 1;
        let frame = FrameTiming {
            number: self.count,
            wall: time,
            thread_cpu,
        };
        if time > self.slowest.wall {
            self.slowest = frame;
        }
        self.over_target += u64::from(time >= FRAME_TARGET);
        while self
            .frame_starts
            .front()
            .is_some_and(|t| start.duration_since(*t) > Duration::from_secs(1))
        {
            self.frame_starts.pop_front();
        }
        frame
    }
}

/// The application state of the GUI.
pub struct App {
    engine: Option<Engine>,
    start_error: Option<StartError>,
    exe: String,
    settings: Settings,
    /// The newest snapshot. The engine replaces it at most each `ui.publish_ms()`.
    snapshot: Arc<Snapshot>,
    event_filter: crate::eventlog::EventFilter,
    /// The event panel is open. It starts collapsed.
    events_open: bool,
    show_events: bool,
    show_debug: bool,
    debug: Debug,
    started: Instant,
    quit_after: Option<Duration>,
    /// Write a screenshot to this file 1 s before `quit_after`. The flag is true after the
    /// request.
    pub screenshot: Option<(PathBuf, bool)>,
    /// Select the host with this target when it shows in the snapshot.
    pub select_target: Option<String>,
    /// The dialog to open when the table has rows: settings, add, edit, or import. For
    /// screenshots.
    pub open_dialog: Option<String>,
    /// Text buffer for numbers. The app uses it again in each frame.
    text: String,
    /// The host table.
    table: Table,
    /// Set by Ctrl+F. The filter field takes the focus in the next frame.
    focus_filter: bool,
    /// The text of the add field.
    add_text: String,
    /// The error of the last entry in the add field.
    add_error: Option<String>,
    add_dialog: AddDialog,
    /// Hosts with a pause that the snapshot does not show yet.
    pausing: HashSet<HostId>,
    /// The snapshot number at the time of the last pause.
    pausing_seq: u64,
    undo: Option<Undo>,
    /// The file that keeps the host list, or `None`.
    hosts_file: Option<PathBuf>,
    /// The time of the first change of the host list since the last write.
    dirty_since: Option<Instant>,
    /// The time of the last change of the host list.
    last_change: Option<Instant>,
    /// Problems with the files. The alert area shows them until the user closes them.
    notices: Vec<String>,
    edit_dialog: EditDialog,
    settings_dialog: SettingsDialog,
    settings_file: Option<PathBuf>,
    settings_broken: bool,
    /// The zoom factor that the app gave to egui last.
    applied_zoom: f32,
    /// The theme that the app gave to egui last.
    applied_theme: pingtool_core::model::ThemeMode,
    /// The file dialog thread sends the selected file through this channel.
    picked: (
        std::sync::mpsc::Sender<Picked>,
        std::sync::mpsc::Receiver<Picked>,
    ),
    /// A file dialog is open.
    picking: bool,
    import_report: Option<ImportReport>,
    /// The file picker of the GUI for import and export.
    file_picker: filepicker::FilePicker,
    /// The hosts of an export while the picker is open.
    export_hosts: Option<Vec<HostConfigWithoutId>>,
    /// The folder of the last import or export in this session.
    last_dir: Option<PathBuf>,
}

/// A published snapshot is ready to draw in one pass. In egui 0.37, a zero
/// delay schedules a second repaint to settle interactions. The shortest
/// positive delay wakes the event loop once, without changing input handling.
fn request_snapshot_repaint(ctx: &egui::Context) {
    ctx.request_repaint_after_for(Duration::from_nanos(1), egui::ViewportId::ROOT);
}

impl App {
    /// Starts the engine. If the engine does not start, the app shows the start error dialog.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        startup: Startup,
        quit_after: Option<f64>,
        sort: Option<Column>,
    ) -> Self {
        let Startup {
            settings,
            hosts,
            hosts_file,
            notices,
            event_dir,
            settings_file,
            settings_broken,
        } = startup;
        let ctx = cc.egui_ctx.clone();
        let repaint = Box::new(move || request_snapshot_repaint(&ctx));
        let result = Engine::start_with_event_dir(settings.clone(), hosts, event_dir, repaint);
        let mut app = Self::without_engine(settings);
        app.hosts_file = hosts_file;
        app.settings_file = settings_file;
        app.settings_broken = settings_broken;
        // The saved zoom applies from the first frame, without a write of the settings.
        cc.egui_ctx.set_zoom_factor(app.settings.ui.zoom);
        theme::apply(&cc.egui_ctx, app.settings.ui.theme);
        app.notices = notices;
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
        let mut table = Table::new(&settings.ui.columns);
        table.widths = settings.ui.column_widths.clone();
        let zoom = settings.ui.zoom;
        let applied_theme = settings.ui.theme;
        Self {
            engine: None,
            start_error: None,
            exe: dialogs::current_exe(),
            settings,
            snapshot: Arc::new(Snapshot::empty()),
            event_filter: crate::eventlog::EventFilter::default(),
            events_open: false,
            show_events: true,
            show_debug: false,
            debug: Debug::default(),
            started: Instant::now(),
            quit_after: None,
            screenshot: None,
            select_target: None,
            open_dialog: None,
            text: String::with_capacity(256),
            table,
            focus_filter: false,
            add_text: String::new(),
            add_error: None,
            add_dialog: AddDialog::new(),
            pausing: HashSet::new(),
            pausing_seq: 0,
            undo: None,
            hosts_file: None,
            dirty_since: None,
            last_change: None,
            notices: Vec::new(),
            edit_dialog: EditDialog::default(),
            settings_dialog: SettingsDialog::default(),
            settings_file: None,
            settings_broken: false,
            applied_zoom: zoom,
            applied_theme,
            picked: std::sync::mpsc::channel(),
            picking: false,
            import_report: None,
            file_picker: filepicker::FilePicker::default(),
            export_hosts: None,
            last_dir: None,
        }
    }

    /// Returns the time after which the data is too old: 4 times the snapshot interval.
    fn stale_limit(&self) -> Duration {
        Duration::from_millis(u64::from(self.settings.ui.publish_ms()) * 4)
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
        // Keep thread clock reads and logging outside the wall-time budget.
        // Only timed test runs (--quit-after) need the extra samples.
        let cpu_start = self.quit_after.and_then(|_| crate::thread_time::now());
        let start = Instant::now();
        if let Some(engine) = &self.engine {
            self.snapshot = engine.snapshot();
            // Watchdog: if no snapshot arrives, draw again to show the data age and the
            // banner. With a working engine, the snapshots come first and this never fires.
            ui.ctx().request_repaint_after(self.stale_limit());
        }
        if self.snapshot.seq > self.pausing_seq {
            self.pausing.clear();
        }
        let stale = self.engine_stale();
        self.save_when_due(ui.ctx());
        self.zoom(ui.ctx());
        if self.settings.ui.theme != self.applied_theme {
            // The settings dialog or the View menu changed the theme.
            theme::apply(ui.ctx(), self.settings.ui.theme);
            self.applied_theme = self.settings.ui.theme;
        }
        self.table.density = self.settings.ui.density;
        // The keys of the table do not work while a dialog is open.
        self.table.keys_enabled = !(self.add_dialog.open
            || self.edit_dialog.open
            || self.settings_dialog.open
            || self.file_picker.open);
        self.table.spark_scale_ms = self.settings.ui.spark_scale_ms;
        self.table.update_ms = self.settings.ui.publish_ms();
        if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F)) {
            self.focus_filter = true;
        }
        self.keys(ui);

        self.menu_bar(ui);
        self.status_bar(ui);
        self.top_panel(ui, stale);
        if self.show_events {
            self.events_panel(ui);
        }
        // Without a selection, the panel closes and the table gets the space. The pin keeps
        // it open.
        let pinned = self.settings.ui.detail_pinned;
        if pinned || !self.table.selection.ids.is_empty() {
            let selected = self.table.selection.first(&self.table.view.ids);
            let action = egui::Panel::right("detail")
                .resizable(true)
                .default_size(theme::WIDTH_DETAIL)
                .min_size(theme::WIDTH_DETAIL_MIN)
                .show(ui, |ui| {
                    crate::detail::show(
                        ui,
                        &self.snapshot,
                        selected,
                        self.table.selection.ids.len(),
                        &self.settings.state,
                        stale,
                        pinned,
                    )
                })
                .inner;
            match action {
                Some(crate::detail::DetailAction::Close) => {
                    self.table.selection.ids.clear();
                    self.send(Command::Select(None));
                    self.set_detail_pinned(false);
                }
                Some(crate::detail::DetailAction::Pin(pin)) => self.set_detail_pinned(pin),
                Some(crate::detail::DetailAction::Act(id, action)) => {
                    self.act_on(ui.ctx(), vec![id], action);
                }
                None => {}
            }
        }
        egui::CentralPanel::default().show(ui, |ui| {
            if self.snapshot.rows.is_empty() {
                ui.label("No hosts. Start pingtool with --hosts FILE.");
                return;
            }
            let output = self.table.show(
                ui,
                &self.snapshot,
                &self.settings.state,
                stale,
                &self.pausing,
            );
            if output.selection_changed {
                self.send(Command::Select(
                    self.table.selection.first(&self.table.view.ids),
                ));
            }
            match output.action {
                Some((action, MenuTarget::Selection)) => self.act(ui.ctx(), action),
                Some((action, MenuTarget::Host(id))) => self.act_on(ui.ctx(), vec![id], action),
                None => {}
            }
            if output.columns_changed || output.widths_changed {
                self.save_view();
            }
        });

        if let Some(hosts) = self.add_dialog.show(ui) {
            self.send(Command::Add(hosts));
        }
        if let Some((ids, patch)) = self.edit_dialog.show(ui) {
            self.send(Command::Update(ids, patch));
        }
        if let Some(settings) = self.settings_dialog.show(ui, self.show_debug) {
            self.apply_settings(settings);
        }
        if let Some(outcome) = self.file_picker.show(ui) {
            self.picked_file(ui.ctx(), outcome);
        }
        while let Ok(picked) = self.picked.1.try_recv() {
            self.picking = false;
            match picked {
                Picked::Import(path) => self.import(&path),
                Picked::Export(path, hosts) => self.export(&path, &hosts),
                Picked::Cancel => {}
            }
        }
        self.import_report_window(ui);

        if let Some(error) = &self.start_error
            && dialogs::start_error(ui, error, &self.exe) == StartErrorAction::Quit
        {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.show_debug {
            self.debug_window(ui);
        }
        if let Some(target) = &self.select_target
            && let Some(row) = self.snapshot.rows.iter().find(|r| *r.target == **target)
        {
            self.table.selection.ids = HashSet::from([row.id]);
            self.send(Command::Select(Some(row.id)));
            self.select_target = None;
            // The table for this pass has already been drawn.
            ui.ctx().request_repaint();
        }
        if !self.snapshot.rows.is_empty()
            && let Some(name) = self.open_dialog.take()
        {
            match name.as_str() {
                "settings" => self.settings_dialog.open(&self.settings),
                "add" => self.add_dialog.open(&self.settings.defaults),
                "edit" => {
                    let rows: Vec<_> = self.snapshot.rows.iter().take(3).collect();
                    self.edit_dialog.open(&rows);
                }
                "import" => self.pick_import(),
                _ => {}
            }
            ui.ctx().request_repaint();
        }
        if let Some(limit) = self.quit_after {
            let elapsed = self.started.elapsed();
            let shot_at = limit.saturating_sub(Duration::from_secs(1));
            if let Some((path, requested)) = &mut self.screenshot {
                if !*requested && elapsed >= shot_at {
                    *requested = true;
                    let path = path.clone();
                    ui.ctx().request_screenshot(move |image| {
                        if let Err(err) = write_ppm(&path, &image) {
                            tracing::error!(error = %err, "The screenshot was not written");
                        }
                    });
                    ui.ctx().request_repaint();
                } else if !*requested {
                    ui.ctx().request_repaint_after(shot_at - elapsed);
                }
            }
            if elapsed >= limit {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ui.ctx().request_repaint_after(limit - elapsed);
            }
        }
        let elapsed = start.elapsed();
        let cpu = cpu_start.and_then(|t| crate::thread_time::now()?.checked_sub(t));
        let frame = self.debug.record(start, elapsed, cpu);
        if self.quit_after.is_some() && elapsed >= FRAME_TARGET {
            frame.log();
        }
    }

    fn menu_bar(&mut self, ui: &mut Ui) {
        egui::Panel::top("menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui
                        .add_enabled(!self.picking(), egui::Button::new("Import hosts..."))
                        .clicked()
                    {
                        self.pick_import();
                    }
                    let all = self.snapshot.rows.len();
                    let selected = self.table.selection.ids.len();
                    let export_all = format!("Export all {all} hosts...");
                    if ui
                        .add_enabled(!self.picking() && all > 0, egui::Button::new(export_all))
                        .clicked()
                    {
                        let hosts = self.snapshot.rows.iter().map(config_of).collect();
                        self.pick_export(hosts);
                    }
                    let export_selected = format!("Export {selected} selected hosts...");
                    if ui
                        .add_enabled(
                            !self.picking() && selected > 0,
                            egui::Button::new(export_selected),
                        )
                        .clicked()
                    {
                        let ids: HashSet<HostId> = self.table.selection.ids.clone();
                        let hosts = self
                            .snapshot
                            .rows
                            .iter()
                            .filter(|r| ids.contains(&r.id))
                            .map(config_of)
                            .collect();
                        self.pick_export(hosts);
                    }
                    ui.separator();
                    if ui.button("Settings...").clicked() {
                        self.settings_dialog.open(&self.settings);
                    }
                    ui.separator();
                    if ui.button("Quit").clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("View", |ui| {
                    ui.menu_button("Columns", |ui| {
                        if self.table.column_menu(ui) {
                            self.save_view();
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(format!("Zoom {:.0} %", self.settings.ui.zoom * 100.0));
                        if ui.small_button("Smaller").clicked() {
                            self.settings.ui.zoom = (self.settings.ui.zoom - 0.1).max(ZOOM.0);
                        }
                        if ui.small_button("Larger").clicked() {
                            self.settings.ui.zoom = (self.settings.ui.zoom + 0.1).min(ZOOM.1);
                        }
                        if ui.small_button("100 %").clicked() {
                            self.settings.ui.zoom = 1.0;
                        }
                    })
                    .response
                    .on_hover_text("Ctrl+plus, Ctrl+minus, and Ctrl+0 also change the zoom.");
                    self.theme_menu(ui);
                    ui.separator();
                    let mut pinned = self.settings.ui.detail_pinned;
                    if ui
                        .checkbox(&mut pinned, "Keep the detail panel open")
                        .on_hover_text("Without it, the panel shows only when a host is selected.")
                        .changed()
                    {
                        self.set_detail_pinned(pinned);
                    }
                    ui.checkbox(&mut self.show_events, "Event panel");
                    ui.separator();
                    ui.checkbox(&mut self.show_debug, "Debug");
                });
                ui.menu_button("Hosts", |ui| {
                    if ui.button("Add hosts...").clicked() {
                        self.add_dialog.open(&self.settings.defaults);
                    }
                    ui.separator();
                    if ui.button("Pause all hosts").clicked() {
                        self.pause_all();
                    }
                    if ui.button("Resume all hosts").clicked() {
                        self.send(Command::ResumeAll);
                    }
                    ui.separator();
                    let stale = self.engine_stale();
                    if self.remove_down_button(ui, stale) {
                        ui.close();
                    }
                    let count = self.snapshot.rows.len();
                    let text = format!("Remove all {count} hosts");
                    if ui.add_enabled(count > 0, egui::Button::new(text)).clicked() {
                        let ids: Vec<HostId> = self.snapshot.rows.iter().map(|r| r.id).collect();
                        self.remove(&ids);
                    }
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
                    .stroke(egui::Stroke::new(theme::STROKE_STRONG, color))
                    .inner_margin(theme::MARGIN_BANNER)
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
            self.notices(ui);
            self.undo_bar(ui);
            ui.add_space(theme::GAP_ROWS);
            self.add_row(ui, stale);
            ui.add_space(theme::GAP_ROWS);
            crate::summary::show(
                ui,
                &self.snapshot.counts,
                stale,
                &mut self.table.filter.state,
            );
            self.filter_row(ui);
            ui.add_space(theme::GAP_ROWS);
        });
    }

    /// The add field and the buttons for all hosts.
    fn add_row(&mut self, ui: &mut Ui, stale: bool) {
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.add_text)
                    .hint_text("add target: name, IP, range, CIDR")
                    .desired_width(theme::WIDTH_ADD),
            );
            let entered = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if response.changed() {
                self.add_error = None;
            }
            if ui
                .button("Add")
                .on_hover_text("Add the target of the field. Enter also adds it.")
                .clicked()
                || entered
            {
                self.add_from_field();
            }
            if ui
                .button("Add hosts...")
                .on_hover_text("Add many targets, one on each line, with their settings.")
                .clicked()
            {
                self.add_dialog.open(&self.settings.defaults);
            }
            if let Some(error) = &self.add_error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            // The global actions are at the right end of the row.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("Settings...")
                    .on_hover_text("Defaults for new hosts, thresholds, name lookup, theme.")
                    .clicked()
                {
                    self.settings_dialog.open(&self.settings);
                }
                ui.separator();
                if ui
                    .button("Resume all")
                    .on_hover_text("Resume all paused hosts.")
                    .clicked()
                {
                    self.send(Command::ResumeAll);
                }
                if ui
                    .button("Pause all")
                    .on_hover_text("Stop the probes to all hosts. The counters stay.")
                    .clicked()
                {
                    self.pause_all();
                }
                ui.separator();
                self.remove_down_button(ui, stale);
            });
        });
    }

    /// Adds the hosts of the add field. A text that is not valid adds nothing.
    fn add_from_field(&mut self) {
        let text = self.add_text.trim();
        if text.is_empty() {
            return;
        }
        match target::expand(text) {
            Ok(targets) => {
                let hosts = targets
                    .iter()
                    .map(|t| HostConfigWithoutId::new(&t.to_string(), &self.settings.defaults))
                    .collect();
                self.send(Command::Add(hosts));
                self.add_text.clear();
                self.add_error = None;
            }
            Err(err) => self.add_error = Some(err.to_string()),
        }
    }

    /// The bar after a remove. It stays for 10 s.
    fn undo_bar(&mut self, ui: &mut Ui) {
        let Some(undo) = &self.undo else {
            return;
        };
        let now = Instant::now();
        if now >= undo.until {
            self.undo = None;
            return;
        }
        ui.ctx().request_repaint_after(undo.until - now);
        let count = undo.hosts.len();
        let mut clicked = false;
        egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .inner_margin(theme::MARGIN_NOTICE)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let hosts = if count == 1 {
                        "1 host".to_owned()
                    } else {
                        format!("{count} hosts")
                    };
                    ui.label(format!("Removed {hosts}"));
                    clicked = ui.button("Undo").clicked();
                });
            });
        if clicked {
            self.undo_remove();
        }
    }

    /// Adds the hosts of the last remove again, with the same configuration and new counters.
    fn undo_remove(&mut self) {
        if let Some(undo) = self.undo.take() {
            self.send(Command::Add(undo.hosts));
        }
    }

    /// Opens the file picker for an import.
    fn pick_import(&mut self) {
        self.export_hosts = None;
        self.file_picker.open(
            filepicker::Mode::Open,
            "Import hosts",
            "Import",
            &["csv", "txt"],
            self.last_dir.as_deref(),
            "",
        );
    }

    /// Opens the file picker for an export of `hosts`.
    fn pick_export(&mut self, hosts: Vec<HostConfigWithoutId>) {
        self.export_hosts = Some(hosts);
        self.file_picker.open(
            filepicker::Mode::Save,
            "Export hosts",
            "Export",
            &["csv"],
            self.last_dir.as_deref(),
            "hosts.csv",
        );
    }

    /// Uses the result of the file picker.
    fn picked_file(&mut self, ctx: &egui::Context, outcome: filepicker::Outcome) {
        self.last_dir = Some(self.file_picker.dir().to_path_buf());
        let hosts = self.export_hosts.take();
        match (outcome, hosts) {
            (filepicker::Outcome::Picked(path), Some(hosts)) => self.export(&path, &hosts),
            (filepicker::Outcome::Picked(path), None) => self.import(&path),
            (filepicker::Outcome::System, Some(hosts)) => self.system_export(ctx, hosts),
            (filepicker::Outcome::System, None) => self.system_import(ctx),
            (filepicker::Outcome::Cancel, _) => {}
        }
    }

    /// Reports whether a file picker or a system file dialog is open.
    fn picking(&self) -> bool {
        self.picking || self.file_picker.open
    }

    /// Opens the file dialog of the desktop for an import on its own thread, so that the
    /// window keeps its updates.
    fn system_import(&mut self, ctx: &egui::Context) {
        self.picking = true;
        let sender = self.picked.0.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let file = rfd::FileDialog::new()
                .set_title("Import hosts")
                .add_filter("Host list", &["csv", "txt"])
                .pick_file();
            let _ = sender.send(file.map_or(Picked::Cancel, Picked::Import));
            ctx.request_repaint();
        });
    }

    /// Opens the file dialog of the desktop for an export of `hosts` on its own thread.
    fn system_export(&mut self, ctx: &egui::Context, hosts: Vec<HostConfigWithoutId>) {
        self.picking = true;
        let sender = self.picked.0.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let file = rfd::FileDialog::new()
                .set_title("Export hosts")
                .add_filter("Host list", &["csv"])
                .set_file_name("hosts.csv")
                .save_file();
            let _ = sender.send(match file {
                Some(path) => Picked::Export(path, hosts),
                None => Picked::Cancel,
            });
            ctx.request_repaint();
        });
    }

    /// Adds the hosts of the file at `path`. Hosts that exist with the same settings are
    /// skipped. The import dialog shows the result.
    fn import(&mut self, path: &std::path::Path) {
        let text = match std::fs::read(path) {
            Ok(bytes) => pingtool_core::hostfile::decode_text(&bytes),
            Err(err) => {
                self.notices
                    .push(format!("The import of {} failed: {err}", path.display()));
                return;
            }
        };
        let existing: Vec<HostConfigWithoutId> = self.snapshot.rows.iter().map(config_of).collect();
        let parsed =
            pingtool_core::hostfile::parse_for_import(&text, &self.settings.defaults, &existing);
        if !parsed.hosts.is_empty() {
            self.send(Command::Add(parsed.hosts.clone()));
        }
        self.import_report = Some(ImportReport {
            path: path.to_path_buf(),
            parsed,
        });
    }

    /// Writes `hosts` to the file at `path`.
    fn export(&mut self, path: &std::path::Path, hosts: &[HostConfigWithoutId]) {
        match pingtool_core::config::save_hosts(path, hosts) {
            Ok(()) => self.notices.push(format!(
                "Exported {} hosts to {}.",
                hosts.len(),
                path.display()
            )),
            Err(err) => self.notices.push(format!("The export failed. {err}")),
        }
    }

    /// Shows the result of the last import until the user closes it.
    fn import_report_window(&mut self, ui: &mut Ui) {
        let Some(report) = &self.import_report else {
            return;
        };
        let event = Dialog::new("import_report", "Import", Icon::Import)
            .width(theme::WIDTH_MESSAGE)
            .show(ui.ctx(), |ui, part, footer| match part {
                Part::Body => {
                    ui.label(RichText::new(report.path.display().to_string()).monospace());
                    let parsed = &report.parsed;
                    if parsed.legacy {
                        ui.label(
                            "Target list of the old Ping Tool: only the IPv4 address of each line was read.",
                        );
                    }
                    ui.label(format!(
                        "{} hosts added, {} duplicate targets skipped, {} lines with an error",
                        parsed.hosts.len(),
                        parsed.duplicates,
                        parsed.errors.len()
                    ));
                    for error in &parsed.errors {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            format!("Line {}: {}", error.line, error.message),
                        );
                    }
                }
                Part::Footer => {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        footer.close(ui);
                    });
                }
            });
        if event.closes() {
            self.import_report = None;
        }
    }

    /// Gives the zoom of the settings to egui, or takes the zoom of the keys of egui into the
    /// settings and saves it.
    fn zoom(&mut self, ctx: &egui::Context) {
        if (self.settings.ui.zoom - self.applied_zoom).abs() > f32::EPSILON {
            // The settings dialog or the View menu changed the zoom.
            ctx.set_zoom_factor(self.settings.ui.zoom);
            self.applied_zoom = self.settings.ui.zoom;
            self.save_view();
            return;
        }
        let current = ctx.zoom_factor();
        if (current - self.applied_zoom).abs() > f32::EPSILON {
            // Ctrl+plus, Ctrl+minus, or Ctrl+0 changed the zoom.
            let zoom = current.clamp(ZOOM.0, ZOOM.1);
            if (zoom - current).abs() > f32::EPSILON {
                ctx.set_zoom_factor(zoom);
            }
            self.settings.ui.zoom = zoom;
            self.applied_zoom = zoom;
            self.save_view();
        }
    }

    /// The theme and density items of the View menu. A change is saved at once.
    fn theme_menu(&mut self, ui: &mut Ui) {
        use pingtool_core::model::{Density, ThemeMode};
        let mut ui_settings = self.settings.ui.clone();
        ui.horizontal(|ui| {
            ui.label("Theme");
            for mode in [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark] {
                ui.radio_value(&mut ui_settings.theme, mode, theme::theme_text(mode));
            }
        });
        ui.horizontal(|ui| {
            ui.label("Density");
            for density in [Density::Compact, Density::Normal, Density::Comfortable] {
                ui.radio_value(
                    &mut ui_settings.density,
                    density,
                    theme::density_text(density),
                );
            }
        })
        .response
        .on_hover_text("Row height of the table: 20, 23, or 27 points.");
        if ui_settings != self.settings.ui {
            let mut settings = self.settings.clone();
            settings.ui = ui_settings;
            self.apply_settings(settings);
        }
    }

    /// Writes the columns, their widths, and the zoom to `settings.toml`.
    fn save_view(&mut self) {
        let mut settings = self.settings.clone();
        settings.ui.columns = self.table.column_keys();
        settings.ui.column_widths = self.table.widths.clone();
        self.apply_settings(settings);
    }

    /// Uses new settings at once and writes them to `settings.toml`.
    fn apply_settings(&mut self, settings: Settings) {
        self.send(Command::SetSettings(settings.clone()));
        self.settings = settings;
        let Some(path) = self.settings_file.clone() else {
            return;
        };
        if self.settings_broken && path.exists() {
            // The user did not correct the broken file. Keep it before the write.
            match pingtool_core::config::backup(&path) {
                Ok(copy) => self
                    .notices
                    .push(format!("The old settings file is in {}.", copy.display())),
                Err(err) => {
                    self.notices.push(format!(
                        "The settings were not saved. The copy of the old file failed: {err}"
                    ));
                    return;
                }
            }
        }
        match pingtool_core::config::save_settings(&path, &self.settings) {
            Ok(()) => self.settings_broken = false,
            Err(err) => self
                .notices
                .push(format!("The settings were not saved. {err}")),
        }
    }

    /// Sends a command to the engine, if it runs. A command that changes the host list
    /// starts the delay for the write of `hosts.csv`.
    fn send(&mut self, command: Command) {
        let changes_hosts = matches!(
            command,
            Command::Add(_)
                | Command::Remove(_)
                | Command::Update(..)
                | Command::Pause(_)
                | Command::Resume(_)
                | Command::PauseAll
                | Command::ResumeAll
        );
        if let Some(engine) = &self.engine {
            engine.send(command);
            if changes_hosts {
                let now = Instant::now();
                self.dirty_since.get_or_insert(now);
                self.last_change = Some(now);
            }
        }
    }

    /// Writes `hosts.csv` 2 s after the last change.
    fn save_when_due(&mut self, ctx: &egui::Context) {
        let Some(last) = self.last_change else {
            return;
        };
        let due = last + SAVE_DELAY;
        let now = Instant::now();
        if now < due {
            ctx.request_repaint_after(due - now);
            return;
        }
        self.save_hosts();
    }

    /// Writes the hosts of the newest snapshot to `hosts.csv`.
    fn save_hosts(&mut self) {
        self.dirty_since = None;
        self.last_change = None;
        let Some(path) = &self.hosts_file else {
            return;
        };
        let hosts: Vec<HostConfigWithoutId> = self.snapshot.rows.iter().map(config_of).collect();
        match pingtool_core::config::save_hosts(path, &hosts) {
            Ok(()) => {
                tracing::info!(path = %path.display(), hosts = hosts.len(), "Saved the host list")
            }
            Err(err) => {
                tracing::error!(error = %err, "The host list was not saved");
                self.notices
                    .push(format!("The host list was not saved. {err}"));
            }
        }
    }

    /// Shows the problems with the files. Each has a button to close it.
    fn notices(&mut self, ui: &mut Ui) {
        let mut close = None;
        for (index, notice) in self.notices.iter().enumerate() {
            egui::Frame::new()
                .fill(ui.visuals().faint_bg_color)
                .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                .inner_margin(theme::MARGIN_NOTICE)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(notice);
                        if ui.small_button("Close").clicked() {
                            close = Some(index);
                        }
                    });
                });
        }
        if let Some(index) = close {
            self.notices.remove(index);
        }
    }

    fn pause(&mut self, ids: &[HostId]) {
        self.pausing.extend(ids);
        self.pausing_seq = self.snapshot.seq;
        self.send(Command::Pause(ids.to_vec()));
    }

    fn pause_all(&mut self) {
        let ids: Vec<HostId> = self.snapshot.rows.iter().map(|r| r.id).collect();
        self.pausing.extend(&ids);
        self.pausing_seq = self.snapshot.seq;
        self.send(Command::PauseAll);
    }

    /// Removes hosts. The undo bar can add them again with the same configuration.
    fn remove(&mut self, ids: &[HostId]) {
        if ids.is_empty() {
            return;
        }
        let wanted: HashSet<HostId> = ids.iter().copied().collect();
        let hosts: Vec<HostConfigWithoutId> = self
            .snapshot
            .rows
            .iter()
            .filter(|row| wanted.contains(&row.id))
            .map(config_of)
            .collect();
        self.send(Command::Remove(ids.to_vec()));
        self.table.selection.ids.retain(|id| !wanted.contains(id));
        self.undo = Some(Undo {
            hosts,
            until: Instant::now() + UNDO_TIME,
        });
    }

    /// Draws the button "Remove DOWN hosts (n)". It is disabled when no host is `DOWN`, or
    /// when the data is old, so that it never removes hosts on a state that is not current.
    /// Returns true if the user clicked it.
    fn remove_down_button(&mut self, ui: &mut Ui, stale: bool) -> bool {
        let ids = if stale { Vec::new() } else { self.down_hosts() };
        let text = format!("Remove DOWN hosts ({})", ids.len());
        let clicked = ui
            .add_enabled(!ids.is_empty(), egui::Button::new(text))
            .on_hover_text(
                "Remove every host in the state DOWN, also hosts that are not selected or not shown. Undo is available for 10 s.",
            )
            .on_disabled_hover_text(if stale {
                "The data is old. The DOWN state is not current."
            } else {
                "No host is DOWN."
            })
            .clicked();
        if clicked {
            self.remove(&ids);
        }
        clicked
    }

    /// Returns the hosts in the state `DOWN`, in the order of the snapshot. A host that the
    /// user paused in this frame is not `DOWN` any more.
    fn down_hosts(&self) -> Vec<HostId> {
        self.snapshot
            .rows
            .iter()
            .filter(|r| r.state == State::Down && !self.pausing.contains(&r.id))
            .map(|r| r.id)
            .collect()
    }

    /// Keeps the detail panel open without a selection, or not, and saves the setting.
    fn set_detail_pinned(&mut self, pinned: bool) {
        if self.settings.ui.detail_pinned != pinned {
            let mut settings = self.settings.clone();
            settings.ui.detail_pinned = pinned;
            self.apply_settings(settings);
        }
    }

    /// Does an action of the context menu for the selected hosts.
    fn act(&mut self, ctx: &egui::Context, action: RowAction) {
        let ids = self.table.selected_in_order();
        self.act_on(ctx, ids, action);
    }

    /// Does an action for the hosts `ids`.
    fn act_on(&mut self, ctx: &egui::Context, ids: Vec<HostId>, action: RowAction) {
        if ids.is_empty() {
            return;
        }
        let rows: Vec<&RowSnapshot> = {
            let wanted: HashSet<HostId> = ids.iter().copied().collect();
            self.snapshot
                .rows
                .iter()
                .filter(|r| wanted.contains(&r.id))
                .collect()
        };
        match action {
            RowAction::Pause => self.pause(&ids),
            RowAction::Resume => self.send(Command::Resume(ids)),
            RowAction::Reset => self.send(Command::Reset(ids)),
            RowAction::Edit => self.edit_dialog.open(&rows),
            RowAction::CopyTarget => {
                let text: Vec<&str> = rows.iter().map(|r| r.target.as_ref()).collect();
                ctx.copy_text(text.join("\n"));
            }
            RowAction::CopyIp => {
                let text: Vec<String> = rows
                    .iter()
                    .map(|r| {
                        r.addr
                            .map_or_else(|| format::MISSING.to_owned(), |a| a.to_string())
                    })
                    .collect();
                ctx.copy_text(text.join("\n"));
            }
            RowAction::Remove => self.remove(&ids),
        }
    }

    /// The keys of the table. They work when no text field has the focus.
    fn keys(&mut self, ui: &Ui) {
        if ui.ctx().egui_wants_keyboard_input()
            || self.add_dialog.open
            || self.edit_dialog.open
            || self.settings_dialog.open
        {
            return;
        }
        let (space, delete, enter) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::Space),
                i.key_pressed(egui::Key::Delete),
                i.key_pressed(egui::Key::Enter),
            )
        });
        let ids = self.table.selected_in_order();
        if ids.is_empty() {
            return;
        }
        if space {
            // If all selected hosts are paused, Space resumes them. Else it pauses them.
            let wanted: HashSet<HostId> = ids.iter().copied().collect();
            let all_paused = self
                .snapshot
                .rows
                .iter()
                .filter(|r| wanted.contains(&r.id))
                .all(|r| r.config.paused || self.pausing.contains(&r.id));
            if all_paused {
                self.pausing.retain(|id| !wanted.contains(id));
                self.send(Command::Resume(ids));
            } else {
                self.pause(&ids);
            }
        } else if delete {
            self.remove(&ids);
        } else if enter {
            self.act(ui.ctx(), RowAction::Edit);
        }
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
            let response = search_field(
                ui,
                &mut self.table.filter.text,
                "Filter: target, label, IP, or name",
            );
            if self.focus_filter {
                response.request_focus();
                self.focus_filter = false;
            }
            if response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                response.surrender_focus();
            }
            let freeze = self.table.freeze;
            if ui
                .add(egui::Button::new("Freeze order").selected(freeze))
                .on_hover_text(
                    "The rows keep their order. The values still update. Click again to sort.",
                )
                .clicked()
            {
                self.table.freeze = !freeze;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let shown = self.table.view.order.len();
                let total = self.snapshot.rows.len();
                let selected = self.table.selection.ids.len();
                ui.label(format!(
                    "{shown} of {total} hosts shown, {selected} selected"
                ));
            });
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

    /// The event panel. It starts collapsed. Collapsed, it is one line high and cannot be
    /// resized. Open, it is resizable and keeps its height.
    fn events_panel(&mut self, ui: &mut Ui) {
        let panel = if self.events_open {
            egui::Panel::bottom("events")
                .resizable(true)
                .default_size(theme::HEIGHT_EVENTS)
        } else {
            egui::Panel::bottom("events_collapsed").resizable(false)
        };
        panel.show(ui, |ui| {
            crate::eventlog::show(
                ui,
                &self.snapshot.events,
                &mut self.event_filter,
                &self.table.selection.ids,
                &mut self.events_open,
            )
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
                ui.label(format!("Frames since start: {}", self.debug.count));
                ui.label(format!("Snapshot: {}", self.snapshot.seq));
                ui.label(format!(
                    "Since start: max {:.2} ms, {} of {} frames at or above 8 ms",
                    self.debug.slowest.wall.as_secs_f64() * 1000.0,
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
    }

    // With glow, on_exit gets the OpenGL context.
    #[cfg(any(not(any(windows, target_os = "macos")), feature = "glow"))]
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop();
    }

    #[cfg(all(any(windows, target_os = "macos"), not(feature = "glow")))]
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
            // The same counter numbers the timing samples. Inside ui(), egui
            // counts only completed frames and can run multiple passes per frame.
            let frames = self.debug.count;
            let times = &self.debug.frame_times;
            let mean_ms =
                (times.iter().sum::<Duration>() / times.len().max(1) as u32).as_secs_f64() * 1000.0;
            let max_ms = self.debug.slowest.wall.as_secs_f64() * 1000.0;
            let over_8ms = self.debug.over_target;
            if self.quit_after.is_some() && over_8ms == 0 && self.debug.count > 0 {
                self.debug.slowest.log();
            }
            tracing::info!(
                seconds,
                snapshots,
                frames,
                mean_ms,
                max_ms,
                over_8ms,
                "pingtool stops"
            );
            if self.dirty_since.is_some() {
                // The last change can be newer than the snapshot. Wait for one more snapshot.
                let seq = self.snapshot.seq;
                let start = Instant::now();
                while engine.snapshot().seq == seq && start.elapsed() < Duration::from_millis(1000)
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                self.snapshot = engine.snapshot();
                self.save_hosts();
            }
            engine.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::Color32;
    use pingtool_core::backend::fake::FakeBackend;
    use pingtool_core::clock::SystemClock;

    use super::*;

    /// Returns an app with an engine thread on the fake backend. No packet leaves the host.
    fn app_with_engine() -> App {
        let mut settings = Settings::default();
        settings.resolve.reverse = false;
        settings.ui.publish_ms_override = Some(50);
        let engine = Engine::start_with(
            FakeBackend::for_thread(),
            SystemClock,
            settings.clone(),
            Vec::new(),
            Box::new(|| {}),
        )
        .unwrap();
        let mut app = App::without_engine(settings);
        app.engine = Some(engine);
        app
    }

    /// Reads snapshots until `done` is true for one.
    fn wait_for(app: &mut App, done: impl Fn(&Snapshot) -> bool) {
        let start = Instant::now();
        loop {
            app.snapshot = app.engine.as_ref().unwrap().snapshot();
            if done(&app.snapshot) {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{:?}",
                app.snapshot.counts
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn select_all(app: &mut App) {
        let ids: Vec<HostId> = app.snapshot.rows.iter().map(|r| r.id).collect();
        app.table.view.ids = ids.clone();
        app.table.selection.select_all(&ids);
    }

    #[test]
    fn add_field_expands_the_prefix() {
        let mut app = app_with_engine();
        app.add_text = " 192.0.2.0/28 ".into();
        app.add_from_field();
        assert_eq!(app.add_error, None);
        assert!(app.add_text.is_empty());
        wait_for(&mut app, |s| s.rows.len() == 14);
        assert_eq!(app.snapshot.rows[0].target.as_ref(), "192.0.2.1");
        assert_eq!(app.snapshot.rows[13].target.as_ref(), "192.0.2.14");
    }

    #[test]
    fn add_field_with_an_error_adds_nothing() {
        let mut app = app_with_engine();
        app.add_text = "192.0.2.300".into();
        app.add_from_field();
        assert_eq!(
            app.add_error.as_deref(),
            Some("\"192.0.2.300\" was not an address and not a valid hostname.")
        );
        assert_eq!(
            app.add_text, "192.0.2.300",
            "the text stays for a correction"
        );
        std::thread::sleep(Duration::from_millis(100));
        wait_for(&mut app, |s| s.seq > 0);
        assert!(app.snapshot.rows.is_empty());
    }

    #[test]
    fn pause_resume_reset_remove_and_undo_on_a_selection() {
        let ctx = egui::Context::default();
        let mut app = app_with_engine();
        app.add_text = "192.0.2.0/29".into();
        app.add_from_field();
        wait_for(&mut app, |s| s.rows.len() == 6);
        let mut label = HostConfigWithoutId::new("198.51.100.7", &app.settings.defaults);
        label.label = Some("edge".into());
        label.interval_ms = 500;
        app.send(Command::Add(vec![label]));
        wait_for(&mut app, |s| s.rows.len() == 7);
        select_all(&mut app);

        app.act(&ctx, RowAction::Pause);
        assert_eq!(app.pausing.len(), 7, "PAUSED shows at once");
        wait_for(&mut app, |s| s.counts[State::Paused.index()] == 7);
        app.act(&ctx, RowAction::Resume);
        wait_for(&mut app, |s| s.counts[State::Paused.index()] == 0);
        wait_for(&mut app, |s| s.rows.iter().all(|r| r.sent >= 1));
        app.act(&ctx, RowAction::Reset);
        wait_for(&mut app, |s| {
            s.rows
                .iter()
                .all(|r| r.lost == 0 && r.state == State::Pending)
        });

        let before: Vec<HostConfigWithoutId> = app.snapshot.rows.iter().map(config_of).collect();
        let old_ids: Vec<HostId> = app.snapshot.rows.iter().map(|r| r.id).collect();
        app.act(&ctx, RowAction::Remove);
        assert!(app.table.selection.ids.is_empty());
        assert_eq!(app.undo.as_ref().unwrap().hosts.len(), 7);
        wait_for(&mut app, |s| s.rows.is_empty());

        app.undo_remove();
        assert!(app.undo.is_none());
        wait_for(&mut app, |s| s.rows.len() == 7);
        let after: Vec<HostConfigWithoutId> = app.snapshot.rows.iter().map(config_of).collect();
        assert_eq!(after, before, "the same configuration");
        assert!(
            app.snapshot.rows.iter().all(|r| !old_ids.contains(&r.id)),
            "new ids"
        );
    }

    #[test]
    fn remove_down_removes_every_down_host_and_not_the_selection() {
        let ctx = egui::Context::default();
        let mut app = app_with_engine();
        let mut settings = app.settings.clone();
        settings.state.down_after = 1;
        app.apply_settings(settings);
        // The fake backend gives no replies, so active hosts go DOWN.
        let mut hosts: Vec<HostConfigWithoutId> = ["192.0.2.1", "192.0.2.2", "192.0.2.3"]
            .iter()
            .map(|t| {
                let mut h = HostConfigWithoutId::new(t, &app.settings.defaults);
                h.interval_ms = 100;
                h.timeout_ms = 50;
                h
            })
            .collect();
        hosts[2].paused = true;
        app.send(Command::Add(hosts));
        wait_for(&mut app, |s| s.counts[State::Down.index()] == 2);
        let paused = app
            .snapshot
            .rows
            .iter()
            .find(|r| r.state == State::Paused)
            .unwrap()
            .id;
        app.table.selection.ids = HashSet::from([paused]);

        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            assert!(!app.remove_down_button(ui, true));
        });
        output.textures_delta.clear();
        assert!(app.undo.is_none(), "old data removes nothing");
        let ids = app.down_hosts();
        app.remove(&ids);
        assert_eq!(app.undo.as_ref().unwrap().hosts.len(), 2);
        wait_for(&mut app, |s| s.rows.len() == 1);
        assert_eq!(app.snapshot.rows[0].id, paused);
        app.undo_remove();
        wait_for(&mut app, |s| s.rows.len() == 3);
    }

    #[test]
    fn host_list_is_saved_after_a_change_and_loads_again() {
        let dir = std::env::temp_dir().join(format!("pingtool-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = pingtool_core::config::Paths::under(&dir);
        let ctx = egui::Context::default();

        let mut app = app_with_engine();
        app.hosts_file = Some(paths.hosts());
        app.add_text = "192.0.2.5-7".into();
        app.add_from_field();
        wait_for(&mut app, |s| s.rows.len() == 3);
        select_all(&mut app);
        app.table
            .selection
            .ids
            .retain(|id| *id == app.snapshot.rows[1].id);
        app.act(&ctx, RowAction::Pause);
        wait_for(&mut app, |s| s.counts[State::Paused.index()] == 1);

        // Before the delay nothing is written. After the delay the file has the hosts.
        app.save_when_due(&ctx);
        assert!(!paths.hosts().exists());
        app.last_change = Some(Instant::now() - SAVE_DELAY);
        app.save_when_due(&ctx);
        assert!(app.dirty_since.is_none());

        let loaded =
            pingtool_core::config::load_hosts(&paths.hosts(), &app.settings.defaults).unwrap();
        let expected: Vec<HostConfigWithoutId> = app.snapshot.rows.iter().map(config_of).collect();
        assert_eq!(loaded.hosts, expected);
        assert!(loaded.hosts[1].paused, "the pause is kept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn edit_of_the_interval_of_100_mixed_hosts_changes_only_the_interval() {
        let ctx = egui::Context::default();
        let mut app = app_with_engine();
        let hosts: Vec<HostConfigWithoutId> = (0..100u32)
            .map(|i| {
                let mut host = HostConfigWithoutId::new(
                    &format!("198.51.100.{}", i + 1),
                    &app.settings.defaults,
                );
                host.interval_ms = 1000 + 100 * (i % 4);
                host.timeout_ms = 500 + 50 * (i % 3);
                host.ttl = 32 + (i % 2) as u8;
                host
            })
            .collect();
        app.send(Command::Add(hosts.clone()));
        wait_for(&mut app, |s| s.rows.len() == 100);
        select_all(&mut app);
        app.act(&ctx, RowAction::Edit);
        assert!(app.edit_dialog.open);
        assert!(
            app.edit_dialog.type_interval("2500"),
            "the intervals were mixed"
        );
        let patch = app.edit_dialog.patch().unwrap();
        let ids: Vec<HostId> = app.snapshot.rows.iter().map(|r| r.id).collect();
        app.send(Command::Update(ids, patch));
        wait_for(&mut app, |s| {
            s.rows.iter().all(|r| r.config.interval_ms == 2500)
        });
        for (row, host) in app.snapshot.rows.iter().zip(&hosts) {
            assert_eq!(row.config.timeout_ms, host.timeout_ms);
            assert_eq!(row.config.ttl, host.ttl);
            assert_eq!(row.target.as_ref(), host.target);
        }
    }

    #[test]
    fn changed_down_after_works_at_once_and_is_saved() {
        let dir = std::env::temp_dir().join(format!("pingtool-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = pingtool_core::config::Paths::under(&dir);
        let mut app = app_with_engine();
        app.settings_file = Some(paths.settings());
        let mut settings = app.settings.clone();
        settings.state.down_after = 1;
        app.apply_settings(settings);
        assert!(app.notices.is_empty(), "{:?}", app.notices);

        // The fake backend gives no reply. With down_after = 1, the first timeout gives DOWN.
        app.add_text = "192.0.2.9".into();
        app.add_from_field();
        wait_for(&mut app, |s| s.rows.first().is_some_and(|r| r.lost == 1));
        assert_eq!(app.snapshot.rows[0].state, State::Down);

        let loaded = pingtool_core::config::load_settings(&paths.settings()).unwrap();
        assert_eq!(loaded.state.down_after, 1);
        // The fast test interval is not part of the file.
        let mut expected = app.settings.clone();
        expected.ui.publish_ms_override = None;
        assert_eq!(loaded, expected);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_settings_file_is_copied_before_the_write() {
        let dir = std::env::temp_dir().join(format!("pingtool-broken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = pingtool_core::config::Paths::under(&dir);
        std::fs::create_dir_all(&paths.config_dir).unwrap();
        std::fs::write(paths.settings(), "[state\n").unwrap();
        let mut app = App::without_engine(Settings::default());
        app.settings_file = Some(paths.settings());
        app.settings_broken = true;
        app.apply_settings(Settings::default());
        let copy = paths.config_dir.join("settings.toml.bak");
        assert_eq!(std::fs::read_to_string(copy).unwrap(), "[state\n");
        assert!(pingtool_core::config::load_settings(&paths.settings()).is_ok());
        assert!(!app.settings_broken);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn columns_and_zoom_are_saved_and_used_after_a_restart() {
        let dir = std::env::temp_dir().join(format!("pingtool-view-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = pingtool_core::config::Paths::under(&dir);
        let mut app = App::without_engine(Settings::default());
        app.settings_file = Some(paths.settings());

        crate::table::set_visible(&mut app.table.columns, Column::Jitter, true);
        crate::table::move_column(&mut app.table.columns, Column::Jitter, -100);
        crate::table::set_visible(&mut app.table.columns, Column::Reason, false);
        app.table.widths.insert("target".into(), 150.0);
        app.save_view();

        // Ctrl+plus in egui changes the zoom factor of the context.
        let ctx = egui::Context::default();
        ctx.set_zoom_factor(1.25);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.draw(ui));
        output.textures_delta.clear();
        assert_eq!(app.settings.ui.zoom, 1.25);

        let loaded = pingtool_core::config::load_settings(&paths.settings()).unwrap();
        assert_eq!(loaded.ui.zoom, 1.25);
        assert_eq!(loaded.ui.columns[0], "jitter");
        assert!(!loaded.ui.columns.contains(&"reason".to_owned()));
        let restarted = App::without_engine(loaded.clone());
        assert_eq!(restarted.table.columns, app.table.columns);
        assert_eq!(loaded.ui.column_widths.get("target"), Some(&150.0));
        assert_eq!(restarted.table.widths, app.table.widths);
        assert_eq!(restarted.applied_zoom, 1.25);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_detail_pin_is_saved_and_the_panel_needs_a_selection_or_the_pin() {
        let dir = std::env::temp_dir().join(format!("pingtool-pin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let paths = pingtool_core::config::Paths::under(&dir);
        let mut app = App::without_engine(Settings::default());
        app.settings_file = Some(paths.settings());
        let ctx = egui::Context::default();
        let panel_shown = |app: &mut App| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.draw(ui));
            output.textures_delta.clear();
            format!("{:?}", output.shapes).contains("Detail")
        };
        assert!(!panel_shown(&mut app));
        app.set_detail_pinned(true);
        assert!(panel_shown(&mut app));
        let loaded = pingtool_core::config::load_settings(&paths.settings()).unwrap();
        assert!(loaded.ui.detail_pinned);
        app.set_detail_pinned(false);
        app.table.selection.ids.insert(HostId(1));
        assert!(panel_shown(&mut app));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn zoom_from_the_keys_stays_in_the_limits() {
        let mut app = App::without_engine(Settings::default());
        let ctx = egui::Context::default();
        ctx.set_zoom_factor(9.0);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.draw(ui));
        output.textures_delta.clear();
        assert_eq!(app.settings.ui.zoom, 3.0);
        // egui applies a new zoom factor in the next frame.
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.draw(ui));
        output.textures_delta.clear();
        assert_eq!(ctx.zoom_factor(), 3.0);
        assert_eq!(app.settings.ui.zoom, 3.0);
    }

    #[test]
    fn export_remove_all_and_import_give_the_same_host_list() {
        let dir = std::env::temp_dir().join(format!("pingtool-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("export.csv");
        let mut app = app_with_engine();
        let mut hosts: Vec<HostConfigWithoutId> = pingtool_core::hostfile::parse(
            "fw01.cyberdyne.example,\"core, rack 4\",500,800,64,3,1,v4\n192.0.2.0/30\n2001:db8::1,,,,1400,,,v6,1\n",
            &app.settings.defaults,
        )
        .hosts;
        hosts[1].paused = true;
        app.send(Command::Add(hosts.clone()));
        wait_for(&mut app, |s| s.rows.len() == 4);
        let before: Vec<HostConfigWithoutId> = app.snapshot.rows.iter().map(config_of).collect();
        assert_eq!(before, hosts);

        app.export(&path, &before);
        let ids: Vec<HostId> = app.snapshot.rows.iter().map(|r| r.id).collect();
        app.remove(&ids);
        wait_for(&mut app, |s| s.rows.is_empty());
        app.import(&path);
        let report = app.import_report.as_ref().unwrap();
        assert_eq!(report.parsed.hosts.len(), 4);
        assert!(report.parsed.errors.is_empty());
        wait_for(&mut app, |s| s.rows.len() == 4);
        let after: Vec<HostConfigWithoutId> = app.snapshot.rows.iter().map(config_of).collect();
        assert_eq!(after, before);

        // A second import skips all hosts as duplicates.
        app.import(&path);
        assert_eq!(app.import_report.as_ref().unwrap().parsed.duplicates, 4);
        assert!(app.import_report.as_ref().unwrap().parsed.hosts.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_reports_the_lines_with_an_error() {
        let dir = std::env::temp_dir().join(format!("pingtool-import-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("bad.csv");
        std::fs::write(&path, "192.0.2.1\n192.0.2.300\n192.0.2.2,,x\n").unwrap();
        let mut app = app_with_engine();
        app.import(&path);
        let parsed = &app.import_report.as_ref().unwrap().parsed;
        assert_eq!(parsed.hosts.len(), 1);
        let lines: Vec<u64> = parsed.errors.iter().map(|e| e.line).collect();
        assert_eq!(lines, [2, 3]);
        wait_for(&mut app, |s| s.rows.len() == 1);
        app.import(&dir.join("missing.csv"));
        assert!(app.notices.last().unwrap().starts_with("The import of"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn copy_target_and_ip() {
        let ctx = egui::Context::default();
        let mut app = app_with_engine();
        app.add_text = "192.0.2.5-6".into();
        app.add_from_field();
        wait_for(&mut app, |s| s.rows.len() == 2);
        select_all(&mut app);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            app.act(ui.ctx(), RowAction::CopyTarget)
        });
        output.textures_delta.clear();
        let copied: Vec<String> = output
            .platform_output
            .commands
            .iter()
            .filter_map(|c| match c {
                egui::OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(copied, ["192.0.2.5\n192.0.2.6"]);
    }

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
    #[cfg(target_os = "linux")]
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
    fn icon_has_the_parts_of_the_logo() {
        assert_eq!(logo_part(32.0, 32.0), 1, "center dot");
        assert_eq!(logo_part(49.0, 15.0), 2, "teal dot");
        assert_eq!(logo_part(32.0, 56.0), 1, "arc at the bottom");
        assert_eq!(logo_part(8.0, 32.0), 1, "arc at the left");
        assert_eq!(logo_part(32.0, 5.25), 1, "outer edge at the top");
        assert_eq!(logo_part(53.25, 32.0), 1, "inner edge at the right");
        assert_eq!(logo_part(34.75, 8.0), 1, "round cap at the top");
        assert_eq!(logo_part(56.0, 29.25), 1, "round cap at the right");
        assert_eq!(
            logo_part(32.0 + 17.0, 32.0 - 17.0 + 8.0),
            0,
            "gap at the top right"
        );
        assert_eq!(logo_part(1.0, 1.0), 0, "corner");
        let icon = icon();
        let alpha = |x: u32, y: u32| icon.rgba[((y * icon.width + x) * 4 + 3) as usize];
        assert_eq!(alpha(64, 64), 255);
        assert_eq!(alpha(0, 0), 0);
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
                None,
            );
        }
        assert_eq!(debug.frame_times.len(), FRAME_HISTORY);
        assert_eq!(debug.frame_starts.len(), 101);
    }

    #[test]
    fn a_snapshot_wakes_the_root_once_without_a_second_idle_frame() {
        let ctx = egui::Context::default();
        let draw = || {
            let mut output = ctx.run_ui(Default::default(), |_| {});
            output.textures_delta.clear();
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        // Let egui finish its startup repaints before the engine publishes.
        for _ in 0..3 {
            draw();
        }
        let (send, receive) = std::sync::mpsc::channel();
        ctx.set_request_repaint_callback(move |info| {
            send.send((info.viewport_id, info.delay)).unwrap();
        });
        for _ in 0..3 {
            request_snapshot_repaint(&ctx);
            let (viewport, delay) = receive.try_recv().unwrap();
            assert_eq!(viewport, egui::ViewportId::ROOT);
            assert!(delay <= Duration::from_millis(1));
            assert!(draw() > Duration::ZERO);
            assert!(receive.try_recv().is_err());
        }
    }

    #[test]
    fn frame_timing_counts_each_draw_including_a_second_layout_pass() {
        let ctx = egui::Context::default();
        let mut app = App::without_engine(Settings::default());
        let mut output = ctx.run_ui(Default::default(), |ui| {
            app.draw(ui);
            if app.debug.count == 1 {
                ui.ctx().request_discard("repeat the first layout");
            }
        });
        output.textures_delta.clear();
        assert_eq!(ctx.cumulative_frame_nr(), 1);
        assert_eq!(app.debug.count, 2);
        assert_eq!(app.debug.frame_times.len(), 2);
    }

    #[test]
    fn frame_budget_uses_wall_time_and_keeps_the_matching_cpu_sample() {
        let mut debug = Debug::default();
        let start = Instant::now();
        let cpu = Duration::from_millis(1);
        debug.record(start, FRAME_TARGET, None);
        assert_eq!(debug.over_target, 1);
        debug.record(start, Duration::from_millis(10), Some(cpu));
        for _ in 0..FRAME_HISTORY {
            debug.record(start, Duration::from_millis(2), None);
        }
        assert_eq!(debug.over_target, 2);
        assert_eq!(debug.slowest.number, 2);
        assert_eq!(debug.slowest.wall, Duration::from_millis(10));
        assert_eq!(debug.slowest.thread_cpu, Some(cpu));
    }

    #[test]
    fn color_of_the_icon_is_not_a_state_color() {
        let [r, g, b] = crate::theme::ICON;
        let blue = Color32::from_rgba_unmultiplied(r, g, b, 255);
        for state in State::ALL {
            assert_ne!(semantics::color(state, false), blue);
            assert_ne!(semantics::color(state, true), blue);
        }
    }
}
