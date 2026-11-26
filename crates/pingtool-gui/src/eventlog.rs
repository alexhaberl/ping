//! Event panel: the newest state changes, the newest first.
//!
//! The newest event is always the first row, so the panel needs no auto-scroll: a new
//! event shows at the top while the user reads older events further down.

use std::collections::HashSet;
use std::fmt::Write as _;

use egui::{Pos2, RichText, Sense, Ui, Vec2};
use pingtool_core::{Event, HostId, State, format};

use crate::semantics;

/// Width of the time column in points.
const TIME_WIDTH: f32 = 70.0;
/// Width of the host column in points.
const HOST_WIDTH: f32 = 220.0;
/// Width of a state column in points.
const STATE_WIDTH: f32 = 112.0;
/// Width of the arrow between the states in points.
const ARROW_WIDTH: f32 = 22.0;

/// The filter of the event panel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventFilter {
    /// Show only the events of the selected hosts.
    pub selected_only: bool,
    /// Show only the events to this state.
    pub to: Option<State>,
}

impl EventFilter {
    /// Reports whether `event` passes the filter.
    pub fn matches(&self, event: &Event, selected: &HashSet<HostId>) -> bool {
        (!self.selected_only || selected.contains(&event.id))
            && self.to.is_none_or(|to| event.to == to)
    }
}

/// Reports whether a change needs attention: a change to `DOWN`, `UNRESOLVED`, or `STALE`.
/// Other changes are routine and show with weaker text.
pub fn important(event: &Event) -> bool {
    matches!(event.to, State::Down | State::Unresolved | State::Stale)
}

/// Returns the time of day of `event`, "HH:MM:SS", and the full time with the UTC offset.
fn times(event: &Event) -> (String, String) {
    let full = format::rfc3339_local(event.time);
    // The time of day: characters 11 to 19 of "2026-11-26T14:03:11.204+01:00".
    let time = full.get(11..19).unwrap_or(&full).to_owned();
    (time, full)
}

/// Returns the panel title: the count, and the newest important change. The title shows
/// also when the panel is collapsed.
pub fn title(events: &[Event]) -> String {
    let mut text = format!("Events ({})", events.len());
    if let Some(event) = events.iter().rev().find(|e| important(e)) {
        let (time, _) = times(event);
        let _ = write!(
            text,
            " - last alarm {time} {} {} to {}",
            event.target,
            semantics::look(event.from).label,
            semantics::look(event.to).label
        );
    }
    text
}

/// Returns the events as tab-separated lines: time, host, old state, new state, reason.
pub fn tsv<'a>(events: impl Iterator<Item = &'a Event>) -> String {
    let mut text = String::from("time\thost\tfrom\tto\treason\n");
    for event in events {
        let _ = writeln!(
            text,
            "{}\t{}\t{}\t{}\t{}",
            format::rfc3339_local(event.time),
            event.target,
            semantics::look(event.from).label,
            semantics::look(event.to).label,
            event.reason.as_deref().unwrap_or("")
        );
    }
    text
}

/// Draws the event panel content: a header that the user can collapse, the filters, and the
/// events. `selected` is the selection of the table. `open` is false when the panel is
/// collapsed. A click on the header changes it.
pub fn show(
    ui: &mut Ui,
    events: &[Event],
    filter: &mut EventFilter,
    selected: &HashSet<HostId>,
    open: &mut bool,
) {
    let response = egui::CollapsingHeader::new(title(events))
        .id_salt("events")
        .open(Some(*open))
        .show(ui, |ui| {
            // Newest first. At most `EVENTS_MAX` events, so the list is short.
            let shown: Vec<&Event> = events
                .iter()
                .rev()
                .filter(|e| filter.matches(e, selected))
                .collect();
            ui.horizontal(|ui| {
                ui.checkbox(&mut filter.selected_only, "Selected hosts only");
                egui::ComboBox::from_id_salt("events_to")
                    .selected_text(match filter.to {
                        Some(state) => format!("To {}", semantics::look(state).label),
                        None => "To any state".to_owned(),
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut filter.to, None, "To any state");
                        for state in semantics::SUMMARY_ORDER {
                            let text = format!("To {}", semantics::look(state).label);
                            ui.selectable_value(&mut filter.to, Some(state), text);
                        }
                    });
                if ui
                    .add_enabled(!shown.is_empty(), egui::Button::new("Copy"))
                    .on_hover_text("Copy the shown events as tab-separated text.")
                    .clicked()
                {
                    ui.ctx().copy_text(tsv(shown.iter().copied()));
                }
                ui.label(format!("{} shown", shown.len()));
            });
            if shown.is_empty() {
                ui.label(if events.is_empty() {
                    "No state changes yet."
                } else {
                    "No event matches the filter."
                });
                return;
            }
            let row_height = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
            ui.horizontal(|ui| header(ui, row_height));
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show_rows(ui, row_height, shown.len(), |ui, range| {
                    for event in &shown[range] {
                        ui.horizontal(|ui| row(ui, event, row_height));
                    }
                });
        });
    if response.header_response.clicked() {
        *open = !*open;
    }
}

/// Draws the column names.
fn header(ui: &mut Ui, height: f32) {
    let label = |text: &str| egui::Label::new(RichText::new(text).weak());
    ui.add_sized([TIME_WIDTH, height], label("Time"));
    ui.add_sized([HOST_WIDTH, height], label("Host"));
    ui.add_sized(
        [STATE_WIDTH * 2.0 + ARROW_WIDTH, height],
        label("From - To"),
    );
    ui.add(label("Reason"));
}

/// Draws an arrow from left to right with the painter.
pub fn arrow(ui: &mut Ui, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ARROW_WIDTH, height), Sense::hover());
    let color = ui.visuals().weak_text_color();
    let stroke = egui::Stroke::new(1.5, color);
    let y = rect.center().y;
    let (left, right) = (rect.left() + 4.0, rect.right() - 4.0);
    let painter = ui.painter();
    painter.line_segment([Pos2::new(left, y), Pos2::new(right, y)], stroke);
    painter.line_segment(
        [Pos2::new(right - 4.0, y - 3.5), Pos2::new(right, y)],
        stroke,
    );
    painter.line_segment(
        [Pos2::new(right - 4.0, y + 3.5), Pos2::new(right, y)],
        stroke,
    );
}

/// Draws the old state, an arrow, and the new state.
pub fn transition(ui: &mut Ui, event: &Event, height: f32) {
    ui.add_sized([STATE_WIDTH, height], |ui: &mut Ui| {
        semantics::state_cell(ui, event.from)
    });
    arrow(ui, height);
    ui.add_sized([STATE_WIDTH, height], |ui: &mut Ui| {
        semantics::state_cell(ui, event.to)
    });
}

/// Draws one event: local time, target, old state, new state, reason.
fn row(ui: &mut Ui, event: &Event, height: f32) {
    let (time, full) = times(event);
    ui.add_sized(
        [TIME_WIDTH, height],
        egui::Label::new(RichText::new(time).monospace()),
    )
    .on_hover_text(full);
    let important = important(event);
    let host = if important {
        RichText::new(event.target.as_ref()).strong()
    } else {
        RichText::new(event.target.as_ref())
    };
    ui.add_sized([HOST_WIDTH, height], egui::Label::new(host).truncate());
    transition(ui, event, height);
    if let Some(reason) = &event.reason {
        let text = RichText::new(reason.as_ref());
        ui.label(if important { text } else { text.weak() });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::SystemTime;

    use pingtool_core::{HostId, State};

    use super::*;

    fn event(seq: u64, id: u64, to: State, reason: Option<&str>) -> Event {
        Event {
            seq,
            time: SystemTime::now(),
            id: HostId(id),
            target: "fw01.cyberdyne.example".into(),
            from: State::Up,
            to,
            reason: reason.map(Arc::from),
        }
    }

    fn render(events: &[Event], filter: &mut EventFilter) -> String {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            show(ui, events, filter, &HashSet::new(), &mut true)
        });
        output.textures_delta.clear();
        format!("{:?}", output.shapes)
    }

    #[test]
    fn panel_shows_the_events_newest_first() {
        let events = vec![
            event(1, 1, State::Paused, None),
            event(2, 1, State::Down, Some("no reply")),
        ];
        let text = render(&events, &mut EventFilter::default());
        assert!(text.contains("Events (2) - last alarm"));
        assert!(text.contains("no reply"));
        assert!(text.contains("Reason"));
        let down = text.rfind("DOWN").unwrap();
        let paused = text.rfind("PAUSED").unwrap();
        assert!(down < paused, "the newest event is first");
    }

    #[test]
    fn a_collapsed_panel_shows_only_its_title() {
        let events = vec![event(1, 1, State::Down, Some("no reply"))];
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            show(
                ui,
                &events,
                &mut EventFilter::default(),
                &HashSet::new(),
                &mut false,
            )
        });
        output.textures_delta.clear();
        let text = format!("{:?}", output.shapes);
        assert!(text.contains("last alarm"));
        assert!(!text.contains("Selected hosts only"));
        assert!(!text.contains("no reply"));
    }

    #[test]
    fn filter_by_selected_host_and_new_state() {
        let events = [
            event(1, 1, State::Down, None),
            event(2, 2, State::Up, None),
            event(3, 2, State::Down, None),
        ];
        let selected = HashSet::from([HostId(2)]);
        let count = |f: &EventFilter| events.iter().filter(|e| f.matches(e, &selected)).count();
        assert_eq!(count(&EventFilter::default()), 3);
        let only = EventFilter {
            selected_only: true,
            to: None,
        };
        assert_eq!(count(&only), 2);
        let down = EventFilter {
            selected_only: true,
            to: Some(State::Down),
        };
        assert_eq!(count(&down), 1);
        let text = render(&events, &mut down.clone());
        assert!(text.contains("No event matches the filter."));
    }

    #[test]
    fn title_and_copy_text() {
        let events = [
            event(1, 1, State::Down, Some("no reply")),
            event(2, 1, State::Up, None),
        ];
        let title = title(&events);
        assert!(title.starts_with("Events (2) - last alarm "));
        assert!(title.ends_with("fw01.cyberdyne.example UP to DOWN"));
        assert_eq!(super::title(&[]), "Events (0)");
        let tsv = tsv(events.iter().rev());
        let lines: Vec<&str> = tsv.lines().collect();
        assert_eq!(lines[0], "time\thost\tfrom\tto\treason");
        assert!(lines[1].ends_with("\tfw01.cyberdyne.example\tUP\tUP\t"));
        assert!(lines[2].ends_with("\tUP\tDOWN\tno reply"));
    }
}
