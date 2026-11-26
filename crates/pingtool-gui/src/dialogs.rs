//! Dialogs: add hosts, edit hosts, settings, privilege error.

use egui::{Id, Modal, RichText, Ui};
use pingtool_core::StartError;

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
    fn current_exe_is_an_absolute_path() {
        assert!(current_exe().starts_with('/'));
    }
}
