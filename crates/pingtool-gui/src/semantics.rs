//! State registry: label, shape, and colors of each state.
//!
//! This module is the only place that maps a state to its look. No other module uses a
//! color literal for a state. The criticality class of the interface is C2 operational: a
//! misread state causes a late reaction to an outage or a wrong ticket.
//!
//! Rules:
//!
//! - A state always shows with its shape and its label. Color is the third channel, so
//!   the table stays correct in grayscale.
//! - `PENDING`, `PAUSED`, `STALE`, and `UNRESOLVED` never use the `UP` color.
//! - The `DOWN` and `DEGRADED` colors are for states only. Selection, links, and buttons
//!   use the accent color of egui.

use std::fmt::Write;

use egui::{Color32, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};
use pingtool_core::State;
use pingtool_core::model::StateSettings;

/// The shape of a state. Each state has its own shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    /// `UP`.
    FilledCircle,
    /// `DEGRADED`.
    FilledTriangle,
    /// `DOWN`.
    FilledSquare,
    /// `UNRESOLVED`: a square outline with a question mark.
    QuestionSquare,
    /// `PENDING`.
    CircleOutline,
    /// `PAUSED`: two vertical bars.
    PauseBars,
    /// `STALE`: a clock outline.
    ClockOutline,
}

/// The look and the meaning of one state.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// The state.
    pub state: State,
    /// The label. It is the name of the state in uppercase.
    pub label: &'static str,
    /// The shape.
    pub shape: Shape,
    /// The color on a light background.
    pub light: Color32,
    /// The color on a dark background.
    pub dark: Color32,
    /// What the state tells the operator, for tooltips.
    pub meaning: &'static str,
}

const NEUTRAL_LIGHT: Color32 = Color32::from_rgb(0x6B, 0x72, 0x80);
const NEUTRAL_DARK: Color32 = Color32::from_rgb(0x9C, 0xA3, 0xAF);

/// The registry. The order is that of [`State::ALL`].
pub const REGISTRY: [Look; State::COUNT] = [
    Look {
        state: State::Up,
        label: "UP",
        shape: Shape::FilledCircle,
        light: Color32::from_rgb(0x00, 0x7A, 0x5A),
        dark: Color32::from_rgb(0x3D, 0xD6, 0xA3),
        meaning: "The host replies.",
    },
    Look {
        state: State::Degraded,
        label: "DEGRADED",
        shape: Shape::FilledTriangle,
        light: Color32::from_rgb(0xB3, 0x6B, 0x00),
        dark: Color32::from_rgb(0xF2, 0xB1, 0x3A),
        meaning: "The host replies, but the loss or the RTT is at or above its threshold.",
    },
    Look {
        state: State::Down,
        label: "DOWN",
        shape: Shape::FilledSquare,
        light: Color32::from_rgb(0xC0, 0x39, 0x2B),
        dark: Color32::from_rgb(0xFF, 0x6B, 0x5E),
        meaning: "The host did not reply to consecutive probes.",
    },
    Look {
        state: State::Unresolved,
        label: "UNRESOLVED",
        shape: Shape::QuestionSquare,
        light: Color32::from_rgb(0x7B, 0x3F, 0xA0),
        dark: Color32::from_rgb(0xC7, 0x9B, 0xEA),
        meaning: "pingtool has no address for the target. It sends no probes.",
    },
    Look {
        state: State::Pending,
        label: "PENDING",
        shape: Shape::CircleOutline,
        light: NEUTRAL_LIGHT,
        dark: NEUTRAL_DARK,
        meaning: "No probe has a result. The state of the host is unknown.",
    },
    Look {
        state: State::Paused,
        label: "PAUSED",
        shape: Shape::PauseBars,
        light: NEUTRAL_LIGHT,
        dark: NEUTRAL_DARK,
        meaning: "The user paused the host. The state of the host is unknown.",
    },
    Look {
        state: State::Stale,
        label: "STALE",
        shape: Shape::ClockOutline,
        light: NEUTRAL_LIGHT,
        dark: NEUTRAL_DARK,
        meaning: "pingtool has no new result. This shows a fault in pingtool, not in the host.",
    },
];

/// The states in the order of the summary bar: `DOWN` first, then the order of the registry.
pub const SUMMARY_ORDER: [State; State::COUNT] = [
    State::Down,
    State::Up,
    State::Degraded,
    State::Unresolved,
    State::Pending,
    State::Paused,
    State::Stale,
];

/// Returns the look of `state`.
pub fn look(state: State) -> &'static Look {
    &REGISTRY[state.index()]
}

/// Returns the color of `state` for a dark or a light background.
pub fn color(state: State, dark: bool) -> Color32 {
    let look = look(state);
    if dark { look.dark } else { look.light }
}

/// Time in which the highlight of a state change fades out.
pub const TRANSITION: std::time::Duration = std::time::Duration::from_secs(2);

/// Returns the background tint of a row in `state`.
///
/// Only `DOWN` has a tint, so that a host that needs action stands out from a distance.
/// The shape and the label stay the main channels. The tint is faint, so that the text
/// keeps its contrast.
pub fn row_tint(state: State, dark: bool) -> Option<Color32> {
    (state == State::Down)
        .then(|| color(State::Down, dark).gamma_multiply(if dark { 0.16 } else { 0.12 }))
}

/// Returns the background of a row that changed to `state`, `progress` from 0 (the change)
/// to 1 (the end of [`TRANSITION`]). The highlight fades out. It does not flash.
pub fn transition_tint(state: State, dark: bool, progress: f32) -> Color32 {
    color(state, dark).gamma_multiply(0.22 * (1.0 - progress.clamp(0.0, 1.0)))
}

/// Reports whether a change from `from` to `to` gets a highlight.
///
/// The first result of a host after the start, an add, or a reset is not a change that
/// the operator must see, so a change from `PENDING` gets none. A pause by the user also
/// gets none.
pub fn highlights(from: State, to: State) -> bool {
    from != to && from != State::Pending && to != State::Paused && from != State::Paused
}

/// Side of the square in which [`draw_shape`] draws, for a text of the given height.
pub fn shape_size(text_height: f32) -> f32 {
    (text_height * 0.8).round()
}

/// Draws the shape of `state` into the square `rect`.
pub fn draw_shape(painter: &Painter, rect: Rect, state: State, color: Color32) {
    let center = rect.center();
    let side = rect.width().min(rect.height());
    let radius = side / 2.0;
    let line = Stroke::new((side / 7.0).max(1.5), color);
    match look(state).shape {
        Shape::FilledCircle => {
            painter.circle_filled(center, radius, color);
        }
        Shape::FilledTriangle => {
            let points = vec![
                Pos2::new(center.x, center.y - radius),
                Pos2::new(center.x + radius, center.y + radius),
                Pos2::new(center.x - radius, center.y + radius),
            ];
            painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
        }
        Shape::FilledSquare => {
            painter.rect_filled(
                Rect::from_center_size(center, Vec2::splat(side)),
                0.0,
                color,
            );
        }
        Shape::QuestionSquare => {
            let square = Rect::from_center_size(center, Vec2::splat(side));
            painter.rect_stroke(square, 0.0, line, StrokeKind::Inside);
            // The question mark stays readable at small sizes regardless of
            // the font, its hinting or the display scale.
            let unit = side / 12.0;
            let point = |x, y| center + Vec2::new(x, y) * unit;
            let curve = |points| {
                painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                    points,
                    false,
                    Color32::TRANSPARENT,
                    Stroke::new(1.1 * unit, color),
                ));
            };
            let bend = point(1.5, -1.6);
            curve([point(-1.5, -1.6), point(-1.5, -3.4), point(1.5, -3.4), bend]);
            curve([bend, point(1.5, -0.5), point(0.0, -0.5), point(0.0, 0.8)]);
            painter.circle_filled(point(0.0, 2.6), 0.8 * unit, color);
        }
        Shape::CircleOutline => {
            painter.circle_stroke(center, radius - line.width / 2.0, line);
        }
        Shape::PauseBars => {
            let bar = Vec2::new(side * 0.3, side);
            let offset = Vec2::new(side * 0.27, 0.0);
            painter.rect_filled(Rect::from_center_size(center - offset, bar), 0.0, color);
            painter.rect_filled(Rect::from_center_size(center + offset, bar), 0.0, color);
        }
        Shape::ClockOutline => {
            painter.circle_stroke(center, radius - line.width / 2.0, line);
            // The hands show three o'clock.
            painter.line_segment([center, center - Vec2::new(0.0, radius * 0.6)], line);
            painter.line_segment([center, center + Vec2::new(radius * 0.5, 0.0)], line);
        }
    }
}

/// Shows the shape and the label of `state`. This is the only way to show a state.
pub fn state_cell(ui: &mut Ui, state: State) -> Response {
    let dark = ui.visuals().dark_mode;
    state_cell_themed(ui, state, dark)
}

/// Shows the shape and the label of `state` with the color for a dark or a light background.
pub fn state_cell_themed(ui: &mut Ui, state: State, dark: bool) -> Response {
    let look = look(state);
    let color = color(state, dark);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let text_height = ui.text_style_height(&egui::TextStyle::Body);
        let side = shape_size(text_height);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(side, text_height), Sense::hover());
        let square = Rect::from_center_size(rect.center(), Vec2::splat(side));
        draw_shape(ui.painter(), square, state, color);
        ui.colored_label(color, look.label);
    })
    .response
}

/// Draws diagonal lines over `rect`. A row with the state `STALE` has this pattern.
pub fn hatch(painter: &Painter, rect: Rect, dark: bool) {
    let color = color(State::Stale, dark).gamma_multiply(0.35);
    let stroke = Stroke::new(1.0, color);
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let height = rect.height();
    let mut x = rect.left() - height;
    while x < rect.right() {
        painter.line_segment(
            [
                Pos2::new(x, rect.bottom()),
                Pos2::new(x + height, rect.top()),
            ],
            stroke,
        );
        x += 8.0;
    }
}

/// Writes the thresholds of the state machine into `out`, for the tooltip of a state cell:
/// "DOWN after 3 lost, DEGRADED at loss >= 5 %".
pub fn thresholds(settings: &StateSettings, out: &mut String) {
    let _ = write!(
        out,
        "DOWN after {} lost, DEGRADED at loss >= {} %",
        settings.down_after, settings.loss_warn_pct
    );
    if settings.rtt_warn_ms > 0.0 {
        let _ = write!(out, " or average 10 >= {} ms", settings.rtt_warn_ms);
    }
}

/// Writes an age into `out` with one unit: "42 s", "4 min", "3 h", "12 d".
pub fn relative_age(seconds: u64, out: &mut String) {
    let _ = match seconds {
        0..60 => write!(out, "{seconds} s"),
        60..3600 => write!(out, "{} min", seconds / 60),
        3600..86_400 => write!(out, "{} h", seconds / 3600),
        _ => write!(out, "{} d", seconds / 86_400),
    };
}

/// Shows all states in the light and the dark theme, for a visual check of the registry.
pub fn gallery(ui: &mut Ui) {
    for (dark, name, background) in [
        (false, "Light theme", Color32::from_gray(248)),
        (true, "Dark theme", Color32::from_gray(27)),
    ] {
        egui::Frame::new()
            .fill(background)
            .inner_margin(8.0)
            .show(ui, |ui| {
                let text = if dark {
                    Color32::from_gray(200)
                } else {
                    Color32::from_gray(60)
                };
                ui.colored_label(text, name);
                for look in &REGISTRY {
                    ui.horizontal(|ui| {
                        state_cell_themed(ui, look.state, dark);
                        ui.colored_label(text, look.meaning);
                    });
                }
                let (rect, _) = ui.allocate_exact_size(Vec2::new(200.0, 18.0), Sense::hover());
                hatch(ui.painter(), rect, dark);
            });
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_state_has_its_entry_at_its_index() {
        for state in State::ALL {
            assert_eq!(look(state).state, state);
            assert_eq!(look(state).label, state.as_str());
            assert!(!look(state).meaning.is_empty());
        }
    }

    #[test]
    fn every_state_has_its_own_shape() {
        let shapes: HashSet<Shape> = REGISTRY.iter().map(|look| look.shape).collect();
        assert_eq!(shapes.len(), State::COUNT);
    }

    #[test]
    fn state_symbols_do_not_use_font_glyphs() {
        let ctx = egui::Context::default();
        for state in State::ALL {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                let rect = Rect::from_min_size(ui.min_rect().min, Vec2::splat(12.0));
                draw_shape(ui.painter(), rect, state, color(state, false));
            });
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
            for shape in output.shapes {
                assert!(!matches!(shape.shape, egui::Shape::Text(_)), "{state:?}");
            }
        }
    }

    #[test]
    fn colors_are_those_of_the_specification() {
        let hex = |c: Color32| format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b());
        let table = [
            (State::Up, "#007A5A", "#3DD6A3"),
            (State::Degraded, "#B36B00", "#F2B13A"),
            (State::Down, "#C0392B", "#FF6B5E"),
            (State::Unresolved, "#7B3FA0", "#C79BEA"),
            (State::Pending, "#6B7280", "#9CA3AF"),
            (State::Paused, "#6B7280", "#9CA3AF"),
            (State::Stale, "#6B7280", "#9CA3AF"),
        ];
        for (state, light, dark) in table {
            assert_eq!(hex(color(state, false)), light, "{state}");
            assert_eq!(hex(color(state, true)), dark, "{state}");
        }
    }

    #[test]
    fn only_up_has_the_up_color() {
        for state in State::ALL.into_iter().filter(|s| *s != State::Up) {
            assert_ne!(color(state, false), color(State::Up, false), "{state}");
            assert_ne!(color(state, true), color(State::Up, true), "{state}");
        }
    }

    #[test]
    fn down_and_degraded_colors_are_for_one_state_only() {
        for alert in [State::Down, State::Degraded] {
            for state in State::ALL.into_iter().filter(|s| *s != alert) {
                assert_ne!(color(state, false), color(alert, false));
                assert_ne!(color(state, true), color(alert, true));
            }
        }
    }

    #[test]
    fn only_down_has_a_row_tint() {
        for state in State::ALL {
            for dark in [false, true] {
                assert_eq!(row_tint(state, dark).is_some(), state == State::Down);
            }
        }
    }

    #[test]
    fn transitions_from_pending_and_pauses_have_no_highlight() {
        assert!(highlights(State::Up, State::Down));
        assert!(highlights(State::Down, State::Up));
        assert!(!highlights(State::Pending, State::Up));
        assert!(!highlights(State::Up, State::Paused));
        assert!(!highlights(State::Paused, State::Up));
        assert!(!highlights(State::Up, State::Up));
        let start = transition_tint(State::Down, true, 0.0);
        let end = transition_tint(State::Down, true, 1.0);
        assert!(start.a() > 0 && end.a() == 0);
    }

    #[test]
    fn summary_order_has_each_state_once_and_down_first() {
        assert_eq!(SUMMARY_ORDER[0], State::Down);
        let states: HashSet<State> = SUMMARY_ORDER.into_iter().collect();
        assert_eq!(states.len(), State::COUNT);
    }

    #[test]
    fn thresholds_text() {
        let mut settings = StateSettings::default();
        let mut out = String::new();
        thresholds(&settings, &mut out);
        assert_eq!(out, "DOWN after 3 lost, DEGRADED at loss >= 5 %");
        settings.rtt_warn_ms = 150.0;
        out.clear();
        thresholds(&settings, &mut out);
        assert_eq!(
            out,
            "DOWN after 3 lost, DEGRADED at loss >= 5 % or average 10 >= 150 ms"
        );
    }

    #[test]
    fn relative_age_uses_one_unit() {
        let age = |seconds| {
            let mut out = String::new();
            relative_age(seconds, &mut out);
            out
        };
        assert_eq!(age(0), "0 s");
        assert_eq!(age(59), "59 s");
        assert_eq!(age(60), "1 min");
        assert_eq!(age(299), "4 min");
        assert_eq!(age(3600), "1 h");
        assert_eq!(age(86_399), "23 h");
        assert_eq!(age(86_400 * 12), "12 d");
    }

    /// Draws all states in a headless egui pass. A wrong painter call fails here.
    #[test]
    fn gallery_draws_without_a_window() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            gallery(ui);
        });
        assert!(output.shapes.len() > State::COUNT * 2);
        // No renderer takes the font texture in this test.
        output.textures_delta.clear();
    }
}
