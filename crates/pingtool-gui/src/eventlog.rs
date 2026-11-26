//! Event panel: the newest state changes, the newest first.

use egui::{RichText, Ui};
use pingtool_core::{Event, format};

use crate::semantics;

/// Draws the event panel content: a header that the user can collapse, and the events.
pub fn show(ui: &mut Ui, events: &[Event]) {
    egui::CollapsingHeader::new(format!("Events ({})", events.len()))
        .id_salt("events")
        .default_open(true)
        .show(ui, |ui| {
            if events.is_empty() {
                ui.label("No state changes yet.");
                return;
            }
            let row_height = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show_rows(ui, row_height, events.len(), |ui, range| {
                    for index in range {
                        // The newest event is at the top.
                        let event = &events[events.len() - 1 - index];
                        ui.horizontal(|ui| row(ui, event, row_height));
                    }
                });
        });
}

/// Draws one event: local time, target, old state, new state, reason.
fn row(ui: &mut Ui, event: &Event, height: f32) {
    let full = format::rfc3339_local(event.time);
    // The time of day: characters 11 to 19 of "2026-11-26T14:03:11.204+01:00".
    let time = full.get(11..19).unwrap_or(&full).to_owned();
    ui.add_sized(
        [70.0, height],
        egui::Label::new(RichText::new(time).monospace()),
    )
    .on_hover_text(full);
    ui.add_sized(
        [220.0, height],
        egui::Label::new(event.target.as_ref()).truncate(),
    );
    ui.add_sized([120.0, height], |ui: &mut Ui| {
        semantics::state_cell(ui, event.from)
    });
    ui.label("to");
    ui.add_sized([120.0, height], |ui: &mut Ui| {
        semantics::state_cell(ui, event.to)
    });
    if let Some(reason) = &event.reason {
        ui.label(reason.as_ref());
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::SystemTime;

    use pingtool_core::{HostId, State};

    use super::*;

    #[test]
    fn panel_shows_the_events_newest_first() {
        let event = |seq, to, reason: Option<&str>| Event {
            seq,
            time: SystemTime::now(),
            id: HostId(1),
            target: "fw01.cyberdyne.example".into(),
            from: State::Up,
            to,
            reason: reason.map(Arc::from),
        };
        let events = vec![
            event(1, State::Paused, None),
            event(2, State::Down, Some("no reply")),
        ];
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| show(ui, &events));
        output.textures_delta.clear();
        let text = format!("{:?}", output.shapes);
        assert!(text.contains("Events (2)"));
        assert!(text.contains("no reply"));
        let down = text.find("DOWN").unwrap();
        let paused = text.find("PAUSED").unwrap();
        assert!(down < paused, "the newest event is first");
    }
}
