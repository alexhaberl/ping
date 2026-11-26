//! Summary bar: count of hosts for each state.
//!
//! The bar has one item for each state at a fixed position, `DOWN` first. A click on an
//! item filters the table to that state. A second click shows all states again.

use egui::{RichText, Sense, Stroke, Ui, Vec2};
use pingtool_core::State;

use crate::{semantics, theme};

/// Returns the counts that the bar shows.
///
/// If the data is old, the bar does not show a state as if it were current. All hosts then
/// count as `STALE`, the same as in the table.
pub fn displayed_counts(counts: &[u32; State::COUNT], stale: bool) -> [u32; State::COUNT] {
    if !stale {
        return *counts;
    }
    let mut shown = [0; State::COUNT];
    shown[State::Stale.index()] = counts.iter().sum();
    shown
}

/// Returns the state filter after a click on the item of `state`.
pub fn toggle(active: Option<State>, state: State) -> Option<State> {
    if active == Some(state) {
        None
    } else {
        Some(state)
    }
}

/// Draws the summary bar. A click changes `filter`. Returns true if `filter` changed.
pub fn show(
    ui: &mut Ui,
    counts: &[u32; State::COUNT],
    stale: bool,
    filter: &mut Option<State>,
) -> bool {
    let counts = displayed_counts(counts, stale);
    let dark = ui.visuals().dark_mode;
    let mut clicked = None;
    ui.horizontal(|ui| {
        for state in semantics::SUMMARY_ORDER {
            let count = counts[state.index()];
            let look = semantics::look(state);
            // A state without hosts is dim, but it keeps its position.
            let color = if count == 0 {
                semantics::color(state, dark).gamma_multiply(theme::DIM)
            } else {
                semantics::color(state, dark)
            };
            let active = *filter == Some(state);
            // An active filter has a frame and a faint fill in the color of its state.
            let stroke = if state == State::Down && count > 0 {
                Stroke::new(theme::STROKE_STRONG, semantics::color(State::Down, dark))
            } else if active {
                Stroke::new(theme::STROKE, semantics::color(state, dark))
            } else {
                Stroke::NONE
            };
            let fill = if active {
                semantics::color(state, dark).gamma_multiply(0.15)
            } else {
                egui::Color32::TRANSPARENT
            };
            let frame = egui::Frame::new()
                .inner_margin(theme::MARGIN_SUMMARY)
                .corner_radius(theme::RADIUS_SMALL)
                .stroke(stroke)
                .fill(fill)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = theme::GAP_SHAPE;
                        let height = ui.text_style_height(&egui::TextStyle::Body);
                        let side = semantics::shape_size(height);
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(side, height), Sense::hover());
                        let square = egui::Rect::from_center_size(rect.center(), Vec2::splat(side));
                        semantics::draw_shape(ui.painter(), square, state, color);
                        ui.label(RichText::new(format!("{} {count}", look.label)).color(color));
                    });
                });
            let response = frame.response.interact(Sense::click());
            let response = if active {
                response.on_hover_text("Click to show all hosts.")
            } else {
                response.on_hover_text(format!("Click to show only {} hosts.", look.label))
            };
            if response.clicked() {
                clicked = Some(state);
            }
        }
    });
    if let Some(state) = clicked {
        *filter = toggle(*filter, state);
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_click_clears_the_filter() {
        assert_eq!(toggle(None, State::Down), Some(State::Down));
        assert_eq!(toggle(Some(State::Down), State::Down), None);
        assert_eq!(toggle(Some(State::Down), State::Up), Some(State::Up));
    }

    #[test]
    fn stale_data_counts_all_hosts_as_stale() {
        let mut counts = [0; State::COUNT];
        counts[State::Up.index()] = 1984;
        counts[State::Down.index()] = 3;
        assert_eq!(displayed_counts(&counts, false), counts);
        let shown = displayed_counts(&counts, true);
        assert_eq!(shown[State::Stale.index()], 1987);
        assert_eq!(shown.iter().sum::<u32>(), 1987);
    }

    /// Draws the bar without a window and returns the debug text of all shapes.
    fn render(counts: [u32; State::COUNT], stale: bool) -> String {
        let ctx = egui::Context::default();
        let mut filter = None;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            show(ui, &counts, stale, &mut filter);
        });
        output.textures_delta.clear();
        format!("{:?}", output.shapes)
    }

    #[test]
    fn bar_has_all_states_and_zero_counts() {
        let mut counts = [0; State::COUNT];
        counts[State::Down.index()] = 3;
        counts[State::Up.index()] = 1984;
        let shapes = render(counts, false);
        for text in [
            "DOWN 3",
            "UP 1984",
            "DEGRADED 0",
            "UNRESOLVED 0",
            "PENDING 0",
            "PAUSED 0",
            "STALE 0",
        ] {
            assert!(shapes.contains(text), "{text} is missing");
        }
        // DOWN is first.
        assert!(shapes.find("DOWN 3") < shapes.find("UP 1984"));
    }
}
