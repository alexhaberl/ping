//! File picker in the style of the GUI, for the import and the export of host lists.
//!
//! The picker reads a folder only when the user opens it or changes the folder, the
//! filter, or the hidden-file option, never for each frame. "System dialog..." gives the
//! choice to the file dialog of the desktop (ADR-012).

use std::cmp::Ordering;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use egui::{Id, Key, Modal, RichText, Sense, Ui, Vec2};
use pingtool_core::format;

use crate::theme;

/// What the picker is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Select a file that exists.
    Open,
    /// Select a folder and type a file name. An existing file needs a second click.
    Save,
}

/// The result of the picker in one frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The user selected this file.
    Picked(PathBuf),
    /// The user wants the file dialog of the desktop.
    System,
    /// The user closed the picker.
    Cancel,
}

/// One item of a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The file name.
    pub name: String,
    /// The item is a folder.
    pub is_dir: bool,
    /// Size in bytes. 0 for a folder.
    pub size: u64,
    /// Time of the last change.
    pub modified: Option<SystemTime>,
}

/// Reads the folder `dir`: folders first, then files, each in natural order.
///
/// A name that starts with "." shows only with `hidden`. A file shows only if `extensions`
/// is empty or has its extension, without regard to case.
pub fn list(dir: &Path, hidden: bool, extensions: &[&str]) -> std::io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in std::fs::read_dir(dir)? {
        let Ok(item) = item else { continue };
        let name = item.file_name().to_string_lossy().into_owned();
        if !hidden && name.starts_with('.') {
            continue;
        }
        // `metadata` follows links, so a link to a folder is a folder.
        let Ok(meta) = std::fs::metadata(item.path()) else {
            continue;
        };
        let is_dir = meta.is_dir();
        if !is_dir && !has_extension(&name, extensions) {
            continue;
        }
        entries.push(Entry {
            name,
            is_dir,
            size: if is_dir { 0 } else { meta.len() },
            modified: meta.modified().ok(),
        });
    }
    entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        _ => crate::table::natural_cmp(&a.name, &b.name),
    });
    Ok(entries)
}

/// Reports whether `name` has one of `extensions`. An empty list permits all names.
fn has_extension(name: &str, extensions: &[&str]) -> bool {
    extensions.is_empty()
        || Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Returns the file of a save: `name` in `dir`. A name without an extension gets the
/// first of `extensions`.
pub fn save_path(dir: &Path, name: &str, extensions: &[&str]) -> PathBuf {
    let name = name.trim();
    let mut path = dir.join(name);
    if path.extension().is_none()
        && let Some(first) = extensions.first()
    {
        path.set_extension(first);
    }
    path
}

/// Writes a size in bytes as "512 B", "4.2 KiB", or "1.3 MiB".
fn size_text(bytes: u64, out: &mut String) {
    const UNITS: [&str; 4] = ["KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        let _ = write!(out, "{bytes} B");
        return;
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let _ = write!(out, "{value:.1} {}", UNITS[unit]);
}

/// Returns the home folder, or the root folder.
fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

/// The file picker. It is a modal window.
#[derive(Debug)]
pub struct FilePicker {
    /// The picker is open.
    pub open: bool,
    mode: Mode,
    title: String,
    /// The label of the main button, for example "Import".
    action: String,
    /// The extensions of the filter "Host lists".
    extensions: &'static [&'static str],
    /// Show all files, not only host lists.
    all_files: bool,
    hidden: bool,
    dir: PathBuf,
    /// The text of the path field.
    path_text: String,
    entries: Vec<Entry>,
    /// The folder could not be read.
    error: Option<String>,
    /// Index into `entries`.
    selected: Option<usize>,
    /// The file name of a save.
    file_name: String,
    /// A save to a file that exists waits for a second click.
    replace: Option<PathBuf>,
    /// Scroll the selected row into view in the next frame.
    scroll: bool,
}

impl Default for FilePicker {
    fn default() -> Self {
        Self {
            open: false,
            mode: Mode::Open,
            title: String::new(),
            action: String::new(),
            extensions: &[],
            all_files: false,
            hidden: false,
            dir: home(),
            path_text: String::new(),
            entries: Vec::new(),
            error: None,
            selected: None,
            file_name: String::new(),
            replace: None,
            scroll: false,
        }
    }
}

impl FilePicker {
    /// Opens the picker in `dir`, or in the home folder if `dir` is `None`.
    ///
    /// `file_name` is the start name of a save.
    pub fn open(
        &mut self,
        mode: Mode,
        title: &str,
        action: &str,
        extensions: &'static [&'static str],
        dir: Option<&Path>,
        file_name: &str,
    ) {
        self.open = true;
        self.mode = mode;
        self.title = title.to_owned();
        self.action = action.to_owned();
        self.extensions = extensions;
        self.file_name = file_name.to_owned();
        self.replace = None;
        let dir = dir
            .filter(|d| d.is_dir())
            .map_or_else(home, Path::to_path_buf);
        self.change_dir(dir);
    }

    /// Returns the folder that the picker shows.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Shows the folder `dir` and reads it.
    fn change_dir(&mut self, dir: PathBuf) {
        self.dir = dir;
        self.path_text = self.dir.display().to_string();
        self.selected = None;
        self.replace = None;
        self.reload();
    }

    /// Reads the folder again, for example after a change of the filter.
    fn reload(&mut self) {
        let extensions: &[&str] = if self.all_files { &[] } else { self.extensions };
        match list(&self.dir, self.hidden, extensions) {
            Ok(entries) => {
                self.entries = entries;
                self.error = None;
            }
            Err(err) => {
                self.entries.clear();
                self.error = Some(format!("{} cannot be read: {err}", self.dir.display()));
            }
        }
        self.selected = self.selected.filter(|i| *i < self.entries.len());
    }

    /// Goes to the folder above.
    fn up(&mut self) {
        if let Some(parent) = self.dir.parent() {
            self.change_dir(parent.to_path_buf());
        }
    }

    /// Opens the item at `index`: a folder shows its items, a file is the result.
    fn activate(&mut self, index: usize) -> Option<Outcome> {
        let entry = self.entries.get(index)?;
        let path = self.dir.join(&entry.name);
        if entry.is_dir {
            self.change_dir(path);
            return None;
        }
        match self.mode {
            Mode::Open => Some(Outcome::Picked(path)),
            Mode::Save => {
                self.file_name = entry.name.clone();
                self.confirm_save()
            }
        }
    }

    /// The path that the main button uses, or `None` if the button is disabled.
    fn target(&self) -> Option<PathBuf> {
        match self.mode {
            Mode::Open => {
                let entry = self.entries.get(self.selected?)?;
                (!entry.is_dir).then(|| self.dir.join(&entry.name))
            }
            Mode::Save => (!self.file_name.trim().is_empty())
                .then(|| save_path(&self.dir, &self.file_name, self.extensions)),
        }
    }

    /// Saves to the file of the name field. A file that exists needs a second click.
    fn confirm_save(&mut self) -> Option<Outcome> {
        let path = self.target()?;
        if path.is_dir() {
            self.change_dir(path);
            return None;
        }
        if path.exists() && self.replace.as_ref() != Some(&path) {
            self.replace = Some(path);
            return None;
        }
        Some(Outcome::Picked(path))
    }

    /// Goes to the path of the path field: a folder shows its items. In an import, a file
    /// is the result.
    fn go_to_path_text(&mut self) -> Option<Outcome> {
        let path = PathBuf::from(self.path_text.trim());
        if path.is_dir() {
            self.change_dir(path);
            None
        } else if self.mode == Mode::Open && path.is_file() {
            Some(Outcome::Picked(path))
        } else {
            self.error = Some(format!("{} is not a folder.", path.display()));
            None
        }
    }

    /// Shows the picker if it is open. Returns the result when the user selects a file,
    /// asks for the system dialog, or closes the picker.
    pub fn show(&mut self, ui: &mut Ui) -> Option<Outcome> {
        if !self.open {
            return None;
        }
        let mut outcome = None;
        let modal = Modal::new(Id::unique("file_picker")).show(ui.ctx(), |ui| {
            ui.set_width(theme::WIDTH_PICKER);
            ui.heading(self.title.as_str());
            outcome = self.path_bar(ui);
            ui.add_space(theme::GAP_ROWS);
            if let Some(result) = self.listing(ui) {
                outcome = Some(result);
            }
            ui.add_space(theme::GAP_ROWS);
            if let Some(result) = self.bottom(ui) {
                outcome = Some(result);
            }
        });
        if outcome.is_none() && modal.should_close() {
            outcome = Some(Outcome::Cancel);
        }
        if outcome.is_some() {
            self.open = false;
        }
        outcome
    }

    /// The buttons Up and Home, and the path field.
    fn path_bar(&mut self, ui: &mut Ui) -> Option<Outcome> {
        let mut outcome = None;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.dir.parent().is_some(), egui::Button::new("Up"))
                .on_hover_text("The folder above. Backspace also goes up.")
                .clicked()
            {
                self.up();
            }
            if ui
                .button("Home")
                .on_hover_text(home().display().to_string())
                .clicked()
            {
                self.change_dir(home());
            }
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.path_text)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(f32::INFINITY),
            );
            if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                outcome = self.go_to_path_text();
            }
        });
        outcome
    }

    /// The items of the folder, with keys for the selection.
    fn listing(&mut self, ui: &mut Ui) -> Option<Outcome> {
        let mut outcome = None;
        let height = theme::row_height(
            pingtool_core::model::Density::Compact,
            ui.text_style_height(&egui::TextStyle::Body),
        );
        if !ui.ctx().egui_wants_keyboard_input() {
            let (down, up, enter, back) = ui.input(|i| {
                (
                    i.key_pressed(Key::ArrowDown),
                    i.key_pressed(Key::ArrowUp),
                    i.key_pressed(Key::Enter),
                    i.key_pressed(Key::Backspace),
                )
            });
            let last = self.entries.len().checked_sub(1);
            if let Some(last) = last {
                if down {
                    self.selected = Some(self.selected.map_or(0, |i| (i + 1).min(last)));
                    self.scroll = true;
                }
                if up {
                    self.selected = Some(self.selected.map_or(last, |i| i.saturating_sub(1)));
                    self.scroll = true;
                }
            }
            if enter && let Some(index) = self.selected {
                outcome = self.activate(index);
            }
            if back {
                self.up();
            }
        }
        let frame = egui::Frame::new()
            .fill(ui.visuals().extreme_bg_color)
            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
            .corner_radius(theme::RADIUS)
            .inner_margin(theme::MARGIN_NOTICE);
        frame.show(ui, |ui| {
            ui.set_min_height(theme::HEIGHT_PICKER_LIST);
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            if self.entries.is_empty() && self.error.is_none() {
                ui.label(RichText::new("No folder and no host list here.").weak());
            }
            let scroll_to = std::mem::take(&mut self.scroll)
                .then_some(self.selected)
                .flatten();
            let mut clicked = None;
            let mut double = None;
            egui::ScrollArea::vertical()
                .max_height(theme::HEIGHT_PICKER_LIST)
                .auto_shrink([false, true])
                .show_rows(ui, height, self.entries.len(), |ui, range| {
                    let mut buf = String::new();
                    for index in range {
                        let entry = &self.entries[index];
                        let selected = self.selected == Some(index);
                        let response = entry_row(ui, entry, selected, height, &mut buf);
                        if scroll_to == Some(index) {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() {
                            clicked = Some(index);
                        }
                        if response.double_clicked() {
                            double = Some(index);
                        }
                    }
                });
            if let Some(index) = clicked {
                self.selected = Some(index);
                self.replace = None;
                if self.mode == Mode::Save
                    && let Some(entry) = self.entries.get(index)
                    && !entry.is_dir
                {
                    self.file_name = entry.name.clone();
                }
            }
            if let Some(index) = double {
                outcome = self.activate(index);
            }
        });
        outcome
    }

    /// The file name of a save, the filter, and the buttons.
    fn bottom(&mut self, ui: &mut Ui) -> Option<Outcome> {
        let mut outcome = None;
        if self.mode == Mode::Save {
            ui.horizontal(|ui| {
                ui.label("File name");
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.file_name).desired_width(f32::INFINITY),
                );
                if response.changed() {
                    self.replace = None;
                }
                if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    outcome = self.confirm_save();
                }
            });
        }
        if let Some(path) = &self.replace {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "{} exists. Click \"Replace\" to write over it.",
                    path.display()
                ),
            );
        }
        ui.horizontal(|ui| {
            let mut changed = false;
            let host_lists = format!("Host lists (*.{})", self.extensions.join(", *."));
            egui::ComboBox::from_id_salt("picker_filter")
                .selected_text(if self.all_files {
                    "All files"
                } else {
                    host_lists.as_str()
                })
                .show_ui(ui, |ui| {
                    changed |= ui
                        .selectable_value(&mut self.all_files, false, host_lists.as_str())
                        .changed();
                    changed |= ui
                        .selectable_value(&mut self.all_files, true, "All files")
                        .changed();
                });
            changed |= ui.checkbox(&mut self.hidden, "Hidden files").changed();
            if changed {
                self.reload();
            }
            if ui
                .button("System dialog...")
                .on_hover_text("Use the file dialog of the desktop, for example for bookmarks and network folders.")
                .clicked()
            {
                outcome = Some(Outcome::System);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if self.replace.is_some() {
                    "Replace"
                } else {
                    self.action.as_str()
                };
                let target = self.target();
                if ui
                    .add_enabled(target.is_some(), egui::Button::new(label))
                    .clicked()
                {
                    outcome = match self.mode {
                        Mode::Open => target.map(Outcome::Picked),
                        Mode::Save => self.confirm_save(),
                    };
                }
                if ui.button("Cancel").clicked() {
                    outcome = Some(Outcome::Cancel);
                }
            });
        });
        outcome
    }
}

/// Draws one item: a drawn folder or page, the name, the size, and the time of the last
/// change.
fn entry_row(
    ui: &mut Ui,
    entry: &Entry,
    selected: bool,
    height: f32,
    buf: &mut String,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let visuals = ui.visuals();
    let palette = theme::palette(visuals.dark_mode);
    if selected {
        ui.painter()
            .rect_filled(rect, theme::RADIUS_SMALL, palette.selected);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, theme::RADIUS_SMALL, palette.hover);
    }
    let text_color = visuals.text_color();
    let icon = egui::Rect::from_center_size(
        egui::pos2(rect.left() + height / 2.0, rect.center().y),
        Vec2::splat(height * 0.55),
    );
    let stroke = egui::Stroke::new(1.2, palette.text_muted);
    if entry.is_dir {
        // A folder: a box with a tab.
        let body = icon.with_min_y(icon.top() + icon.height() * 0.25);
        ui.painter()
            .rect_stroke(body, 1.0, stroke, egui::StrokeKind::Inside);
        let tab = egui::Rect::from_min_max(
            icon.left_top(),
            egui::pos2(icon.left() + icon.width() * 0.45, body.top()),
        );
        ui.painter()
            .rect_stroke(tab, 1.0, stroke, egui::StrokeKind::Inside);
    } else {
        // A page.
        let page = icon.shrink2(Vec2::new(icon.width() * 0.15, 0.0));
        ui.painter()
            .rect_stroke(page, 1.0, stroke, egui::StrokeKind::Inside);
    }
    let body = egui::TextStyle::Body.resolve(ui.style());
    let mono = egui::TextStyle::Monospace.resolve(ui.style());
    let right = rect.right() - 6.0;
    // The time of the last change, "2026-11-26 14:03", at the right end.
    buf.clear();
    if let Some(modified) = entry.modified {
        let full = format::rfc3339_local(modified);
        buf.push_str(&full.get(..16).unwrap_or(&full).replace('T', " "));
    }
    ui.painter().text(
        egui::pos2(right, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        buf.as_str(),
        mono.clone(),
        palette.text_muted,
    );
    let date_width = 130.0;
    buf.clear();
    if !entry.is_dir {
        size_text(entry.size, buf);
    }
    ui.painter().text(
        egui::pos2(right - date_width, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        buf.as_str(),
        mono,
        palette.text_muted,
    );
    let name_left = icon.right() + 6.0;
    let name_width = (right - date_width - 90.0 - name_left).max(40.0);
    let galley = ui.fonts_mut(|f| {
        let mut job =
            egui::text::LayoutJob::simple_singleline(entry.name.clone(), body, text_color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(name_width);
        f.layout_job(job)
    });
    let elided = galley.elided;
    ui.painter().galley(
        egui::pos2(name_left, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );
    if elided {
        response.on_hover_text(entry.name.as_str())
    } else {
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("pingtool-picker-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn list_shows_folders_first_and_only_host_lists() {
        let dir = temp("list");
        for file in ["b10.csv", "b9.CSV", "notes.md", "a.txt", ".hidden.csv"] {
            std::fs::write(dir.join(file), "x").unwrap();
        }
        std::fs::create_dir(dir.join("zeta")).unwrap();
        std::fs::create_dir(dir.join(".config")).unwrap();
        let names = |hidden, ext: &[&str]| -> Vec<String> {
            list(&dir, hidden, ext)
                .unwrap()
                .into_iter()
                .map(|e| e.name)
                .collect()
        };
        assert_eq!(
            names(false, &["csv", "txt"]),
            ["zeta", "a.txt", "b9.CSV", "b10.csv"]
        );
        assert_eq!(
            names(true, &["csv"]),
            [".config", "zeta", ".hidden.csv", "b9.CSV", "b10.csv"]
        );
        assert_eq!(names(false, &[]).len(), 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_path_adds_the_extension_and_existing_files_need_a_second_click() {
        let dir = temp("save");
        assert_eq!(save_path(&dir, "hosts", &["csv"]), dir.join("hosts.csv"));
        assert_eq!(save_path(&dir, " a.txt ", &["csv"]), dir.join("a.txt"));
        std::fs::write(dir.join("hosts.csv"), "x").unwrap();
        let mut picker = FilePicker::default();
        picker.open(
            Mode::Save,
            "Export",
            "Export",
            &["csv"],
            Some(&dir),
            "hosts",
        );
        assert_eq!(picker.confirm_save(), None, "the first click asks");
        assert_eq!(picker.replace, Some(dir.join("hosts.csv")));
        assert_eq!(
            picker.confirm_save(),
            Some(Outcome::Picked(dir.join("hosts.csv")))
        );
        picker.file_name = "new".into();
        assert_eq!(
            picker.confirm_save(),
            Some(Outcome::Picked(dir.join("new.csv")))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_enters_folders_and_picks_files() {
        let dir = temp("open");
        std::fs::create_dir(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub").join("h.csv"), "x").unwrap();
        let mut picker = FilePicker::default();
        picker.open(Mode::Open, "Import", "Import", &["csv"], Some(&dir), "");
        assert_eq!(picker.target(), None);
        assert_eq!(picker.activate(0), None);
        assert_eq!(picker.dir(), dir.join("sub"));
        assert_eq!(
            picker.activate(0),
            Some(Outcome::Picked(dir.join("sub").join("h.csv")))
        );
        picker.up();
        assert_eq!(picker.dir(), dir);
        picker.path_text = dir.join("missing").display().to_string();
        assert_eq!(picker.go_to_path_text(), None);
        assert!(picker.error.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn size_text_uses_binary_units() {
        let text = |b| {
            let mut s = String::new();
            size_text(b, &mut s);
            s
        };
        assert_eq!(text(512), "512 B");
        assert_eq!(text(4300), "4.2 KiB");
        assert_eq!(text(3 * 1024 * 1024), "3.0 MiB");
    }

    #[test]
    fn picker_draws_without_a_window() {
        let dir = temp("draw");
        std::fs::write(dir.join("hosts.csv"), "x").unwrap();
        let mut picker = FilePicker::default();
        picker.open(
            Mode::Save,
            "Export hosts",
            "Export",
            &["csv"],
            Some(&dir),
            "hosts.csv",
        );
        let ctx = egui::Context::default();
        let mut text = String::new();
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                assert_eq!(picker.show(ui), None);
            });
            output.textures_delta.clear();
            text = format!("{:?}", output.shapes);
        }
        for expected in [
            "Export hosts",
            "hosts.csv",
            "System dialog...",
            "File name",
            "Cancel",
        ] {
            assert!(text.contains(expected), "{expected:?} is missing");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
