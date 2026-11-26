//! Detail panel: all values of one host and the RTT plot.

use std::time::SystemTime;

use egui::{RichText, Ui};
use egui_plot::{HoverPosition, Line, MarkerShape, Plot, Points};
use pingtool_core::model::StateSettings;
use pingtool_core::{DetailSnapshot, HostId, RowSnapshot, Snapshot, State, format};

use crate::dialogs::family_text;
use crate::semantics;

/// The data of the RTT plot.
#[derive(Debug, Default, PartialEq)]
pub struct Series {
    /// Lines of consecutive replies. A lost probe ends a line, so the plot shows a gap.
    /// A point is `[seconds before now (negative), RTT in ms]`.
    pub segments: Vec<Vec<[f64; 2]>>,
    /// The lost probes, at the height `top`.
    pub lost: Vec<[f64; 2]>,
    /// The height of the lost markers: above the largest RTT.
    pub top: f64,
}

/// Returns the plot data for the history of a host.
pub fn series(history: &[(SystemTime, Option<u32>)], now: SystemTime) -> Series {
    let max_ms = history
        .iter()
        .filter_map(|(_, rtt)| *rtt)
        .max()
        .map_or(1.0, |us| f64::from(us) / 1000.0);
    let top = (max_ms * 1.15).max(0.1);
    let mut series = Series {
        top,
        ..Series::default()
    };
    let mut current = Vec::new();
    for (at, rtt) in history {
        let x = match now.duration_since(*at) {
            Ok(age) => -age.as_secs_f64(),
            Err(err) => err.duration().as_secs_f64(),
        };
        match rtt {
            Some(us) => current.push([x, f64::from(*us) / 1000.0]),
            None => {
                if !current.is_empty() {
                    series.segments.push(std::mem::take(&mut current));
                }
                series.lost.push([x, top]);
            }
        }
    }
    if !current.is_empty() {
        series.segments.push(current);
    }
    series
}

/// Shows one label and its value in a grid row.
fn row(ui: &mut Ui, label: &str, value: &str) {
    ui.label(label);
    ui.label(value);
    ui.end_row();
}

fn rtt(us: Option<u32>) -> String {
    let mut text = String::new();
    format::rtt_ms(us, &mut text);
    text
}

/// Draws the detail panel for the first selected host.
///
/// `selected_count` is the number of selected hosts. `stale` is true if the data is old.
pub fn show(
    ui: &mut Ui,
    snapshot: &Snapshot,
    selected: Option<HostId>,
    selected_count: usize,
    thresholds: &StateSettings,
    stale: bool,
) {
    let Some(id) = selected else {
        ui.heading("Detail");
        ui.label("No host selected. Click a row in the table.");
        return;
    };
    let Some(host) = snapshot.rows.iter().find(|row| row.id == id) else {
        ui.heading("Detail");
        ui.label("The selected host was removed.");
        return;
    };
    let now = SystemTime::now();
    egui::ScrollArea::vertical().show(ui, |ui| {
        header(ui, host, selected_count, thresholds, stale, now);
        ui.separator();
        values(ui, host);
        ui.separator();
        let detail = snapshot.detail.as_ref().filter(|d| d.id == id);
        plot(ui, detail, now, stale);
    });
}

fn header(
    ui: &mut Ui,
    host: &RowSnapshot,
    selected_count: usize,
    thresholds: &StateSettings,
    stale: bool,
    now: SystemTime,
) {
    if selected_count > 1 {
        ui.label(format!(
            "{selected_count} hosts selected. The panel shows the first."
        ));
    }
    ui.heading(host.target.as_ref());
    if let Some(label) = &host.label {
        ui.label(label.as_ref());
    }
    let state = if stale { State::Stale } else { host.state };
    ui.horizontal(|ui| {
        semantics::state_cell(ui, state);
        let age = now.duration_since(host.state_since).unwrap_or_default();
        let mut text = String::from("since ");
        semantics::relative_age(age.as_secs(), &mut text);
        ui.label(text)
            .on_hover_text(format::rfc3339_local(host.state_since));
    });
    if let Some(reason) = &host.reason {
        ui.label(format!("Reason: {reason}"));
    }
    ui.label(RichText::new(semantics::look(state).meaning).weak());
    let mut text = String::new();
    semantics::thresholds(thresholds, &mut text);
    ui.label(RichText::new(text).weak());
}

fn values(ui: &mut Ui, host: &RowSnapshot) {
    let missing = || format::MISSING.to_owned();
    egui::Grid::new("detail_values")
        .num_columns(2)
        .striped(true)
        .show(ui, |ui| {
            row(
                ui,
                "Address",
                &host.addr.map_or_else(missing, |a| a.to_string()),
            );
            row(
                ui,
                "Name (reverse DNS)",
                host.rev_name.as_deref().unwrap_or(format::MISSING),
            );
            row(ui, "RTT (ms)", &rtt(host.last_rtt_us));
            row(ui, "Avg 10 (ms)", &rtt(host.avg10_us));
            row(
                ui,
                "Min / Avg / Max (ms)",
                &format!(
                    "{} / {} / {}",
                    rtt(host.min_us),
                    rtt(host.avg_us),
                    rtt(host.max_us)
                ),
            );
            row(ui, "Jitter (ms)", &rtt(host.jitter_us));
            let mut loss = String::new();
            format::loss_pct(host.loss_pct, &mut loss);
            row(ui, "Loss (%)", &loss);
            row(ui, "Sent", &host.sent.to_string());
            row(ui, "Received", &host.received.to_string());
            row(ui, "Lost", &host.lost.to_string());
            row(ui, "Late", &host.late.to_string());
            row(
                ui,
                "Reply TTL",
                &host.reply_ttl.map_or_else(missing, |t| t.to_string()),
            );
            let config = &host.config;
            row(ui, "Interval (ms)", &config.interval_ms.to_string());
            row(ui, "Timeout (ms)", &config.timeout_ms.to_string());
            row(ui, "Size (bytes)", &config.payload_len.to_string());
            row(ui, "TTL", &config.ttl.to_string());
            row(ui, "DF", if config.dont_fragment { "on" } else { "off" });
            row(ui, "Address family", family_text(config.family));
            row(ui, "Paused", if config.paused { "yes" } else { "no" });
        });
}

fn plot(ui: &mut Ui, detail: Option<&DetailSnapshot>, now: SystemTime, stale: bool) {
    let Some(detail) = detail else {
        ui.label("Waiting for the history of the host.");
        return;
    };
    ui.label(format!("RTT of the last {} probes", detail.history.len()));
    if stale {
        ui.label("The data is old. The plot does not show the current values.");
    }
    let data = series(&detail.history, now);
    let dark = ui.visuals().dark_mode;
    let lost_color = semantics::color(State::Down, dark);
    let line_color = ui.visuals().text_color().gamma_multiply(0.8);
    let lost_count = data.lost.len();
    Plot::new("rtt_plot")
        .height(200.0)
        .allow_drag(false)
        .allow_zoom(false)
        .allow_scroll(false)
        .include_y(0.0)
        .include_y(data.top * 1.05)
        .y_axis_label("RTT (ms)")
        .x_axis_label("Seconds before now")
        .label_formatter(|position| match position {
            HoverPosition::NearDataPoint {
                plot_name: "Lost",
                position,
                ..
            } => Some(format!("{:.0} s before now\nlost", -position.x)),
            HoverPosition::NearDataPoint { position, .. } => Some(format!(
                "{:.0} s before now\n{:.2} ms",
                -position.x, position.y
            )),
            HoverPosition::Elsewhere { .. } => None,
        })
        .show(ui, |plot| {
            for segment in data.segments {
                plot.line(Line::new("RTT", segment).color(line_color).width(1.5));
            }
            if !data.lost.is_empty() {
                plot.points(
                    Points::new("Lost", data.lost)
                        .shape(MarkerShape::Square)
                        .filled(true)
                        .radius(3.0)
                        .color(lost_color),
                );
            }
        });
    ui.label(
        RichText::new(format!(
            "{lost_count} lost probes: squares at the top in the color of DOWN."
        ))
        .weak(),
    );
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, UNIX_EPOCH};

    use pingtool_core::snapshot::{Diag, HostConfigView, SPARK_LEN};
    use pingtool_core::{Family, HostId};

    use super::*;

    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    #[test]
    fn lost_probes_split_the_line_and_are_markers_at_the_top() {
        let history = vec![
            (at(100), Some(1000)),
            (at(101), Some(2000)),
            (at(102), None),
            (at(103), None),
            (at(104), Some(4000)),
        ];
        let data = series(&history, at(105));
        assert_eq!(
            data.segments,
            vec![vec![[-5.0, 1.0], [-4.0, 2.0]], vec![[-1.0, 4.0]]]
        );
        assert!((data.top - 4.6).abs() < 1e-9);
        assert_eq!(data.lost, vec![[-3.0, data.top], [-2.0, data.top]]);
    }

    #[test]
    fn only_lost_probes() {
        let data = series(&[(at(10), None)], at(10));
        assert!(data.segments.is_empty());
        assert_eq!(data.lost, vec![[-0.0, data.top]]);
        assert!(data.top > 0.0);
        assert_eq!(
            series(&[], at(10)),
            Series {
                top: 1.15,
                ..Series::default()
            }
        );
    }

    fn row(id: u64) -> RowSnapshot {
        RowSnapshot {
            id: HostId(id),
            target: "fw01.cyberdyne.example".into(),
            label: Some("core firewall".into()),
            addr: Some("192.0.2.1".parse().unwrap()),
            rev_name: None,
            state: State::Down,
            state_since: SystemTime::now() - Duration::from_secs(300),
            reason: Some("no reply".into()),
            last_rtt_us: None,
            avg10_us: None,
            min_us: Some(400),
            max_us: Some(9000),
            avg_us: Some(1200),
            jitter_us: Some(50),
            loss_pct: Some(30.0),
            sent: 10,
            received: 7,
            lost: 3,
            late: 0,
            reply_ttl: Some(57),
            spark: [None; SPARK_LEN],
            spark_len: 0,
            config: HostConfigView {
                interval_ms: 1000,
                timeout_ms: 1000,
                payload_len: 32,
                ttl: 64,
                dont_fragment: false,
                paused: false,
                family: Family::Any,
            },
            last_result_age_ms: 0,
        }
    }

    fn render(snapshot: &Snapshot, selected: Option<HostId>, count: usize, stale: bool) -> String {
        let ctx = egui::Context::default();
        let mut text = String::new();
        // Two passes: the first one lays out the grid.
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                show(
                    ui,
                    snapshot,
                    selected,
                    count,
                    &StateSettings::default(),
                    stale,
                );
            });
            output.textures_delta.clear();
            text = format!("{:?}", output.shapes);
        }
        text
    }

    fn snapshot(detail: Option<DetailSnapshot>) -> Snapshot {
        Snapshot {
            seq: 1,
            taken_at: SystemTime::now(),
            rows: vec![row(4)],
            detail,
            counts: [0; State::COUNT],
            diag: Diag::default(),
            events: Arc::new(Vec::new()),
        }
    }

    #[test]
    fn panel_shows_the_values_of_the_selected_host() {
        let now = SystemTime::now();
        let history = vec![
            (now - Duration::from_secs(3), Some(400)),
            (now - Duration::from_secs(2), None),
        ];
        let snap = snapshot(Some(DetailSnapshot {
            id: HostId(4),
            history,
        }));
        let text = render(&snap, Some(HostId(4)), 3, false);
        for expected in [
            "3 hosts selected. The panel shows the first.",
            "fw01.cyberdyne.example",
            "core firewall",
            "DOWN",
            "Reason: no reply",
            "since 5 min",
            "0.40 / 1.20 / 9.00",
            "30.0",
            "192.0.2.1",
            "RTT of the last 2 probes",
            "1 lost probes",
        ] {
            assert!(text.contains(expected), "{expected:?} is missing");
        }
    }

    #[test]
    fn panel_without_a_selection_or_history() {
        let snap = snapshot(None);
        assert!(render(&snap, None, 0, false).contains("No host selected."));
        assert!(render(&snap, Some(HostId(4)), 1, false).contains("Waiting for the history"));
        assert!(render(&snap, Some(HostId(99)), 1, false).contains("was removed"));
        let stale = render(
            &snapshot(Some(DetailSnapshot {
                id: HostId(4),
                history: vec![],
            })),
            Some(HostId(4)),
            1,
            true,
        );
        assert!(stale.contains("STALE"));
        assert!(stale.contains("The data is old."));
    }
}
