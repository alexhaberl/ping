//! Dialogs: add hosts, edit hosts, settings, privilege error.

use egui::{DragValue, Id, Modal, RichText, Ui};
use pingtool_core::model::{HostDefaults, INTERVAL_MS, PAYLOAD_LEN_MAX, TIMEOUT_MS, TTL_MIN};
use pingtool_core::{Family, HostConfigWithoutId, StartError, hostfile};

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
        let mut result = None;
        let mut close = false;
        let modal = Modal::new(Id::unique("add_hosts")).show(ui.ctx(), |ui| {
            ui.set_width(560.0);
            ui.heading("Add hosts");
            ui.label(
                "One target for each line: an address, a hostname, a range, or a CIDR prefix.",
            );
            ui.label(
                "A line can also have the fields of a host list: target,label,interval_ms,...",
            );
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.text)
                            .hint_text("fw01.cyberdyne.example\n192.0.2.0/28\n198.51.100.7-12")
                            .desired_rows(8)
                            .desired_width(f32::INFINITY)
                            .code_editor(),
                    );
                });
            ui.add_space(6.0);
            egui::Grid::new("add_hosts_fields")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label("Label");
                    ui.text_edit_singleline(&mut self.label);
                    ui.end_row();
                    ui.label("Interval");
                    ui.add(
                        DragValue::new(&mut self.values.interval_ms)
                            .range(INTERVAL_MS.0..=INTERVAL_MS.1)
                            .suffix(" ms"),
                    );
                    ui.end_row();
                    ui.label("Timeout");
                    ui.add(
                        DragValue::new(&mut self.values.timeout_ms)
                            .range(TIMEOUT_MS.0..=TIMEOUT_MS.1)
                            .suffix(" ms"),
                    );
                    ui.end_row();
                    ui.label("Payload size");
                    ui.add(
                        DragValue::new(&mut self.values.payload_len)
                            .range(0..=PAYLOAD_LEN_MAX)
                            .suffix(" bytes"),
                    );
                    ui.end_row();
                    ui.label("TTL");
                    ui.add(DragValue::new(&mut self.values.ttl).range(TTL_MIN..=u8::MAX));
                    ui.end_row();
                    ui.label("DF flag (IPv4)");
                    ui.checkbox(&mut self.values.dont_fragment, "Set");
                    ui.end_row();
                    ui.label("Address family");
                    egui::ComboBox::from_id_salt("add_family")
                        .selected_text(family_text(self.values.family))
                        .show_ui(ui, |ui| {
                            for family in [Family::Any, Family::V4, Family::V6] {
                                ui.selectable_value(
                                    &mut self.values.family,
                                    family,
                                    family_text(family),
                                );
                            }
                        });
                    ui.end_row();
                });
            ui.add_space(6.0);
            let parsed = self.parse().clone();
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
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let count = parsed.hosts.len();
                let text = if count == 1 {
                    "Add 1 host".to_owned()
                } else {
                    format!("Add {count} hosts")
                };
                if ui.add_enabled(count > 0, egui::Button::new(text)).clicked() {
                    result = Some(parsed.hosts.clone());
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if close {
            self.open = false;
            if result.is_some() {
                self.text.clear();
                self.label.clear();
                self.parsed = None;
            }
        }
        result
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

/// Returns the text of the privilege dialog for the binary at `exe`.
///
/// The text gives the two ways to permit ICMP sockets, with commands that the user can copy.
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
        .unwrap_or_else(|_| "/path/to/pingtool".to_owned())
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
    Modal::new(Id::unique("start_error")).show(ui.ctx(), |ui| {
        ui.set_max_width(760.0);
        match error {
            StartError::NoIcmpPermission { detail } => {
                let text = privilege_text(exe);
                ui.heading("No permission for ICMP");
                ui.add_space(6.0);
                ui.label(RichText::new(&text).monospace());
                ui.label(format!("Error of the operating system: {detail}"));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Copy commands").clicked() {
                        ui.ctx().copy_text(text.clone());
                    }
                    if ui.button("Quit pingtool").clicked() {
                        action = StartErrorAction::Quit;
                    }
                });
            }
            other => {
                ui.heading("The engine did not start");
                ui.add_space(6.0);
                ui.label(other.to_string());
                ui.add_space(6.0);
                if ui.button("Quit pingtool").clicked() {
                    action = StartErrorAction::Quit;
                }
            }
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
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

    #[test]
    fn current_exe_is_an_absolute_path() {
        assert!(current_exe().starts_with('/'));
    }
}
