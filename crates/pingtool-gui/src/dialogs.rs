//! Dialogs: add hosts, edit hosts, settings, privilege error.

use egui::{DragValue, RichText, Ui};
use pingtool_core::model::{self, Density, ResolveMode, ThemeMode, UpdateRate};
use pingtool_core::model::{HostDefaults, INTERVAL_MS, PAYLOAD_LEN_MAX, TIMEOUT_MS, TTL_MIN};
use pingtool_core::{Family, HostConfigWithoutId, Settings, StartError, hostfile};

use crate::dialog::{self, Dialog, Event, Icon, Part};
use crate::theme;

/// The dialog "Add hosts": several targets, one for each line, with common settings.
#[derive(Debug)]
pub struct AddDialog {
    /// The dialog is open.
    pub open: bool,
    text: String,
    label: String,
    values: HostDefaults,
    /// The parse result for `input`. The dialog parses again only after a change.
    parsed: Option<(String, String, HostDefaults, hostfile::Parsed)>,
}

impl AddDialog {
    /// Returns a closed dialog.
    pub fn new() -> Self {
        Self {
            open: false,
            text: String::new(),
            label: String::new(),
            values: HostDefaults::default(),
            parsed: None,
        }
    }

    /// Opens the dialog with the values of `defaults`.
    pub fn open(&mut self, defaults: &HostDefaults) {
        self.open = true;
        self.values = defaults.clone();
    }

    fn parse(&mut self) -> &hostfile::Parsed {
        let fresh = self
            .parsed
            .as_ref()
            .is_some_and(|(text, label, values, _)| {
                *text == self.text && *label == self.label && *values == self.values
            });
        if !fresh {
            let mut parsed = hostfile::parse(&self.text, &self.values);
            let label = self.label.trim();
            if !label.is_empty() {
                for host in parsed.hosts.iter_mut().filter(|h| h.label.is_none()) {
                    host.label = Some(label.to_owned());
                }
            }
            self.parsed = Some((
                self.text.clone(),
                self.label.clone(),
                self.values.clone(),
                parsed,
            ));
        }
        &self.parsed.as_ref().expect("set above").3
    }

    /// Shows the dialog if it is open. Returns the hosts to add when the user clicks Add.
    pub fn show(&mut self, ui: &mut Ui) -> Option<Vec<HostConfigWithoutId>> {
        if !self.open {
            return None;
        }
        let parsed = self.parse().clone();
        let count = parsed.hosts.len();
        let add_text = if count == 1 {
            "Add 1 host".to_owned()
        } else {
            format!("Add {count} hosts")
        };
        let dirty = !self.text.trim().is_empty();
        let event = Dialog::new("add_hosts", "Add hosts", Icon::Add)
            .width(theme::WIDTH_ADD_DIALOG)
            .dirty(dirty, count > 0)
            .show(ui.ctx(), |ui, part, footer| match part {
                Part::Body => self.body(ui, &parsed),
                Part::Footer => {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        footer.primary(ui, &add_text, count > 0);
                        footer.cancel(ui);
                    });
                }
            });
        let result = (event == Event::Primary && count > 0).then(|| parsed.hosts.clone());
        if result.is_some() || event.closes() {
            self.open = false;
        }
        if result.is_some() {
            self.text.clear();
            self.label.clear();
            self.parsed = None;
        }
        result
    }

    /// Draws the targets, the common settings, and the parse result.
    fn body(&mut self, ui: &mut Ui, parsed: &hostfile::Parsed) {
        ui.label("One target for each line: an address, a hostname, a range, or a CIDR prefix.");
        ui.label(
            RichText::new(
                "A line can also have the fields of a host list: target,label,interval_ms,...",
            )
            .weak(),
        );
        ui.add_space(4.0);
        ui.add(
            egui::TextEdit::multiline(&mut self.text)
                .hint_text("fw01.cyberdyne.example\n192.0.2.0/28\n198.51.100.7-12")
                .desired_rows(8)
                .desired_width(f32::INFINITY)
                .code_editor(),
        );
        dialog::section(ui, "Settings of the new hosts", false);
        dialog::form(ui, "add_hosts_fields", |ui| {
            dialog::label(
                ui,
                "Label",
                "A label for all new hosts that have none.",
                None,
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.label)
                    .desired_width(theme::WIDTH_NUMBER * 2.0)
                    .align(egui::Align2::LEFT_CENTER)
                    .min_size(egui::vec2(0.0, theme::HEIGHT_INPUT)),
            );
            ui.end_row();
            dialog::label(ui, "Interval", HELP_INTERVAL, None);
            ui.add(
                DragValue::new(&mut self.values.interval_ms)
                    .range(INTERVAL_MS.0..=INTERVAL_MS.1)
                    .suffix(" ms"),
            );
            ui.end_row();
            dialog::label(ui, "Timeout", HELP_TIMEOUT, None);
            ui.add(
                DragValue::new(&mut self.values.timeout_ms)
                    .range(TIMEOUT_MS.0..=TIMEOUT_MS.1)
                    .suffix(" ms"),
            );
            ui.end_row();
            dialog::label(ui, "Packet size", HELP_PAYLOAD, None);
            ui.add(
                DragValue::new(&mut self.values.payload_len)
                    .range(0..=PAYLOAD_LEN_MAX)
                    .suffix(" bytes"),
            );
            ui.end_row();
            dialog::label(ui, "TTL", HELP_TTL, None);
            ui.add(DragValue::new(&mut self.values.ttl).range(TTL_MIN..=u8::MAX));
            ui.end_row();
            dialog::label(ui, "DF flag (IPv4)", HELP_DF, None);
            ui.checkbox(&mut self.values.dont_fragment, "Set");
            ui.end_row();
            dialog::label(ui, "Address family", HELP_FAMILY, None);
            family_combo(ui, "add_family", &mut self.values.family);
            ui.end_row();
        });
        ui.add_space(8.0);
        ui.label(format!(
            "{} hosts after expansion, {} duplicate targets skipped, {} lines with an error",
            parsed.hosts.len(),
            parsed.duplicates,
            parsed.errors.len()
        ));
        for error in parsed.errors.iter().take(5) {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Line {}: {}", error.line, error.message),
            );
        }
        if parsed.errors.len() > 5 {
            ui.label(format!(
                "{} more lines with an error.",
                parsed.errors.len() - 5
            ));
        }
    }
}

impl Default for AddDialog {
    fn default() -> Self {
        Self::new()
    }
}

/// Returns the text for an address family.
pub fn family_text(family: Family) -> &'static str {
    match family {
        Family::Any => "Any (IPv4 first)",
        Family::V4 => "IPv4 only",
        Family::V6 => "IPv6 only",
    }
}

/// Draws a choice of the address family.
fn family_combo(ui: &mut Ui, id: &str, value: &mut Family) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .selected_text(family_text(*value))
        .show_ui(ui, |ui| {
            for option in [Family::Any, Family::V4, Family::V6] {
                changed |= ui
                    .selectable_value(value, option, family_text(option))
                    .changed();
            }
        });
    changed
}

/// Descriptions of the probe settings, for the hover text of the forms.
const HELP_INTERVAL: &str = "Time from the start of one probe to the start of the next.";
const HELP_TIMEOUT: &str = "Time to wait for an echo reply before the probe counts as lost.";
const HELP_PAYLOAD: &str = "Data bytes in each echo request, without the ICMP and IP headers.";
const HELP_TTL: &str = "Hop limit of each echo request.";
const HELP_DF: &str = "Set the Don't Fragment bit on IPv4 echo requests, for a path MTU test.";
const HELP_FAMILY: &str = "Which address of a hostname to ping.";

/// Returns the text of the privilege dialog for the binary at `exe`.
///
/// The text gives the two ways to permit ICMP sockets, with commands that the user can copy.
#[cfg(target_os = "linux")]
pub fn privilege_text(exe: &str) -> String {
    format!(
        "pingtool cannot open an ICMP socket.\n\
         Do one of these steps, then start pingtool again.\n\
         \n\
         Permit ping sockets for all groups (also used by the ping command):\n  \
         echo 'net.ipv4.ping_group_range = 0 2147483647' | sudo tee /etc/sysctl.d/60-ping-group.conf\n  \
         sudo sysctl --system\n\
         \n\
         Or give the binary the raw socket capability:\n  \
         sudo setcap cap_net_raw+ep {exe}\n"
    )
}

/// Returns the real path of this binary, for the setcap command.
pub fn current_exe() -> String {
    std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map(|path| path.display().to_string())
        .unwrap_or_else(|_| {
            if cfg!(windows) {
                "pingtool.exe".to_owned()
            } else {
                "/path/to/pingtool".to_owned()
            }
        })
}

/// What the user selected in the start error dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartErrorAction {
    /// No selection in this frame.
    None,
    /// Close pingtool.
    Quit,
}

/// Shows the dialog for an engine that did not start. The dialog cannot be closed, because
/// pingtool cannot do its work without the engine.
pub fn start_error(ui: &mut Ui, error: &StartError, exe: &str) -> StartErrorAction {
    let mut action = StartErrorAction::None;
    #[cfg(target_os = "linux")]
    let commands = match error {
        StartError::NoIcmpPermission { detail } => Some((privilege_text(exe), detail)),
        _ => None,
    };
    #[cfg(not(target_os = "linux"))]
    let commands: Option<(String, &String)> = {
        let _ = exe;
        None
    };
    let title = if commands.is_some() {
        "No permission for ICMP"
    } else {
        "The engine did not start"
    };
    Dialog::new("start_error", title, Icon::Warning)
        .width(theme::WIDTH_MESSAGE + 120.0)
        .closable(false)
        .show(ui.ctx(), |ui, part, _| match part {
            Part::Body => {
                if let Some((text, detail)) = &commands {
                    ui.label(RichText::new(text).monospace());
                    ui.add_space(6.0);
                    ui.label(format!("Error of the operating system: {detail}"));
                } else {
                    ui.label(error.to_string());
                }
            }
            Part::Footer => {
                if let Some((text, _)) = &commands
                    && ui.add(dialog::button("Copy commands")).clicked()
                {
                    ui.ctx().copy_text(text.clone());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(dialog::button("Quit pingtool")).clicked() {
                        action = StartErrorAction::Quit;
                    }
                });
            }
        });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_os = "linux")]
    fn privilege_text_is_that_of_the_specification() {
        let text = privilege_text("/opt/pingtool/pingtool");
        assert!(text.starts_with("pingtool cannot open an ICMP socket.\n"));
        assert!(text.contains(
            "\n  echo 'net.ipv4.ping_group_range = 0 2147483647' | sudo tee /etc/sysctl.d/60-ping-group.conf\n"
        ));
        assert!(text.contains("\n  sudo sysctl --system\n"));
        assert!(text.ends_with("\n  sudo setcap cap_net_raw+ep /opt/pingtool/pingtool\n"));
    }

    #[test]
    fn add_dialog_counts_the_hosts_and_adds_the_label() {
        let mut dialog = AddDialog::new();
        dialog.open(&HostDefaults::default());
        dialog.text = "192.0.2.0/28\n192.0.2.1\nfw01.cyberdyne.example,core\n192.0.2.300\n".into();
        dialog.label = "lab".into();
        dialog.values.interval_ms = 500;
        let parsed = dialog.parse().clone();
        assert_eq!(parsed.hosts.len(), 15);
        assert_eq!(parsed.duplicates, 1);
        assert_eq!(parsed.errors.len(), 1);
        assert_eq!(parsed.errors[0].line, 4);
        assert_eq!(parsed.hosts[0].label.as_deref(), Some("lab"));
        assert_eq!(parsed.hosts[14].label.as_deref(), Some("core"));
        assert!(parsed.hosts.iter().all(|h| h.interval_ms == 500));
    }

    fn rows(count: u64) -> Vec<pingtool_core::RowSnapshot> {
        use pingtool_core::snapshot::{HostConfigView, SPARK_LEN};
        (0..count)
            .map(|i| pingtool_core::RowSnapshot {
                id: pingtool_core::HostId(i),
                target: format!("192.0.2.{i}").into(),
                label: None,
                addr: None,
                rev_name: None,
                state: pingtool_core::State::Up,
                state_since: std::time::UNIX_EPOCH,
                reason: None,
                last_rtt_us: None,
                avg10_us: None,
                min_us: None,
                max_us: None,
                avg_us: None,
                jitter_us: None,
                loss_pct: None,
                sent: 0,
                received: 0,
                lost: 0,
                late: 0,
                reply_ttl: None,
                spark: [None; SPARK_LEN],
                spark_len: 0,
                config: HostConfigView {
                    interval_ms: 500 + 100 * (i as u32 % 3),
                    timeout_ms: 800 + (i as u32 % 2) * 100,
                    payload_len: 32,
                    ttl: 64,
                    dont_fragment: false,
                    paused: false,
                    family: Family::Any,
                },
                last_result_age_ms: 0,
            })
            .collect()
    }

    #[test]
    fn edit_of_mixed_hosts_changes_only_the_edited_field() {
        let rows = rows(100);
        let refs: Vec<_> = rows.iter().collect();
        let mut dialog = EditDialog::default();
        dialog.open(&refs);
        let interval = dialog.interval.as_mut().unwrap();
        assert!(interval.mixed, "the intervals differ");
        assert!(dialog.timeout.as_ref().unwrap().mixed);
        assert!(!dialog.ttl.as_ref().unwrap().mixed, "all TTLs are 64");
        assert_eq!(dialog.patch(), Ok(pingtool_core::HostPatch::default()));

        let interval = dialog.interval.as_mut().unwrap();
        interval.edited = true;
        interval.value = "250".into();
        let patch = dialog.patch().unwrap();
        assert_eq!(
            patch,
            pingtool_core::HostPatch {
                interval_ms: Some(250),
                ..Default::default()
            }
        );
    }

    #[test]
    fn edit_dialog_names_the_limit_in_the_error() {
        let rows = rows(1);
        let mut dialog = EditDialog::default();
        dialog.open(&[&rows[0]]);
        for (field, text, error) in [
            ("interval", "50", "Interval must be from 100 to 3600000 ms."),
            ("timeout", "abc", "Timeout must be from 50 to 30000 ms."),
            ("ttl", "0", "TTL must be from 1 to 255."),
        ] {
            let mut d = EditDialog::default();
            d.open(&[&rows[0]]);
            let target = match field {
                "interval" => d.interval.as_mut(),
                "timeout" => d.timeout.as_mut(),
                _ => d.ttl.as_mut(),
            }
            .unwrap();
            target.edited = true;
            target.value = text.into();
            assert_eq!(d.patch(), Err(vec![error.to_owned()]));
        }
        let label = dialog.label.as_mut().unwrap();
        label.edited = true;
        label.value = "  ".into();
        assert_eq!(
            dialog.patch().unwrap().label,
            Some(None),
            "an empty label removes it"
        );
    }

    #[test]
    fn settings_dialog_uses_the_limits_of_the_settings() {
        let mut dialog = SettingsDialog::default();
        dialog.open(&Settings::default());
        assert_eq!(dialog.settings(), Ok(Settings::default()));
        let set = |dialog: &mut SettingsDialog, key: &str, text: &str| {
            dialog
                .numbers
                .iter_mut()
                .find(|(k, _, _)| *k == key)
                .unwrap()
                .2 = text.into();
        };
        set(&mut dialog, "state.down_after", "0");
        assert_eq!(
            dialog.settings(),
            Err(vec![
                "DOWN after was 0. It must be from 1 to 1000.".to_owned()
            ])
        );
        set(&mut dialog, "state.down_after", "x");
        assert_eq!(
            dialog.settings(),
            Err(vec!["DOWN after: \"x\" is not a number.".to_owned()])
        );
        set(&mut dialog, "state.down_after", " 5 ");
        set(&mut dialog, "state.rtt_warn_ms", "150.5");
        let settings = dialog.settings().unwrap();
        assert_eq!(settings.state.down_after, 5);
        assert_eq!(settings.state.rtt_warn_ms, 150.5);
        assert_eq!(NUMBER_KEYS.len(), dialog.numbers.len());
    }

    #[test]
    fn settings_dialog_shows_the_sections_in_order() {
        let mut dialog = SettingsDialog::default();
        dialog.open(&Settings::default());
        let ctx = egui::Context::default();
        let mut text = String::new();
        for _ in 0..2 {
            // The body without the scroll area, so that all sections are drawn.
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                dialog.body(ui, false);
            });
            output.textures_delta.clear();
            text = format!("{:?}", output.shapes);
        }
        let mut last = 0;
        for section in SECTIONS {
            let at = text
                .find(section)
                .unwrap_or_else(|| panic!("{section} is missing"));
            assert!(at > last, "{section} is out of order");
            last = at;
        }
        for field in &NUMBER_KEYS {
            assert!(
                !field.help.is_empty() && !field.unit.is_empty(),
                "{}",
                field.key
            );
        }
        assert!(
            !text.contains("defaults.timeout_ms"),
            "no key without debug"
        );
    }

    #[test]
    fn settings_dialog_applies_only_a_change_and_restores_defaults() {
        let mut settings = Settings::default();
        settings.state.down_after = 7;
        settings.ui.columns = vec!["state".into(), "target".into()];
        settings.ui.column_widths.insert("target".into(), 180.0);
        let mut dialog = SettingsDialog::default();
        dialog.open(&settings);
        assert_eq!(
            dialog.settings().as_ref(),
            Ok(&dialog.opened),
            "no change yet"
        );
        dialog.restore_defaults();
        let restored = dialog.settings().unwrap();
        assert_eq!(
            restored.state.down_after,
            Settings::default().state.down_after
        );
        assert_eq!(restored.ui.columns, settings.ui.columns, "the columns stay");
        assert_eq!(restored.ui.column_widths, settings.ui.column_widths);
        assert_ne!(restored, dialog.opened);
    }

    #[test]
    fn current_exe_is_an_absolute_path() {
        assert!(std::path::Path::new(&current_exe()).is_absolute());
    }
}

/// Returns the number in `text`, or an error that names the field and its limits.
fn parse_number<T>(name: &str, text: &str, min: T, max: T, unit: &str) -> Result<T, String>
where
    T: std::str::FromStr + PartialOrd + std::fmt::Display + Copy,
{
    let range = || format!("{name} must be from {min} to {max}{unit}.");
    let value: T = text.trim().parse().map_err(|_| range())?;
    if value < min || value > max {
        return Err(range());
    }
    Ok(value)
}

/// One field of the edit dialog. It knows if the selected hosts have different values.
#[derive(Clone, Debug, PartialEq)]
struct Mixed<T> {
    value: T,
    /// The selected hosts have different values.
    mixed: bool,
    /// The user changed the field. Only a changed field goes into the patch.
    edited: bool,
}

impl<T: Clone + PartialEq> Mixed<T> {
    fn of(mut values: impl Iterator<Item = T>) -> Self {
        let first = values.next().expect("one host at least");
        let mixed = values.any(|value| value != first);
        Self {
            value: first,
            mixed,
            edited: false,
        }
    }
}

/// Shows a field. A mixed field that the user did not change shows "(mixed)" and a button.
/// Returns true if the field shows its editor.
fn mixed_row<T>(
    ui: &mut Ui,
    label: &str,
    field: &mut Mixed<T>,
    editor: impl FnOnce(&mut Ui, &mut T) -> bool,
) -> bool {
    ui.label(label);
    let shown = if field.mixed && !field.edited {
        let response = ui
            .button("(mixed) - click to set one value")
            .on_hover_text("The selected hosts have different values. They stay unchanged.");
        if response.clicked() {
            field.edited = true;
        }
        false
    } else {
        if editor(ui, &mut field.value) {
            field.edited = true;
        }
        true
    };
    ui.end_row();
    shown
}

fn text_editor(ui: &mut Ui, text: &mut String) -> bool {
    ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(theme::WIDTH_NUMBER * 1.5)
            .align(egui::Align2::LEFT_CENTER)
            .min_size(egui::vec2(0.0, theme::HEIGHT_INPUT)),
    )
    .changed()
}

/// The dialog "Edit hosts": the settings of one or more hosts.
#[derive(Debug, Default)]
pub struct EditDialog {
    /// The dialog is open.
    pub open: bool,
    ids: Vec<pingtool_core::HostId>,
    label: Option<Mixed<String>>,
    interval: Option<Mixed<String>>,
    timeout: Option<Mixed<String>>,
    payload: Option<Mixed<String>>,
    ttl: Option<Mixed<String>>,
    df: Option<Mixed<bool>>,
    family: Option<Mixed<Family>>,
}

impl EditDialog {
    /// Opens the dialog for `rows`. Does nothing if `rows` is empty.
    pub fn open(&mut self, rows: &[&pingtool_core::RowSnapshot]) {
        if rows.is_empty() {
            return;
        }
        let all = || rows.iter().copied();
        *self = Self {
            open: true,
            ids: all().map(|r| r.id).collect(),
            label: Some(Mixed::of(
                all().map(|r| r.label.as_deref().unwrap_or("").to_owned()),
            )),
            interval: Some(Mixed::of(all().map(|r| r.config.interval_ms.to_string()))),
            timeout: Some(Mixed::of(all().map(|r| r.config.timeout_ms.to_string()))),
            payload: Some(Mixed::of(all().map(|r| r.config.payload_len.to_string()))),
            ttl: Some(Mixed::of(all().map(|r| r.config.ttl.to_string()))),
            df: Some(Mixed::of(all().map(|r| r.config.dont_fragment))),
            family: Some(Mixed::of(all().map(|r| r.config.family))),
        };
    }

    /// Sets the interval field as if the user typed `text`. Returns true if the field was
    /// mixed before.
    #[cfg(test)]
    pub fn type_interval(&mut self, text: &str) -> bool {
        let field = self.interval.as_mut().expect("the dialog is open");
        let mixed = field.mixed;
        field.edited = true;
        field.value = text.to_owned();
        mixed
    }

    /// Returns the patch with the changed fields, or the errors of the fields.
    pub fn patch(&self) -> Result<pingtool_core::HostPatch, Vec<String>> {
        let mut patch = pingtool_core::HostPatch::default();
        let mut errors = Vec::new();
        let edited = |field: &Option<Mixed<String>>| {
            field.as_ref().filter(|f| f.edited).map(|f| f.value.clone())
        };
        if let Some(label) = edited(&self.label) {
            let label = label.trim().to_owned();
            patch.label = Some((!label.is_empty()).then_some(label));
        }
        let mut number =
            |text: Option<String>, apply: &mut dyn FnMut(&str) -> Result<(), String>| {
                if let Some(text) = text
                    && let Err(err) = apply(&text)
                {
                    errors.push(err);
                }
            };
        number(edited(&self.interval), &mut |t| {
            patch.interval_ms = Some(parse_number(
                "Interval",
                t,
                INTERVAL_MS.0,
                INTERVAL_MS.1,
                " ms",
            )?);
            Ok(())
        });
        number(edited(&self.timeout), &mut |t| {
            patch.timeout_ms = Some(parse_number(
                "Timeout",
                t,
                TIMEOUT_MS.0,
                TIMEOUT_MS.1,
                " ms",
            )?);
            Ok(())
        });
        number(edited(&self.payload), &mut |t| {
            patch.payload_len = Some(parse_number(
                "Payload size",
                t,
                0,
                PAYLOAD_LEN_MAX,
                " bytes",
            )?);
            Ok(())
        });
        number(edited(&self.ttl), &mut |t| {
            patch.ttl = Some(parse_number("TTL", t, TTL_MIN, u8::MAX, "")?);
            Ok(())
        });
        if let Some(df) = self.df.as_ref().filter(|f| f.edited) {
            patch.dont_fragment = Some(df.value);
        }
        if let Some(family) = self.family.as_ref().filter(|f| f.edited) {
            patch.family = Some(family.value);
        }
        if errors.is_empty() {
            Ok(patch)
        } else {
            Err(errors)
        }
    }

    /// Reports whether the user changed a field.
    fn edited(&self) -> bool {
        let edited = |f: &Option<Mixed<String>>| f.as_ref().is_some_and(|f| f.edited);
        edited(&self.label)
            || edited(&self.interval)
            || edited(&self.timeout)
            || edited(&self.payload)
            || edited(&self.ttl)
            || self.df.as_ref().is_some_and(|f| f.edited)
            || self.family.as_ref().is_some_and(|f| f.edited)
    }

    /// Shows the dialog if it is open. Returns the hosts and the patch when the user clicks
    /// Apply.
    pub fn show(
        &mut self,
        ui: &mut Ui,
    ) -> Option<(Vec<pingtool_core::HostId>, pingtool_core::HostPatch)> {
        if !self.open {
            return None;
        }
        let count = self.ids.len();
        let hosts = if count == 1 {
            "1 host".to_owned()
        } else {
            format!("{count} hosts")
        };
        let title = format!("Edit {hosts}");
        let apply = format!("Apply to {hosts}");
        let patch = self.patch();
        let ready = matches!(&patch, Ok(p) if !p.is_empty());
        let event = Dialog::new("edit_hosts", &title, Icon::Edit)
            .width(theme::WIDTH_EDIT_DIALOG)
            .dirty(self.edited(), ready)
            .show(ui.ctx(), |ui, part, footer| match part {
                Part::Body => {
                    ui.label(
                        "A changed field applies to all selected hosts. The other fields stay unchanged.",
                    );
                    ui.add_space(6.0);
                    self.fields(ui);
                    if let Err(errors) = &patch {
                        ui.add_space(6.0);
                        for error in errors {
                            ui.colored_label(ui.visuals().error_fg_color, error);
                        }
                    }
                }
                Part::Footer => {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        footer.primary(ui, &apply, ready);
                        footer.cancel(ui);
                    });
                }
            });
        let mut result = None;
        if event == Event::Primary
            && ready
            && let Ok(patch) = patch
        {
            result = Some((self.ids.clone(), patch));
        }
        if result.is_some() || event.closes() {
            self.open = false;
        }
        result
    }

    /// Draws the fields of the dialog.
    fn fields(&mut self, ui: &mut Ui) {
        dialog::form(ui, "edit_fields", |ui| {
            let Self {
                label,
                interval,
                timeout,
                payload,
                ttl,
                df,
                family,
                ..
            } = self;
            for (name, field) in [
                ("Label", label),
                ("Interval (ms)", interval),
                ("Timeout (ms)", timeout),
                ("Packet size (bytes)", payload),
                ("TTL", ttl),
            ] {
                if let Some(field) = field {
                    mixed_row(ui, name, field, text_editor);
                }
            }
            if let Some(df) = df {
                mixed_row(ui, "DF flag (IPv4)", df, |ui, value| {
                    ui.checkbox(value, "Set").changed()
                });
            }
            if let Some(family) = family {
                mixed_row(ui, "Address family", family, |ui, value| {
                    family_combo(ui, "edit_family", value)
                });
            }
        });
    }
}

/// Returns the text of `rate` for the settings dialog.
pub fn update_rate_text(rate: UpdateRate) -> String {
    match rate {
        UpdateRate::Auto => {
            let hz = 1000 / UpdateRate::Auto.interval_ms(model::remote_session());
            let why = if model::remote_session() {
                "farglass"
            } else {
                "local"
            };
            format!("Auto ({hz} Hz, {why})")
        }
        UpdateRate::Hz1 => "1 Hz".to_owned(),
        UpdateRate::Hz2 => "2 Hz".to_owned(),
        UpdateRate::Hz4 => "4 Hz".to_owned(),
    }
}

/// Draws the choice of the update rate.
fn update_rate_combo(ui: &mut Ui, value: &mut UpdateRate) {
    egui::ComboBox::from_id_salt("settings_update_rate")
        .selected_text(update_rate_text(*value))
        .show_ui(ui, |ui| {
            for rate in UpdateRate::ALL {
                ui.selectable_value(value, rate, update_rate_text(rate));
            }
        });
}

/// The theme choices of the settings dialog.
const THEMES: [(ThemeMode, &str); 3] = [
    (ThemeMode::System, "System"),
    (ThemeMode::Light, "Light"),
    (ThemeMode::Dark, "Dark"),
];

/// The density choices of the settings dialog.
const DENSITIES: [(Density, &str); 3] = [
    (Density::Compact, "Compact"),
    (Density::Normal, "Normal"),
    (Density::Comfortable, "Comfortable"),
];

/// The text fields of the settings dialog, one for each number of docs/spec.md section 3.4.
#[derive(Debug, Default)]
pub struct SettingsDialog {
    /// The dialog is open.
    pub open: bool,
    /// The settings when the dialog opened. Apply is possible only after a change.
    opened: Settings,
    /// The settings with the changes of the controls that are not text fields.
    base: Settings,
    numbers: Vec<(&'static str, &'static str, String)>,
}

/// A number of the settings dialog.
struct NumberField {
    /// The key in settings.toml.
    key: &'static str,
    /// The label in the dialog and in the error text.
    label: &'static str,
    /// The unit after the field.
    unit: &'static str,
    /// The description for the hover text.
    help: &'static str,
}

const fn field(
    key: &'static str,
    label: &'static str,
    unit: &'static str,
    help: &'static str,
) -> NumberField {
    NumberField {
        key,
        label,
        unit,
        help,
    }
}

/// The numbers of the settings dialog, in the order of the dialog.
const NUMBER_KEYS: [NumberField; 13] = [
    field(
        "defaults.interval_ms",
        "Interval",
        "ms",
        "Time from the start of one probe to the start of the next, for new hosts.",
    ),
    field(
        "defaults.timeout_ms",
        "Timeout",
        "ms",
        "Time to wait for an echo reply before the probe counts as lost, for new hosts.",
    ),
    field(
        "defaults.payload_len",
        "Packet size",
        "bytes",
        "Data bytes in each echo request, without the ICMP and IP headers, for new hosts.",
    ),
    field(
        "defaults.ttl",
        "TTL",
        "hops",
        "Hop limit of each echo request, for new hosts.",
    ),
    field(
        "state.down_after",
        "DOWN after",
        "lost probes",
        "A host is DOWN after this number of lost probes in a row.",
    ),
    field(
        "state.up_after",
        "Recovery after",
        "replies",
        "A DOWN host leaves DOWN after this number of replies in a row.",
    ),
    field(
        "state.loss_warn_pct",
        "Degraded loss",
        "%",
        "A host is DEGRADED when its loss in the loss window reaches this value.",
    ),
    field(
        "state.rtt_warn_ms",
        "Degraded latency",
        "ms",
        "A host is DEGRADED when its Avg 10 reaches this value. 0 turns this check off.",
    ),
    field(
        "state.loss_window",
        "Loss window",
        "probes",
        "Number of the last probes that give the loss value.",
    ),
    field(
        "resolve.refresh_s",
        "Lookup interval",
        "s",
        "Time until the next lookup of a name, in the mode Continuous.",
    ),
    field(
        "resolve.retry_s",
        "Retry interval",
        "s",
        "Time until the next lookup after a failed lookup.",
    ),
    field(
        "ui.zoom",
        "Zoom",
        "factor",
        "Scale of the whole window. 1 is 100 %.",
    ),
    field(
        "ui.spark_scale_ms",
        "Packet history scale",
        "ms",
        "Round-trip time at the full bar height in Last 30. 0 gives each host its own scale.",
    ),
];

/// The sections of the settings dialog, in this order.
pub const SECTIONS: [&str; 5] = [
    "Probe defaults",
    "State detection",
    "DNS resolution",
    "Appearance",
    "Advanced",
];

fn number_text(settings: &Settings, key: &str) -> String {
    match key {
        "defaults.interval_ms" => settings.defaults.interval_ms.to_string(),
        "defaults.timeout_ms" => settings.defaults.timeout_ms.to_string(),
        "defaults.payload_len" => settings.defaults.payload_len.to_string(),
        "defaults.ttl" => settings.defaults.ttl.to_string(),
        "state.down_after" => settings.state.down_after.to_string(),
        "state.up_after" => settings.state.up_after.to_string(),
        "state.loss_warn_pct" => settings.state.loss_warn_pct.to_string(),
        "state.rtt_warn_ms" => settings.state.rtt_warn_ms.to_string(),
        "state.loss_window" => settings.state.loss_window.to_string(),
        "resolve.refresh_s" => settings.resolve.refresh_s.to_string(),
        "resolve.retry_s" => settings.resolve.retry_s.to_string(),
        "ui.zoom" => settings.ui.zoom.to_string(),
        "ui.spark_scale_ms" => settings.ui.spark_scale_ms.to_string(),
        _ => String::new(),
    }
}

/// Writes the number of `key` from `text` into `settings`.
fn set_number(settings: &mut Settings, key: &str, label: &str, text: &str) -> Result<(), String> {
    let wrong = || format!("{label}: \"{}\" is not a number.", text.trim());
    let int = |t: &str| t.trim().parse::<u32>().map_err(|_| wrong());
    let float = |t: &str| t.trim().parse::<f32>().map_err(|_| wrong());
    match key {
        "defaults.interval_ms" => settings.defaults.interval_ms = int(text)?,
        "defaults.timeout_ms" => settings.defaults.timeout_ms = int(text)?,
        "defaults.payload_len" => {
            settings.defaults.payload_len = u16::try_from(int(text)?)
                .map_err(|_| format!("Payload size must be from 0 to {PAYLOAD_LEN_MAX} bytes."))?
        }
        "defaults.ttl" => {
            settings.defaults.ttl = u8::try_from(int(text)?)
                .map_err(|_| format!("TTL must be from {TTL_MIN} to 255."))?
        }
        "state.down_after" => settings.state.down_after = int(text)?,
        "state.up_after" => settings.state.up_after = int(text)?,
        "state.loss_warn_pct" => settings.state.loss_warn_pct = float(text)?,
        "state.rtt_warn_ms" => settings.state.rtt_warn_ms = float(text)?,
        "state.loss_window" => settings.state.loss_window = int(text)?,
        "resolve.refresh_s" => settings.resolve.refresh_s = int(text)?,
        "resolve.retry_s" => settings.resolve.retry_s = int(text)?,
        "ui.zoom" => settings.ui.zoom = float(text)?,
        "ui.spark_scale_ms" => settings.ui.spark_scale_ms = int(text)?,
        _ => {}
    }
    Ok(())
}

impl SettingsDialog {
    /// Opens the dialog with the values of `settings`.
    pub fn open(&mut self, settings: &Settings) {
        self.open = true;
        self.opened = settings.clone();
        self.base = settings.clone();
        self.load_numbers();
    }

    /// Writes the numbers of `base` into the text fields.
    fn load_numbers(&mut self) {
        self.numbers = NUMBER_KEYS
            .iter()
            .map(|f| (f.key, f.label, number_text(&self.base, f.key)))
            .collect();
    }

    /// Sets the values that the dialog shows to the defaults. The other settings, for example
    /// the columns and their widths, stay.
    pub fn restore_defaults(&mut self) {
        let defaults = Settings::default();
        self.base.defaults = defaults.defaults;
        self.base.state = defaults.state;
        self.base.resolve = defaults.resolve;
        self.base.log.csv = defaults.log.csv;
        let ui = &mut self.base.ui;
        ui.theme = defaults.ui.theme;
        ui.density = defaults.ui.density;
        ui.zoom = defaults.ui.zoom;
        ui.spark_scale_ms = defaults.ui.spark_scale_ms;
        ui.update_rate = defaults.ui.update_rate;
        self.load_numbers();
    }

    /// Returns the settings of the dialog, or the errors.
    ///
    /// The limits come from [`Settings::validate`], so the dialog and `settings.toml` have
    /// the same limits.
    pub fn settings(&self) -> Result<Settings, Vec<String>> {
        let mut settings = self.base.clone();
        let mut errors = Vec::new();
        for (key, label, text) in &self.numbers {
            if let Err(err) = set_number(&mut settings, key, label, text) {
                errors.push(err);
            }
        }
        if errors.is_empty()
            && let Err(err) = settings.validate()
        {
            // The error names the key of settings.toml. The dialog names the label.
            let mut text = err.to_string();
            if let Some(field) = NUMBER_KEYS.iter().find(|f| text.starts_with(f.key)) {
                text = text.replacen(field.key, field.label, 1);
            }
            errors.push(text);
        }
        if errors.is_empty() {
            Ok(settings)
        } else {
            Err(errors)
        }
    }

    /// Shows the dialog if it is open. Returns the new settings when the user clicks Apply.
    /// With `debug`, the hover text also names the key in settings.toml.
    pub fn show(&mut self, ui: &mut Ui, debug: bool) -> Option<Settings> {
        if !self.open {
            return None;
        }
        let settings = self.settings();
        let changed = match &settings {
            Ok(s) => *s != self.opened,
            Err(_) => true,
        };
        let can_apply = changed && settings.is_ok();
        let mut restore = false;
        let event = Dialog::new("settings", "Settings", Icon::Settings)
            .width(theme::WIDTH_SETTINGS)
            .dirty(changed, can_apply)
            .show(ui.ctx(), |ui, part, footer| match part {
                Part::Body => {
                    self.body(ui, debug);
                    if let Err(errors) = &settings {
                        ui.add_space(8.0);
                        for error in errors {
                            ui.colored_label(ui.visuals().error_fg_color, error);
                        }
                    }
                }
                Part::Footer => {
                    if ui
                        .add(dialog::button("Restore defaults"))
                        .on_hover_text(
                            "Set the values of this dialog to the defaults. Apply and save writes them.",
                        )
                        .clicked()
                    {
                        restore = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        footer.primary(ui, "Apply and save", can_apply);
                        footer.cancel(ui);
                    });
                }
            });
        if restore {
            self.restore_defaults();
        }
        let result = if event == Event::Primary && can_apply {
            settings.ok()
        } else {
            None
        };
        if result.is_some() || event.closes() {
            self.open = false;
        }
        result
    }

    /// Draws the number field of `key` in a form row.
    fn number_row(&mut self, ui: &mut Ui, key: &str, debug: bool) {
        let Some(field) = NUMBER_KEYS.iter().find(|f| f.key == key) else {
            return;
        };
        let Some((_, _, text)) = self.numbers.iter_mut().find(|(k, _, _)| *k == key) else {
            return;
        };
        let error = set_number(&mut self.base.clone(), key, field.label, text).is_err();
        dialog::label(ui, field.label, field.help, debug.then_some(key));
        dialog::number(ui, text, field.unit, error);
        ui.end_row();
    }

    /// Draws the sections of the dialog.
    fn body(&mut self, ui: &mut Ui, debug: bool) {
        let key = |k: &'static str| debug.then_some(k);
        dialog::section(ui, SECTIONS[0], true);
        dialog::form(ui, "settings_probe", |ui| {
            for k in [
                "defaults.interval_ms",
                "defaults.timeout_ms",
                "defaults.payload_len",
                "defaults.ttl",
            ] {
                self.number_row(ui, k, debug);
            }
            dialog::label(ui, "DF flag", HELP_DF, key("defaults.dont_fragment"));
            ui.checkbox(&mut self.base.defaults.dont_fragment, "Set on IPv4");
            ui.end_row();
            dialog::label(ui, "Address family", HELP_FAMILY, key("defaults.family"));
            family_combo(ui, "settings_family", &mut self.base.defaults.family);
            ui.end_row();
        });
        dialog::section(ui, SECTIONS[1], false);
        dialog::form(ui, "settings_state", |ui| {
            for k in [
                "state.down_after",
                "state.up_after",
                "state.loss_warn_pct",
                "state.rtt_warn_ms",
                "state.loss_window",
            ] {
                self.number_row(ui, k, debug);
            }
        });
        dialog::section(ui, SECTIONS[2], false);
        dialog::form(ui, "settings_dns", |ui| {
            dialog::label(
                ui,
                "Lookup mode",
                "Once: look up each name at the start. Continuous: look it up again after the lookup interval.",
                key("resolve.mode"),
            );
            dialog::segmented(
                ui,
                &mut self.base.resolve.mode,
                &[
                    (ResolveMode::Once, "Once"),
                    (ResolveMode::Continuous, "Continuous"),
                ],
            );
            ui.end_row();
            self.number_row(ui, "resolve.refresh_s", debug);
            self.number_row(ui, "resolve.retry_s", debug);
            dialog::label(
                ui,
                "Reverse DNS",
                "Look up the name of each address, for the Name column.",
                key("resolve.reverse"),
            );
            ui.checkbox(&mut self.base.resolve.reverse, "Look up names");
            ui.end_row();
            dialog::label(
                ui,
                "Failed lookup",
                "A failed lookup counts as a lost probe, so the host can go DOWN.",
                key("resolve.unresolved_counts_as_lost"),
            );
            ui.checkbox(
                &mut self.base.resolve.unresolved_counts_as_lost,
                "Count as a lost probe",
            );
            ui.end_row();
        });
        dialog::section(ui, SECTIONS[3], false);
        dialog::form(ui, "settings_appearance", |ui| {
            dialog::label(
                ui,
                "Theme",
                "System follows the light or dark setting of the desktop.",
                key("ui.theme"),
            );
            dialog::segmented(ui, &mut self.base.ui.theme, &THEMES);
            ui.end_row();
            dialog::label(
                ui,
                "Row density",
                "Height of the table rows.",
                key("ui.density"),
            );
            dialog::segmented(ui, &mut self.base.ui.density, &DENSITIES);
            ui.end_row();
            self.number_row(ui, "ui.zoom", debug);
            self.number_row(ui, "ui.spark_scale_ms", debug);
        });
        dialog::section(ui, SECTIONS[4], false);
        dialog::form(ui, "settings_advanced", |ui| {
            dialog::label(
                ui,
                "Update rate",
                "Table updates and redraws each second. Auto is 1 per second in a farglass session, else 4. A lower rate uses less CPU, also on a remote desktop host.",
                key("ui.update_rate"),
            );
            update_rate_combo(ui, &mut self.base.ui.update_rate);
            ui.end_row();
            dialog::label(
                ui,
                "Events file",
                "Write each state change also to a CSV file in the data folder, one file for each day.",
                key("log.csv"),
            );
            ui.checkbox(&mut self.base.log.csv, "Write events-YYYY-MM-DD.csv");
            ui.end_row();
        });
    }
}
