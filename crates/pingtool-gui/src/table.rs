//! Host table: virtual rows, sort, filter, selection.
//!
//! The table draws only the visible rows. It sorts and filters only when a new snapshot
//! arrives or when the user changes the sort or the filter. The selection uses
//! [`HostId`], so it stays through sorts, filters, and snapshots.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::SystemTime;

use egui::{
    Align, Layout, Modifiers, Pos2, Rect, Sense, Ui, UiBuilder, Vec2, emath::GuiRounding as _,
};
use egui_extras::{Column as Width, TableBuilder};
use pingtool_core::model::{DEFAULT_COLUMNS, StateSettings};
use pingtool_core::snapshot::SPARK_LEN;
use pingtool_core::{HostId, RowSnapshot, Snapshot, State, format};

use crate::semantics;

/// One column of the host table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Column {
    State,
    Target,
    TargetIp,
    Label,
    Ip,
    Name,
    Rtt,
    Avg10,
    Min,
    Max,
    Avg,
    Jitter,
    Loss,
    Sent,
    Received,
    Lost,
    Late,
    Spark,
    StateSince,
    Reason,
    Interval,
    Timeout,
    Size,
    Ttl,
    Df,
    ReplyTtl,
}

impl Column {
    /// All columns in the default order.
    pub const ALL: [Column; 26] = [
        Column::State,
        Column::Target,
        Column::TargetIp,
        Column::Label,
        Column::Ip,
        Column::Name,
        Column::Rtt,
        Column::Avg10,
        Column::Min,
        Column::Max,
        Column::Avg,
        Column::Jitter,
        Column::Loss,
        Column::Sent,
        Column::Received,
        Column::Lost,
        Column::Late,
        Column::Spark,
        Column::StateSince,
        Column::Reason,
        Column::Interval,
        Column::Timeout,
        Column::Size,
        Column::Ttl,
        Column::Df,
        Column::ReplyTtl,
    ];

    /// Returns the key of the column in `ui.columns` of `settings.toml`.
    pub fn key(self) -> &'static str {
        match self {
            Column::State => "state",
            Column::Target => "target",
            Column::TargetIp => "target_ip",
            Column::Label => "label",
            Column::Ip => "ip",
            Column::Name => "name",
            Column::Rtt => "rtt",
            Column::Avg10 => "avg10",
            Column::Min => "min",
            Column::Max => "max",
            Column::Avg => "avg",
            Column::Jitter => "jitter",
            Column::Loss => "loss",
            Column::Sent => "sent",
            Column::Received => "received",
            Column::Lost => "lost",
            Column::Late => "late",
            Column::Spark => "spark",
            Column::StateSince => "state_since",
            Column::Reason => "reason",
            Column::Interval => "interval",
            Column::Timeout => "timeout",
            Column::Size => "size",
            Column::Ttl => "ttl",
            Column::Df => "df",
            Column::ReplyTtl => "reply_ttl",
        }
    }

    /// Returns the column for a key of `ui.columns`.
    pub fn from_key(key: &str) -> Option<Column> {
        Column::ALL.into_iter().find(|c| c.key() == key)
    }

    /// Returns the header text. A column with a unit gives the unit.
    pub fn header(self) -> &'static str {
        match self {
            Column::State => "State",
            Column::Target => "Target",
            Column::TargetIp => "Target / IP",
            Column::Label => "Label",
            Column::Ip => "IP",
            Column::Name => "Name (reverse DNS)",
            Column::Rtt => "RTT (ms)",
            Column::Avg10 => "Avg 10 (ms)",
            Column::Min => "Min (ms)",
            Column::Max => "Max (ms)",
            Column::Avg => "Avg (ms)",
            Column::Jitter => "Jitter (ms)",
            Column::Loss => "Loss (%)",
            Column::Sent => "Sent",
            Column::Received => "Received",
            Column::Lost => "Lost",
            Column::Late => "Late",
            Column::Spark => "Last 30",
            Column::StateSince => "State since",
            Column::Reason => "Reason",
            Column::Interval => "Interval (ms)",
            Column::Timeout => "Timeout (ms)",
            Column::Size => "Size (bytes)",
            Column::Ttl => "TTL",
            Column::Df => "DF",
            Column::ReplyTtl => "Reply TTL",
        }
    }

    /// Reports whether the user can sort by the column.
    pub fn sortable(self) -> bool {
        self != Column::Spark
    }

    /// Reports whether the column shows a number. Numbers are right-aligned.
    fn numeric(self) -> bool {
        !matches!(
            self,
            Column::State
                | Column::Target
                | Column::TargetIp
                | Column::Label
                | Column::Ip
                | Column::Name
                | Column::Spark
                | Column::StateSince
                | Column::Reason
                | Column::Df
        )
    }

    /// Returns the largest start width of a text column in points. The user can make the
    /// column wider. A longer text is cut, and its tooltip shows all of it.
    fn max_fit(self) -> f32 {
        match self {
            Column::Target | Column::TargetIp => 240.0,
            Column::Ip => 280.0,
            Column::Label | Column::Name => 200.0,
            _ => f32::INFINITY,
        }
    }

    /// Returns the widest value of a column with values of a known size, in the monospace
    /// font. The start width of the column fits it.
    fn template(self) -> Option<&'static str> {
        match self {
            Column::Rtt
            | Column::Avg10
            | Column::Min
            | Column::Max
            | Column::Avg
            | Column::Jitter
            | Column::Interval
            | Column::Timeout
            | Column::Size => Some("00000"),
            Column::Loss => Some("100.0"),
            Column::Sent | Column::Received | Column::Lost | Column::Late => Some("000000"),
            Column::Ttl | Column::ReplyTtl => Some("000"),
            Column::Df => Some("off"),
            _ => None,
        }
    }

    /// Reports whether the values use the monospace font, so that the digits line up.
    fn monospace(self) -> bool {
        self.numeric() || self == Column::Ip || self == Column::Df
    }
}

/// Width of the "Last 30" column at the start, in points.
const SPARK_WIDTH: f32 = 110.0;
/// Smallest width of a column, in points.
const MIN_WIDTH: f32 = 32.0;
/// Space that a cell adds to its content, in points.
const CELL_PAD: f32 = 10.0;
/// Width that the Reason column keeps when the text columns get smaller, in points.
const REASON_MIN: f32 = 120.0;
/// Smallest start width of a name column in a narrow window, in points.
const TEXT_MIN: f32 = 100.0;

/// Returns the text of the column "Target / IP" and the address for its tooltip.
///
/// A target that is an IP address shows once and has no tooltip. A name shows with the
/// resolved address in the tooltip.
pub fn target_ip(row: &RowSnapshot) -> (&str, Option<IpAddr>) {
    if row.target.parse::<IpAddr>().is_ok() {
        (&row.target, None)
    } else {
        (&row.target, row.addr)
    }
}

/// Returns the width of `text` in `font` in points.
fn text_width(ui: &Ui, text: impl Into<String>, font: egui::FontId) -> f32 {
    ui.fonts_mut(|f| {
        f.layout_no_wrap(text.into(), font, egui::Color32::PLACEHOLDER)
            .size()
            .x
    })
}

/// Returns the start width and the minimum width in a narrow window. Measure
/// the header, fixed templates and state labels just once for both widths.
///
/// The function measures text. Call it only when the columns or the hosts change, never
/// for each snapshot.
fn fit_widths(ui: &Ui, column: Column, rows: &[RowSnapshot]) -> (f32, f32) {
    let body = egui::TextStyle::Body.resolve(ui.style());
    let mono = egui::TextStyle::Monospace.resolve(ui.style());
    let text_height = ui.text_style_height(&egui::TextStyle::Body);
    let triangle = text_height * 0.45 + 4.0 + ui.spacing().item_spacing.x;
    let header = text_width(ui, column.header(), body.clone()) + triangle;
    let width = |content: f32| {
        (header.max(content) + CELL_PAD)
            .min(column.max_fit() + CELL_PAD)
            .max(MIN_WIDTH)
            .ceil()
    };
    let content = match column {
        Column::State => {
            let label = semantics::REGISTRY
                .iter()
                .map(|look| text_width(ui, look.label, body.clone()))
                .fold(0.0, f32::max);
            semantics::shape_size(text_height) + crate::theme::GAP_SHAPE + label
        }
        Column::Spark => SPARK_WIDTH - CELL_PAD,
        Column::Reason => 0.0,
        Column::StateSince => text_width(ui, "59 min", body.clone()),
        Column::Target | Column::TargetIp | Column::Label | Column::Name => {
            let cap = column.max_fit();
            let mut widest: f32 = 0.0;
            let mut longest_ipv4 = "";
            let mut previous = None;
            for row in rows {
                let text = match column {
                    Column::Label => row.label.as_deref().unwrap_or(format::MISSING),
                    Column::Name => row.rev_name.as_deref().unwrap_or(format::MISSING),
                    _ => &row.target,
                };
                if previous == Some(text) {
                    continue;
                }
                previous = Some(text);
                // IPv4 literals have three dots and tabular digits. Shape the
                // longest one once, instead of laying out thousands of addresses.
                if matches!(column, Column::Target | Column::TargetIp)
                    && text.parse::<std::net::Ipv4Addr>().is_ok()
                {
                    if text.len() > longest_ipv4.len() {
                        longest_ipv4 = text;
                    }
                    continue;
                }
                // The bundled font uses tabular digits. Let egui reuse the layout
                // of numbered hostnames and IPv6 addresses with the same pattern.
                // Keep user labels and reverse DNS results literal.
                let template = if matches!(column, Column::Target | Column::TargetIp) {
                    text.replace(|c: char| c.is_ascii_digit(), "0")
                } else {
                    text.to_owned()
                };
                widest = widest.max(text_width(ui, template, body.clone()));
                if widest >= cap {
                    break;
                }
            }
            if !longest_ipv4.is_empty() && widest < cap {
                widest = widest.max(text_width(ui, longest_ipv4, body.clone()));
            }
            return (width(widest), width(0.0).max(TEXT_MIN));
        }
        Column::Ip => {
            const IPV4: &str = "000.000.000.000";
            let minimum = width(text_width(ui, IPV4, mono.clone()));
            // The address column uses monospace. Only the longest formatted
            // IPv6 address can need more space than the IPv4 template.
            let mut longest = String::new();
            let mut buf = String::new();
            for addr in rows.iter().filter_map(|r| r.addr) {
                if addr.is_ipv6() {
                    buf.clear();
                    let _ = write!(buf, "{addr}");
                    if buf.len() > longest.len() {
                        longest.clone_from(&buf);
                    }
                }
            }
            let start = if longest.len() > IPV4.len() {
                width(text_width(ui, longest, mono))
            } else {
                minimum
            };
            return (start, minimum);
        }
        _ => column
            .template()
            .map_or(0.0, |t| text_width(ui, t, mono.clone())),
    };
    let fixed = width(content);
    (fixed, fixed)
}

/// Returns the columns for the keys of `ui.columns`. An unknown key is ignored. If no key
/// is known, the result is the default columns.
pub fn columns_from_keys(keys: &[String]) -> Vec<Column> {
    let mut columns: Vec<Column> = Vec::new();
    for column in keys.iter().filter_map(|key| Column::from_key(key)) {
        if !columns.contains(&column) {
            columns.push(column);
        }
    }
    if columns.is_empty() {
        columns = DEFAULT_COLUMNS
            .iter()
            .filter_map(|key| Column::from_key(key))
            .collect();
    }
    columns
}

/// The sort order of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    /// The column of the sort key.
    pub column: Column,
    /// Small values first. For the state: the state that needs the most attention first.
    pub ascending: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Self {
            column: Column::State,
            ascending: true,
        }
    }
}

/// Compares two texts in natural order: case-insensitive, and digits as numbers, so that
/// "sw2" comes before "sw10".
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    loop {
        match (a.first(), b.first()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let len_a = a.iter().take_while(|c| c.is_ascii_digit()).count();
                let len_b = b.iter().take_while(|c| c.is_ascii_digit()).count();
                let (digits_a, rest_a) = a.split_at(len_a);
                let (digits_b, rest_b) = b.split_at(len_b);
                let trim = |d: &[u8]| -> usize { d.iter().take_while(|c| **c == b'0').count() };
                let (digits_a, digits_b) =
                    (&digits_a[trim(digits_a)..], &digits_b[trim(digits_b)..]);
                let order = digits_a
                    .len()
                    .cmp(&digits_b.len())
                    .then_with(|| digits_a.cmp(digits_b));
                if order != Ordering::Equal {
                    return order;
                }
                (a, b) = (rest_a, rest_b);
            }
            (Some(x), Some(y)) => {
                let order = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                (a, b) = (&a[1..], &b[1..]);
            }
        }
    }
}

/// Returns the numeric sort key of an address. IPv4 addresses come before IPv6 addresses.
fn ip_key(addr: IpAddr) -> (u8, u128) {
    match addr {
        IpAddr::V4(v4) => (4, u128::from(u32::from(v4))),
        IpAddr::V6(v6) => (6, u128::from(v6)),
    }
}

/// Compares two optional values. A missing value comes last in both directions.
fn missing_last<T: PartialOrd>(a: Option<T>, b: Option<T>, ascending: bool) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => {
            let order = a.partial_cmp(&b).unwrap_or(Ordering::Equal);
            if ascending { order } else { order.reverse() }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn text_missing_last(a: Option<&str>, b: Option<&str>, ascending: bool) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => {
            let order = natural_cmp(a, b);
            if ascending { order } else { order.reverse() }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Compares two rows by the key of `column`.
pub fn compare(a: &RowSnapshot, b: &RowSnapshot, sort: Sort) -> Ordering {
    let asc = sort.ascending;
    let num = |x: u64, y: u64| missing_last(Some(x), Some(y), asc);
    match sort.column {
        Column::State => num(a.state.severity().into(), b.state.severity().into()),
        Column::Target | Column::TargetIp => {
            text_missing_last(Some(&a.target), Some(&b.target), asc)
        }
        Column::Label => text_missing_last(a.label.as_deref(), b.label.as_deref(), asc),
        Column::Ip => missing_last(a.addr.map(ip_key), b.addr.map(ip_key), asc),
        Column::Name => text_missing_last(a.rev_name.as_deref(), b.rev_name.as_deref(), asc),
        Column::Rtt => missing_last(a.last_rtt_us, b.last_rtt_us, asc),
        Column::Avg10 => missing_last(a.avg10_us, b.avg10_us, asc),
        Column::Min => missing_last(a.min_us, b.min_us, asc),
        Column::Max => missing_last(a.max_us, b.max_us, asc),
        Column::Avg => missing_last(a.avg_us, b.avg_us, asc),
        Column::Jitter => missing_last(a.jitter_us, b.jitter_us, asc),
        Column::Loss => missing_last(a.loss_pct, b.loss_pct, asc),
        Column::Sent => num(a.sent, b.sent),
        Column::Received => num(a.received, b.received),
        Column::Lost => num(a.lost, b.lost),
        Column::Late => num(a.late, b.late),
        Column::Spark => Ordering::Equal,
        Column::StateSince => missing_last(Some(a.state_since), Some(b.state_since), asc),
        Column::Reason => text_missing_last(a.reason.as_deref(), b.reason.as_deref(), asc),
        Column::Interval => num(a.config.interval_ms.into(), b.config.interval_ms.into()),
        Column::Timeout => num(a.config.timeout_ms.into(), b.config.timeout_ms.into()),
        Column::Size => num(a.config.payload_len.into(), b.config.payload_len.into()),
        Column::Ttl => num(a.config.ttl.into(), b.config.ttl.into()),
        Column::Df => num(a.config.dont_fragment.into(), b.config.dont_fragment.into()),
        Column::ReplyTtl => missing_last(a.reply_ttl, b.reply_ttl, asc),
    }
}

/// Reports whether `haystack` contains `needle`, without regard to ASCII case.
/// `needle` must be in lowercase.
fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    let (hay, needle) = (haystack.as_bytes(), needle.as_bytes());
    if needle.is_empty() {
        return true;
    }
    hay.windows(needle.len()).any(|window| {
        window
            .iter()
            .zip(needle)
            .all(|(h, n)| h.to_ascii_lowercase() == *n)
    })
}

/// The filter of the table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// Text that the target, the label, the IP, or the name must contain.
    pub text: String,
    /// The state that a row must have. The summary bar sets it.
    pub state: Option<State>,
}

impl Filter {
    /// Reports whether `row` passes the filter. `needle` is the filter text in lowercase.
    /// `buf` is a text buffer for the address.
    fn matches(&self, row: &RowSnapshot, needle: &str, buf: &mut String) -> bool {
        if self.state.is_some_and(|state| row.state != state) {
            return false;
        }
        if needle.is_empty() {
            return true;
        }
        if contains_ignore_case(&row.target, needle)
            || row
                .label
                .as_deref()
                .is_some_and(|l| contains_ignore_case(l, needle))
            || row
                .rev_name
                .as_deref()
                .is_some_and(|n| contains_ignore_case(n, needle))
        {
            return true;
        }
        let Some(addr) = row.addr else {
            return false;
        };
        buf.clear();
        let _ = write!(buf, "{addr}");
        contains_ignore_case(buf, needle)
    }
}

/// What the view was built for. A change gives a new build.
#[derive(Clone, Debug, PartialEq)]
struct BuiltFor {
    seq: u64,
    rows: usize,
    sort: Sort,
    filter: Filter,
    freeze: bool,
}

/// The visible rows of the table, in their order.
#[derive(Debug, Default)]
pub struct View {
    /// Indices into `snapshot.rows`, in the order of the table.
    pub order: Vec<usize>,
    /// The identifiers of the rows of `order`, in the same order.
    pub ids: Vec<HostId>,
    built: Option<BuiltFor>,
    position: HashMap<HostId, usize>,
    rtt_keys: Vec<u64>,
    buf: String,
}

/// Sort compact keys instead of repeatedly looking up two large snapshot rows.
/// The engine publishes in increasing HostId order, so the low 32 bits (the
/// row index) break ties by ID even after filtering. Fall back to the general
/// comparator if the input does not have that order or a key would not fit.
fn sort_rtt(
    order: &mut [usize],
    rows: &[RowSnapshot],
    ascending: bool,
    keys: &mut Vec<u64>,
) -> bool {
    if rows.len() > u32::MAX as usize {
        return false;
    }
    keys.clear();
    keys.reserve(order.len());
    let mut last = None;
    for &index in order.iter() {
        let row = &rows[index];
        if last.is_some_and(|id| id >= row.id) {
            return false;
        }
        last = Some(row.id);
        // Reserve the highest key for missing values in both directions.
        let key = match row.last_rtt_us {
            None => u32::MAX,
            Some(u32::MAX) => return false,
            Some(us) if ascending => us,
            Some(us) => u32::MAX - 1 - us,
        };
        keys.push((u64::from(key) << 32) | index as u64);
    }
    keys.sort_unstable();
    for (index, &key) in order.iter_mut().zip(keys.iter()) {
        *index = key as u32 as usize;
    }
    true
}

impl View {
    /// Builds the view again if the snapshot, the sort, the filter, or the freeze changed.
    /// Returns true if it built the view.
    ///
    /// With `freeze`, the rows keep their order. New rows come at the end.
    pub fn update(
        &mut self,
        snapshot: &Snapshot,
        sort: Sort,
        filter: &Filter,
        freeze: bool,
    ) -> bool {
        let wanted = BuiltFor {
            seq: snapshot.seq,
            rows: snapshot.rows.len(),
            sort,
            filter: filter.clone(),
            freeze,
        };
        if self.built.as_ref() == Some(&wanted) {
            return false;
        }
        let keep_order = freeze && self.built.is_some();
        self.built = Some(wanted);

        let rows = &snapshot.rows;
        let needle = filter.text.trim().to_ascii_lowercase();
        let buf = &mut self.buf;
        if keep_order {
            self.position.clear();
            self.position
                .extend(rows.iter().enumerate().map(|(index, row)| (row.id, index)));
            let mut order = Vec::with_capacity(rows.len());
            let mut seen = HashSet::with_capacity(self.ids.len());
            for id in &self.ids {
                if let Some(&index) = self.position.get(id) {
                    seen.insert(*id);
                    if filter.matches(&rows[index], &needle, buf) {
                        order.push(index);
                    }
                }
            }
            for (index, row) in rows.iter().enumerate() {
                if !seen.contains(&row.id) && filter.matches(row, &needle, buf) {
                    order.push(index);
                }
            }
            self.order = order;
        } else {
            self.order.clear();
            self.order.reserve(rows.len());
            self.order.extend(
                rows.iter()
                    .enumerate()
                    .filter(|(_, row)| filter.matches(row, &needle, buf))
                    .map(|(index, _)| index),
            );
            if sort.column != Column::Rtt
                || !sort_rtt(&mut self.order, rows, sort.ascending, &mut self.rtt_keys)
            {
                self.order.sort_by(|&a, &b| {
                    compare(&rows[a], &rows[b], sort).then(rows[a].id.cmp(&rows[b].id))
                });
            }
        }
        self.ids.clear();
        self.ids
            .extend(self.order.iter().map(|&index| rows[index].id));
        true
    }
}

/// The selected hosts.
#[derive(Debug, Default)]
pub struct Selection {
    /// The selected hosts.
    pub ids: HashSet<HostId>,
    /// The host of the last click without Shift. A Shift-click selects the range from it.
    anchor: Option<HostId>,
    /// The host of the last click or key. The arrow keys move from it.
    cursor: Option<HostId>,
}

/// A key that moves the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    /// Up or down by this number of rows.
    By(isize),
    /// The first row.
    First,
    /// The last row.
    Last,
}

impl Selection {
    /// Changes the selection for a click on `id`. `order` is the current order of the table.
    ///
    /// - A click selects one host.
    /// - A Ctrl-click adds a host or removes it.
    /// - A Shift-click selects the range from the anchor to `id`. With Ctrl, it adds the range.
    pub fn click(&mut self, id: HostId, modifiers: Modifiers, order: &[HostId]) {
        self.cursor = Some(id);
        if modifiers.shift
            && let Some(anchor) = self.anchor
            && let (Some(from), Some(to)) = (
                order.iter().position(|x| *x == anchor),
                order.iter().position(|x| *x == id),
            )
        {
            if !modifiers.command {
                self.ids.clear();
            }
            let (from, to) = (from.min(to), from.max(to));
            self.ids.extend(&order[from..=to]);
            return;
        }
        if modifiers.command {
            if !self.ids.remove(&id) {
                self.ids.insert(id);
            }
        } else {
            self.ids.clear();
            self.ids.insert(id);
        }
        self.anchor = Some(id);
    }

    /// Moves the selection for a key. With `extend`, it selects the range from the anchor,
    /// as a Shift-click does. Returns the index of the new row in `order`.
    pub fn navigate(&mut self, nav: Nav, extend: bool, order: &[HostId]) -> Option<usize> {
        let last = order.len().checked_sub(1)?;
        let current = self
            .cursor
            .or(self.anchor)
            .and_then(|id| order.iter().position(|x| *x == id));
        let index = match (nav, current) {
            (Nav::First, _) => 0,
            (Nav::Last, _) => last,
            (Nav::By(step), Some(at)) => at.saturating_add_signed(step).min(last),
            (Nav::By(step), None) => {
                if step < 0 {
                    last
                } else {
                    0
                }
            }
        };
        let modifiers = if extend {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };
        self.click(order[index], modifiers, order);
        Some(index)
    }

    /// Selects all hosts of `order`.
    pub fn select_all(&mut self, order: &[HostId]) {
        self.ids.clear();
        self.ids.extend(order);
    }

    /// Removes the hosts that are not in `snapshot`.
    pub fn retain_existing(&mut self, snapshot: &Snapshot) {
        if self.ids.is_empty() {
            return;
        }
        let existing: HashSet<HostId> = snapshot.rows.iter().map(|row| row.id).collect();
        self.ids.retain(|id| existing.contains(id));
        if self.anchor.is_some_and(|id| !existing.contains(&id)) {
            self.anchor = None;
        }
        if self.cursor.is_some_and(|id| !existing.contains(&id)) {
            self.cursor = None;
        }
    }

    /// Returns the first selected host in the order of the table. The detail panel shows it.
    pub fn first(&self, order: &[HostId]) -> Option<HostId> {
        if self.ids.is_empty() {
            return None;
        }
        order
            .iter()
            .copied()
            .find(|id| self.ids.contains(id))
            .or_else(|| self.ids.iter().min().copied())
    }
}

/// An action of the context menu. It acts on all selected hosts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowAction {
    /// Pause the hosts.
    Pause,
    /// Resume the hosts.
    Resume,
    /// Set the counters to zero.
    Reset,
    /// Open the edit dialog.
    Edit,
    /// Copy the targets to the clipboard, one for each line.
    CopyTarget,
    /// Copy the addresses to the clipboard, one for each line.
    CopyIp,
    /// Remove the hosts.
    Remove,
}

/// The hosts that an action of the row menu acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuTarget {
    /// The selected hosts. The user right-clicked a selected row.
    Selection,
    /// One host. The user right-clicked a row that is not selected. The selection stays.
    Host(HostId),
}

/// What happened in one frame of the table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableOutput {
    /// The selection changed.
    pub selection_changed: bool,
    /// The user selected an action in the context menu, and the hosts it acts on.
    pub action: Option<(RowAction, MenuTarget)>,
    /// The user changed the visible columns or their order.
    pub columns_changed: bool,
    /// The user changed a column width, or fitted a column.
    pub widths_changed: bool,
}

/// Shows `column`, or hides it. The State column is always visible, because the table must
/// show the state of each host.
pub fn set_visible(columns: &mut Vec<Column>, column: Column, visible: bool) {
    let present = columns.contains(&column);
    if visible && !present {
        columns.push(column);
    } else if !visible && present && column != Column::State {
        columns.retain(|c| *c != column);
    }
}

/// Moves a visible column by `delta` positions. A move past the start or the end stops there.
pub fn move_column(columns: &mut [Column], column: Column, delta: isize) {
    let Some(from) = columns.iter().position(|c| *c == column) else {
        return;
    };
    let to = (from as isize + delta).clamp(0, columns.len() as isize - 1) as usize;
    let item = columns[from];
    if from < to {
        columns.copy_within(from + 1..=to, from);
    } else {
        columns.copy_within(to..from, to + 1);
    }
    columns[to] = item;
}

/// The items of the column menu: the visible columns in their order with buttons to move
/// and hide them, then the hidden columns. Returns true if the columns changed.
fn column_menu_items(ui: &mut Ui, columns: &mut Vec<Column>) -> bool {
    let mut change: Option<(Column, i8)> = None;
    ui.label(egui::RichText::new("Visible columns").strong());
    let count = columns.len();
    for (index, &column) in columns.iter().enumerate() {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(index > 0, egui::Button::new("Up").small())
                .clicked()
            {
                change = Some((column, -1));
            }
            if ui
                .add_enabled(index + 1 < count, egui::Button::new("Down").small())
                .clicked()
            {
                change = Some((column, 1));
            }
            let fixed = column == Column::State;
            let hide = ui
                .add_enabled(!fixed, egui::Button::new("Hide").small())
                .on_disabled_hover_text("The State column is always visible.");
            if hide.clicked() {
                change = Some((column, 0));
            }
            ui.label(column.header());
        });
    }
    let hidden: Vec<Column> = Column::ALL
        .into_iter()
        .filter(|c| !columns.contains(c))
        .collect();
    if !hidden.is_empty() {
        ui.separator();
        ui.label(egui::RichText::new("Hidden columns").strong());
        for column in hidden {
            if ui.button(format!("Show {}", column.header())).clicked() {
                change = Some((column, 2));
            }
        }
    }
    match change {
        Some((column, 0)) => set_visible(columns, column, false),
        Some((column, 2)) => set_visible(columns, column, true),
        Some((column, delta)) => move_column(columns, column, delta.into()),
        None => return false,
    }
    true
}

/// The host table with its view state.
#[derive(Debug)]
pub struct Table {
    /// The sort order.
    pub sort: Sort,
    /// The filter.
    pub filter: Filter,
    /// Keep the order of the rows. The values still update.
    pub freeze: bool,
    /// The visible rows.
    pub view: View,
    /// The selected hosts.
    pub selection: Selection,
    /// The visible columns, in their order.
    pub columns: Vec<Column>,
    /// Row height setting.
    pub density: pingtool_core::model::Density,
    /// The keys of the table work. False while a dialog is open.
    pub keys_enabled: bool,
    /// Fixed top of the sparkline scale in milliseconds. 0 gives each host its own scale.
    pub spark_scale_ms: u32,
    /// Time between two snapshots in milliseconds. The highlight of a state change redraws
    /// at this rate, not faster.
    pub update_ms: u32,
    /// Widths that the user set, by column key. A column without an entry gets its fit.
    pub widths: BTreeMap<String, f32>,
    /// The fitted start widths of `columns`, and the columns and the host count they are for.
    fit: Fit,
    /// A new value gives the table new start widths: the user widths and the fits.
    generation: u64,
    /// States in snapshot order, independent of the current view and sort.
    last_states: Vec<(HostId, State)>,
    /// The hosts that changed their state, and the time of the change.
    changed_at: HashMap<HostId, std::time::Instant>,
    /// The snapshot of `last_states`.
    seq_of_states: u64,
    seq_of_selection_check: u64,
    buf: String,
}

/// The cached start widths of the columns.
#[derive(Debug, Default)]
struct Fit {
    columns: Vec<Column>,
    rows: usize,
    widths: Vec<f32>,
    /// The width of each header, the smallest width when the table is too wide.
    mins: Vec<f32>,
    /// The start widths that the table got last.
    starts: Vec<f32>,
}

impl Table {
    /// Returns a table with the columns of the keys of `ui.columns`.
    pub fn new(column_keys: &[String]) -> Self {
        Self {
            sort: Sort::default(),
            filter: Filter::default(),
            freeze: false,
            view: View::default(),
            selection: Selection::default(),
            columns: columns_from_keys(column_keys),
            density: pingtool_core::model::Density::Normal,
            keys_enabled: true,
            spark_scale_ms: 0,
            update_ms: 250,
            widths: BTreeMap::new(),
            fit: Fit::default(),
            generation: 0,
            last_states: Vec::new(),
            changed_at: HashMap::new(),
            seq_of_states: 0,
            seq_of_selection_check: 0,
            buf: String::with_capacity(64),
        }
    }

    /// Sorts by `column`. A second call for the same column changes the direction.
    pub fn sort_by(&mut self, column: Column) {
        if !column.sortable() {
            return;
        }
        if self.sort.column == column {
            self.sort.ascending = !self.sort.ascending;
        } else {
            self.sort = Sort {
                column,
                ascending: true,
            };
        }
    }

    /// Draws the table.
    ///
    /// `pausing` holds the hosts for which the user sent a pause that the snapshot does not
    /// show yet. The table shows them as `PAUSED` at once.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        snapshot: &Snapshot,
        thresholds: &StateSettings,
        stale: bool,
        pausing: &HashSet<HostId>,
    ) -> TableOutput {
        self.view
            .update(snapshot, self.sort, &self.filter, self.freeze);
        let mut changed = false;
        if snapshot.seq != self.seq_of_selection_check {
            self.seq_of_selection_check = snapshot.seq;
            let before = self.selection.ids.len();
            self.selection.retain_existing(snapshot);
            changed |= before != self.selection.ids.len();
        }

        let (modifiers, select_all) = ui.input(|input| {
            (
                input.modifiers,
                input.modifiers.command && input.key_pressed(egui::Key::A),
            )
        });
        let keys = self.keys_enabled && !ui.ctx().egui_wants_keyboard_input();
        if select_all && keys {
            self.selection.select_all(&self.view.ids);
            changed = true;
        }
        self.track_changes(snapshot, stale);
        let instant = std::time::Instant::now();
        self.changed_at
            .retain(|_, at| instant.duration_since(*at) < semantics::TRANSITION);
        if !self.changed_at.is_empty() {
            // The highlight fades at the update rate, only while it shows.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(self.update_ms.into()));
        }

        let text_height = ui.text_style_height(&egui::TextStyle::Body);
        let row_height = crate::theme::row_height(self.density, text_height);
        let page = ((ui.available_height() / row_height) as isize - 2).max(1);
        let spacing = ui.spacing().item_spacing;
        let mut scroll_to = None;
        if keys {
            let nav = ui.input(|i| {
                [
                    (egui::Key::ArrowDown, Nav::By(1)),
                    (egui::Key::ArrowUp, Nav::By(-1)),
                    (egui::Key::PageDown, Nav::By(page)),
                    (egui::Key::PageUp, Nav::By(-page)),
                    (egui::Key::Home, Nav::First),
                    (egui::Key::End, Nav::Last),
                ]
                .into_iter()
                .find(|(key, _)| i.key_pressed(*key))
                .map(|(_, nav)| nav)
            });
            if let Some(nav) = nav {
                scroll_to = self
                    .selection
                    .navigate(nav, modifiers.shift, &self.view.ids);
                changed |= scroll_to.is_some();
            }
        }
        let dark = ui.visuals().dark_mode;

        self.update_fit(ui, snapshot);
        let starts = self.start_widths(ui.available_width(), ui.spacing().item_spacing.x);
        if starts != self.fit.starts {
            // The window, the columns, the hosts, or a user width changed the start widths.
            if !self.fit.starts.is_empty() {
                self.generation += 1;
            }
            self.fit.starts = starts.clone();
        }
        let mut builder = TableBuilder::new(ui)
            // The widths belong to one set of columns and one generation of start widths.
            // A new set or a new generation gets new widths.
            .id_salt(("hosts", &self.columns, self.generation))
            .striped(true)
            .resizable(true)
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center));
        for (column, &start) in self.columns.iter().zip(&starts) {
            builder = builder.column(match column {
                // The State column never changes its width.
                Column::State => Width::exact(start).resizable(false),
                Column::Reason => Width::remainder().at_least(MIN_WIDTH * 2.0).clip(true),
                _ => Width::initial(start).at_least(MIN_WIDTH).clip(true),
            });
        }
        let mut measured = vec![Rect::NOTHING; self.columns.len()];
        let mut fit_request: Option<Option<Column>> = None;

        let mut clicked_header = None;
        let mut pending_columns: Option<Vec<Column>> = None;
        let mut clicked_row = None;
        let mut action = None;
        let selected_count = self.selection.ids.len();
        let Self {
            columns,
            view,
            selection,
            sort,
            buf,
            changed_at,
            spark_scale_ms,
            ..
        } = self;
        let mut cells = Cells {
            buf,
            layouts: Default::default(),
            thresholds,
            now: SystemTime::now(),
            spark_scale_us: spark_scale_ms.saturating_mul(1000),
        };
        builder
            .header(row_height, |mut header| {
                for (i, &column) in columns.iter().enumerate() {
                    header.col(|ui| {
                        measured[i] = ui.max_rect();
                        let response = header_cell(ui, column, *sort);
                        if response.clicked() {
                            clicked_header = Some(column);
                        }
                        response.context_menu(|ui| {
                            if column != Column::State && column != Column::Reason {
                                if ui.button("Fit column").clicked() {
                                    fit_request = Some(Some(column));
                                    ui.close();
                                }
                                if ui.button("Fit all columns").clicked() {
                                    fit_request = Some(None);
                                    ui.close();
                                }
                                ui.separator();
                            }
                            // The table of this frame keeps its columns. The change applies
                            // in the next frame.
                            let mut changed =
                                pending_columns.clone().unwrap_or_else(|| columns.clone());
                            if column_menu_items(ui, &mut changed) {
                                pending_columns = Some(changed);
                            }
                        });
                    });
                }
            })
            .body(|mut body| {
                let ui = body.ui_mut();
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                let visible = visible_rows(ui, &measured, view.order.len(), row_height, scroll_to);
                for (index, rect) in visible {
                    let row = &snapshot.rows[view.order[index]];
                    let selected = selection.ids.contains(&row.id);
                    // A pause shows at once. The next snapshot shows the state that the
                    // engine applied.
                    let state = if stale {
                        State::Stale
                    } else if pausing.contains(&row.id) {
                        State::Paused
                    } else {
                        row.state
                    };
                    let tint = semantics::row_tint(state, dark).or_else(|| {
                        let at = changed_at.get(&row.id)?;
                        let progress = instant.duration_since(*at).as_secs_f32()
                            / semantics::TRANSITION.as_secs_f32();
                        Some(semantics::transition_tint(state, dark, progress))
                    });
                    let (mut line, response) = row_ui(ui, rect, index, row.id, selected);
                    for (&column, header) in columns.iter().zip(&measured) {
                        let bounds = Rect::from_x_y_ranges(header.x_range(), rect.y_range());
                        let clip = ui.clip_rect().intersect(bounds);
                        if !clip.is_positive() {
                            continue;
                        }
                        line.set_clip_rect(clip);
                        if let Some(tint) = tint {
                            line.painter()
                                .rect_filled(bounds.expand2(0.5 * spacing), 0.0, tint);
                        }
                        cell(&mut line, column, bounds, row, state, &mut cells);
                        if stale {
                            semantics::hatch(line.painter(), bounds, dark);
                        }
                    }
                    if response.clicked() {
                        clicked_row = Some(row.id);
                    }
                    // A right click opens the menu at once. On a selected row, the menu acts on
                    // the selection. On another row, it acts on that host only, and the
                    // selection stays.
                    response.context_menu(|ui| {
                        let target = if selected {
                            MenuTarget::Selection
                        } else {
                            MenuTarget::Host(row.id)
                        };
                        let title = if selected && selected_count > 1 {
                            &format!("{selected_count} selected hosts")
                        } else {
                            row.target.as_ref()
                        };
                        if let Some(chosen) = context_menu(ui, title) {
                            action = Some((chosen, target));
                            ui.close();
                        }
                    });
                }
            });

        if let Some(column) = clicked_header {
            self.sort_by(column);
        }
        if let Some(id) = clicked_row {
            self.selection.click(id, modifiers, &self.view.ids);
            changed = true;
        }
        let mut widths_changed = false;
        // A resize ends when the user releases the pointer. Then the new width is kept.
        if pending_columns.is_none() && !ui.input(|i| i.pointer.any_down()) {
            for (i, &column) in self.columns.iter().enumerate() {
                let width = measured[i].width().round();
                let resizable = column != Column::State && column != Column::Reason;
                if resizable && width > 0.0 && (width - starts[i]).abs() > 0.5 {
                    self.widths.insert(column.key().to_owned(), width);
                    widths_changed = true;
                }
            }
        }
        match fit_request {
            Some(Some(column)) => {
                self.widths.remove(column.key());
                self.generation += 1;
                widths_changed = true;
            }
            Some(None) => {
                self.widths.clear();
                self.generation += 1;
                widths_changed = true;
            }
            None => {}
        }
        let columns_changed = pending_columns.is_some();
        if let Some(columns) = pending_columns {
            self.columns = columns;
        }
        TableOutput {
            selection_changed: changed,
            action,
            columns_changed,
            widths_changed,
        }
    }

    /// Finds the hosts that changed their state since the last snapshot.
    ///
    /// It runs once for each snapshot, not for each frame.
    fn track_changes(&mut self, snapshot: &Snapshot, stale: bool) {
        if stale || snapshot.seq == self.seq_of_states {
            return;
        }
        self.seq_of_states = snapshot.seq;
        let rows = &snapshot.rows;
        if self.last_states.is_empty() {
            self.last_states
                .extend(rows.iter().map(|r| (r.id, r.state)));
            return;
        }
        // Most snapshots have the same hosts. Only changes in membership or
        // order need a lookup by ID. A new host starts with its current state.
        if self.last_states.len() != rows.len()
            || self
                .last_states
                .iter()
                .zip(rows)
                .any(|((id, _), row)| *id != row.id)
        {
            let previous: HashMap<_, _> = self.last_states.drain(..).collect();
            self.last_states.extend(
                rows.iter()
                    .map(|row| (row.id, previous.get(&row.id).copied().unwrap_or(row.state))),
            );
        }
        let at = std::time::Instant::now();
        for ((_, before), row) in self.last_states.iter_mut().zip(rows) {
            if *before != row.state {
                if semantics::highlights(*before, row.state) {
                    self.changed_at.insert(row.id, at);
                }
                *before = row.state;
            }
        }
    }

    /// Measures the start widths again if the columns or the number of hosts changed.
    ///
    /// The values of a snapshot never change the widths, so the columns do not move while
    /// the hosts are pinged. If a column without a user width needs more space for new
    /// hosts, the table gets new start widths.
    fn update_fit(&mut self, ui: &Ui, snapshot: &Snapshot) {
        if self.fit.columns == self.columns && self.fit.rows == snapshot.rows.len() {
            return;
        }
        let (widths, mins) = self
            .columns
            .iter()
            .map(|&column| fit_widths(ui, column, &snapshot.rows))
            .unzip();
        let starts = std::mem::take(&mut self.fit.starts);
        self.fit = Fit {
            columns: self.columns.clone(),
            rows: snapshot.rows.len(),
            widths,
            mins,
            starts,
        };
    }

    /// Returns the start widths of all columns for a table of `available` points.
    ///
    /// If the columns do not fit, the text columns without a user width get smaller, down
    /// to the width of their header. The table has no horizontal scroll bar, and the
    /// Reason column gets the remaining space.
    fn start_widths(&self, available: f32, spacing: f32) -> Vec<f32> {
        let mut starts: Vec<f32> = (0..self.columns.len())
            .map(|i| self.start_width(i))
            .collect();
        let shrinkable = |i: usize| {
            let column = self.columns[i];
            column.max_fit().is_finite() && !self.widths.contains_key(column.key())
        };
        let reason = if self.columns.contains(&Column::Reason) {
            REASON_MIN
        } else {
            0.0
        };
        let used: f32 = self
            .columns
            .iter()
            .zip(&starts)
            .filter(|(c, _)| **c != Column::Reason)
            .map(|(_, w)| w + spacing)
            .sum::<f32>()
            + reason;
        let excess = used - available;
        let room: f32 = (0..starts.len())
            .filter(|&i| shrinkable(i))
            .map(|i| (starts[i] - self.fit.mins[i]).max(0.0))
            .sum();
        if excess > 0.0 && room > 0.0 {
            let share = (excess / room).min(1.0);
            for (i, start) in starts.iter_mut().enumerate() {
                if shrinkable(i) {
                    let room = (*start - self.fit.mins[i]).max(0.0);
                    *start = (*start - room * share).floor();
                }
            }
        }
        starts
    }

    /// Returns the start width of the column at `index`: the width of the user, or the fit.
    fn start_width(&self, index: usize) -> f32 {
        let column = self.columns[index];
        let fit = self.fit.widths[index];
        if column == Column::State || column == Column::Reason {
            return fit;
        }
        self.widths
            .get(column.key())
            .map_or(fit, |w| w.clamp(MIN_WIDTH, 2000.0))
    }

    /// Returns the keys of the visible columns, for `ui.columns`.
    pub fn column_keys(&self) -> Vec<String> {
        self.columns.iter().map(|c| c.key().to_owned()).collect()
    }

    /// Shows the column menu. Returns true if the columns changed.
    pub fn column_menu(&mut self, ui: &mut Ui) -> bool {
        column_menu_items(ui, &mut self.columns)
    }

    /// Returns the selected hosts in the order of the table.
    pub fn selected_in_order(&self) -> Vec<HostId> {
        let mut ids: Vec<HostId> = self
            .view
            .ids
            .iter()
            .copied()
            .filter(|id| self.selection.ids.contains(id))
            .collect();
        // Selected hosts that the filter hides come after the visible ones.
        if ids.len() < self.selection.ids.len() {
            let mut hidden: Vec<HostId> = self
                .selection
                .ids
                .iter()
                .copied()
                .filter(|id| !ids.contains(id))
                .collect();
            hidden.sort();
            ids.extend(hidden);
        }
        ids
    }
}

/// Shows the context menu of a row. `title` names the hosts that the menu acts on: one
/// target, or "3 selected hosts". Returns the selected action.
fn context_menu(ui: &mut Ui, title: &str) -> Option<RowAction> {
    ui.label(egui::RichText::new(title).strong());
    ui.separator();
    let mut chosen = None;
    let mut item = |ui: &mut Ui, text: &str, action| {
        if ui.button(text).clicked() {
            chosen = Some(action);
        }
    };
    item(ui, "Pause", RowAction::Pause);
    item(ui, "Resume", RowAction::Resume);
    item(ui, "Reset counters", RowAction::Reset);
    item(ui, "Edit settings...", RowAction::Edit);
    ui.separator();
    item(ui, "Copy target", RowAction::CopyTarget);
    item(ui, "Copy IP", RowAction::CopyIp);
    ui.separator();
    item(ui, "Remove", RowAction::Remove);
    chosen
}

/// Draws a header cell: the name of the column and a triangle for the sort direction.
fn header_cell(ui: &mut Ui, column: Column, sort: Sort) -> egui::Response {
    let sorted = sort.column == column;
    let palette = crate::theme::palette(ui.visuals().dark_mode);
    let cell = ui.max_rect().expand2(0.5 * ui.spacing().item_spacing);
    ui.painter().rect_filled(cell, 0.0, palette.header);
    ui.painter().hline(
        cell.x_range(),
        cell.bottom() - 0.5,
        egui::Stroke::new(crate::theme::STROKE, palette.border),
    );
    // The header is centered over the column, with the sort triangle after the name.
    let body = egui::TextStyle::Body.resolve(ui.style());
    let triangle_space = if sorted {
        ui.text_style_height(&egui::TextStyle::Body) * 0.45 + 4.0 + ui.spacing().item_spacing.x
    } else {
        0.0
    };
    let used = text_width(ui, column.header(), body) + triangle_space;
    ui.add_space(((ui.available_width() - used) / 2.0).max(0.0));
    let response = ui.add(
        egui::Label::new(egui::RichText::new(column.header()).strong())
            .sense(if column.sortable() {
                Sense::click()
            } else {
                Sense::hover()
            })
            .selectable(false),
    );
    if sorted {
        let size = ui.text_style_height(&egui::TextStyle::Body) * 0.45;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size + 4.0), Sense::hover());
        let c = rect.center();
        let h = size / 2.0;
        let points = if sort.ascending {
            vec![
                Pos2::new(c.x, c.y - h),
                Pos2::new(c.x + h, c.y + h),
                Pos2::new(c.x - h, c.y + h),
            ]
        } else {
            vec![
                Pos2::new(c.x - h, c.y - h),
                Pos2::new(c.x + h, c.y - h),
                Pos2::new(c.x, c.y + h),
            ]
        };
        let color = ui.visuals().text_color();
        ui.painter().add(egui::Shape::convex_polygon(
            points,
            color,
            egui::Stroke::NONE,
        ));
    }
    if column.sortable() {
        response.on_hover_text("Click to sort. Click again to change the direction.")
    } else {
        response
    }
}

/// Reserve the full scroll range and return only the intersecting rows.
/// Each position comes from the same origin, including keyboard navigation.
fn visible_rows(
    ui: &mut Ui,
    headers: &[Rect],
    count: usize,
    height: f32,
    scroll_to: Option<usize>,
) -> impl Iterator<Item = (usize, Rect)> + use<> {
    let start = ui.available_rect_before_wrap().min;
    let right = headers.last().map_or(start.x, Rect::right);
    let spacing = ui.spacing().item_spacing.y;
    let stride = height + spacing;
    let top = move |i: usize| start.y + i as f32 * stride;
    let clip = ui.clip_rect();
    let first = ((clip.top() - start.y) / stride).floor() as usize;
    let end = ((clip.bottom() - start.y) / stride).ceil() as usize;
    let size = Vec2::new(right - start.x, (count as f32 * stride - spacing).max(0.0));
    ui.advance_cursor_after_rect(Rect::from_min_size(start, size));
    if let Some(i) = scroll_to {
        ui.scroll_to_rect(
            Rect::from_x_y_ranges(start.x..=start.x, top(i)..=top(i + 1)),
            None,
        );
    }
    (first..end.min(count)).map(move |i| {
        let y = top(i);
        (i, Rect::from_x_y_ranges(start.x..=right, y..=y + height))
    })
}

/// Share one horizontal Ui for ordinary labels. The row handles clicks in
/// every column, including the empty parts of a cell. Its menu follows the
/// host when live sorting moves the row.
fn row_ui(
    ui: &mut Ui,
    rect: Rect,
    index: usize,
    host: HostId,
    selected: bool,
) -> (Ui, egui::Response) {
    let id = ui.scope_id().with(("host", host));
    let response = ui.interact(rect, id, Sense::click());
    let background = rect.expand2(0.5 * ui.spacing().item_spacing).round_ui();
    if index.is_multiple_of(2) {
        ui.painter()
            .rect_filled(background, 0.0, ui.visuals().faint_bg_color);
    }
    let mut line = ui.new_child(
        UiBuilder::new()
            .scope_id(id.with("cells"))
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    if selected {
        let selection = ui.visuals().selection;
        ui.painter().rect_filled(background, 0.0, selection.bg_fill);
        line.visuals_mut().override_text_color = Some(selection.stroke.color);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(background, 0.0, ui.visuals().widgets.hovered.bg_fill);
    }
    (line, response)
}

/// Adjacent rows often repeat addresses, reasons, counters and rounded RTT.
/// Columns have one width and font per draw. Selection can change the text color
/// from row to row, so include it in the layout key.
struct Cells<'a> {
    buf: &'a mut String,
    layouts: [Option<CellLayout>; Column::ALL.len()],
    thresholds: &'a StateSettings,
    now: SystemTime,
    spark_scale_us: u32,
}

struct CellLayout {
    galley: Arc<egui::Galley>,
    color: Option<egui::Color32>,
    strong: bool,
}

fn value_label(
    ui: &mut Ui,
    bounds: Rect,
    column: Column,
    value: &str,
    emphasis: Option<egui::Color32>,
    muted: bool,
    last: &mut Option<CellLayout>,
) {
    let color = emphasis.or_else(|| {
        if muted {
            Some(crate::theme::palette(ui.visuals().dark_mode).text_muted)
        } else {
            ui.visuals().override_text_color
        }
    });
    let strong = emphasis.is_some();
    let galley = if let Some(old) = last
        && old.color == color
        && old.strong == strong
        && old.galley.text() == value
    {
        old.galley.clone()
    } else {
        let mut text = egui::RichText::new(value);
        if column.monospace() {
            text = text.monospace();
        }
        if let Some(color) = color {
            text = text.color(color);
        }
        if strong {
            text = text.strong();
        }
        let mut job = egui::text::LayoutJob::default();
        if column.numeric() {
            job.halign = Align::RIGHT;
        } else {
            job.wrap = egui::text::TextWrapping::truncate_at_width(bounds.width());
        }
        text.append_to(
            &mut job,
            ui.style(),
            egui::FontSelection::Default,
            ui.text_valign(),
        );
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        *last = Some(CellLayout {
            galley: galley.clone(),
            color,
            strong,
        });
        galley
    };
    let left = if column.numeric() {
        bounds.right() - galley.size().x
    } else {
        bounds.left()
    };
    ui.add_space(left - ui.cursor().left());
    ui.label(galley);
}

/// Draws one cell.
///
/// `state` is the state to show. With an old snapshot it is `STALE`, so that no row shows a
/// state as if it were current.
fn cell(
    ui: &mut Ui,
    column: Column,
    bounds: Rect,
    row: &RowSnapshot,
    state: State,
    cells: &mut Cells<'_>,
) {
    let thresholds = cells.thresholds;
    let buf = &mut *cells.buf;
    buf.clear();
    match column {
        Column::State => {
            let mut cell = ui.new_child(UiBuilder::new().max_rect(bounds));
            semantics::state_cell(&mut cell, state).on_hover_ui(|ui| {
                ui.label(semantics::look(state).meaning);
                let mut text = String::new();
                semantics::thresholds(thresholds, &mut text);
                ui.label(text);
                if let Some(reason) = &row.reason {
                    ui.label(format!("Reason: {reason}"));
                }
            });
            return;
        }
        Column::Spark => {
            sparkline(ui, bounds, row, cells.spark_scale_us);
            return;
        }
        Column::StateSince => {
            let age = cells
                .now
                .duration_since(row.state_since)
                .unwrap_or_default();
            semantics::relative_age(age.as_secs(), buf);
            let mut cell = ui.new_child(
                UiBuilder::new()
                    .max_rect(bounds)
                    .layout(Layout::centered_and_justified(egui::Direction::TopDown)),
            );
            cell.label(buf.as_str()).on_hover_ui(|ui| {
                ui.label(format::rfc3339_local(row.state_since));
            });
            return;
        }
        Column::TargetIp => {
            let (text, addr) = target_ip(row);
            let text = if addr.is_none() && row.addr.is_some() {
                egui::RichText::new(text).monospace()
            } else {
                egui::RichText::new(text)
            };
            let mut cell = ui.new_child(UiBuilder::new().max_rect(bounds));
            let response = cell.add(egui::Label::new(text).truncate());
            if let Some(addr) = addr {
                response.on_hover_ui(|ui| {
                    ui.label(format!("{} - IP {addr}", row.target));
                });
            }
            return;
        }
        Column::Target => buf.push_str(&row.target),
        Column::Label => buf.push_str(row.label.as_deref().unwrap_or(format::MISSING)),
        Column::Name => buf.push_str(row.rev_name.as_deref().unwrap_or(format::MISSING)),
        Column::Reason => buf.push_str(row.reason.as_deref().unwrap_or(format::MISSING)),
        Column::Ip => match row.addr {
            Some(addr) => {
                let _ = write!(buf, "{addr}");
            }
            None => buf.push_str(format::MISSING),
        },
        Column::Rtt => format::probe_rtt_ms(row.last_rtt_us, buf),
        Column::Avg10 => format::probe_rtt_ms(row.avg10_us, buf),
        Column::Min => format::probe_rtt_ms(row.min_us, buf),
        Column::Max => format::probe_rtt_ms(row.max_us, buf),
        Column::Avg => format::probe_rtt_ms(row.avg_us, buf),
        Column::Jitter => format::rtt_ms(row.jitter_us, buf),
        Column::Loss => format::loss_pct(row.loss_pct, buf),
        Column::Sent => {
            let _ = write!(buf, "{}", row.sent);
        }
        Column::Received => {
            let _ = write!(buf, "{}", row.received);
        }
        Column::Lost => {
            let _ = write!(buf, "{}", row.lost);
        }
        Column::Late => {
            let _ = write!(buf, "{}", row.late);
        }
        Column::Interval => {
            let _ = write!(buf, "{}", row.config.interval_ms);
        }
        Column::Timeout => {
            let _ = write!(buf, "{}", row.config.timeout_ms);
        }
        Column::Size => {
            let _ = write!(buf, "{}", row.config.payload_len);
        }
        Column::Ttl => {
            let _ = write!(buf, "{}", row.config.ttl);
        }
        Column::Df => buf.push_str(if row.config.dont_fragment {
            "on"
        } else {
            "off"
        }),
        Column::ReplyTtl => match row.reply_ttl {
            Some(ttl) => {
                let _ = write!(buf, "{ttl}");
            }
            None => buf.push_str(format::MISSING),
        },
    }
    value_label(
        ui,
        bounds,
        column,
        buf,
        emphasis(column, row, state, thresholds, ui.visuals().dark_mode),
        is_zero(column, row),
        &mut cells.layouts[column as usize],
    );
}

/// Returns the color of a value that caused the state of the row, or `None`.
///
/// A `DOWN` row shows its loss in the `DOWN` color. A `DEGRADED` row shows the value at or
/// above its threshold in the `DEGRADED` color: the loss, the Avg 10, or both.
fn emphasis(
    column: Column,
    row: &RowSnapshot,
    state: State,
    thresholds: &StateSettings,
    dark: bool,
) -> Option<egui::Color32> {
    match (state, column) {
        (State::Down, Column::Loss | Column::Lost) => Some(semantics::color(State::Down, dark)),
        (State::Degraded, Column::Loss)
            if row.loss_pct.is_some_and(|l| l >= thresholds.loss_warn_pct) =>
        {
            Some(semantics::color(State::Degraded, dark))
        }
        (State::Degraded, Column::Avg10)
            if thresholds.rtt_warn_ms > 0.0
                && row
                    .avg10_us
                    .is_some_and(|us| us as f32 / 1000.0 >= thresholds.rtt_warn_ms) =>
        {
            Some(semantics::color(State::Degraded, dark))
        }
        _ => None,
    }
}

/// Reports whether a loss or a lost counter is zero. A zero is muted, so that the values
/// that are not zero stand out.
fn is_zero(column: Column, row: &RowSnapshot) -> bool {
    match column {
        Column::Loss => row.loss_pct == Some(0.0),
        Column::Lost => row.lost == 0,
        Column::Late => row.late == 0,
        _ => false,
    }
}

/// Returns the top of the sparkline scale for a largest RTT of `max_us` microseconds: the
/// next value of the series 1, 2, 5, 10, 20, 50, ... at or above it, at least 0.1 ms.
///
/// The scale changes only when the largest RTT crosses a step, not for each new probe.
pub fn spark_scale(max_us: u32) -> u32 {
    let mut step: u32 = 100;
    loop {
        for factor in [1, 2, 5] {
            let top = step.saturating_mul(factor);
            if top >= max_us || top == u32::MAX {
                return top;
            }
        }
        step = step.saturating_mul(10);
    }
}

/// Draws the last 30 results as vertical bars, the newest at the right.
///
/// - A reply is a muted bar. Its height is the RTT on the scale of [`spark_scale`], or on
///   `fixed_us` if it is not 0.
/// - A lost probe is a bar of full height in the `DOWN` color.
/// - Positions without a result are empty above a faint base line.
///
/// The tooltip shows the probe under the pointer and the scale.
fn sparkline(ui: &mut Ui, mut rect: Rect, row: &RowSnapshot, fixed_us: u32) {
    rect.set_width(rect.width().max(SPARK_LEN as f32));
    let response = ui.allocate_rect(rect, Sense::hover());
    let dark = ui.visuals().dark_mode;
    let palette = crate::theme::palette(dark);
    let rect = rect.shrink2(Vec2::new(2.0, 3.0));
    let painter = ui.painter();
    painter.hline(
        rect.x_range(),
        rect.bottom(),
        egui::Stroke::new(crate::theme::STROKE, palette.border),
    );
    let count = usize::from(row.spark_len);
    if count == 0 {
        return;
    }
    let lost_color = semantics::color(State::Down, dark);
    let top = if fixed_us > 0 {
        fixed_us
    } else {
        spark_scale(row.spark.iter().flatten().max().copied().unwrap_or(0))
    };
    let step = rect.width() / SPARK_LEN as f32;
    let bar = (step - 1.0).max(1.0);
    // Submit the bars in one paint-list access, keeping each bar's geometry.
    let samples = row.spark.iter().enumerate().skip(SPARK_LEN - count);
    painter.extend(samples.map(|(i, value)| {
        let left = rect.left() + i as f32 * step;
        let (height, color) = match value {
            // At least 2 points, so a small RTT is still visible. A larger RTT than a fixed
            // scale is cut at the top.
            Some(rtt) => (
                (*rtt as f32 / top as f32 * rect.height()).clamp(2.0, rect.height()),
                palette.spark,
            ),
            None => (rect.height(), lost_color),
        };
        let bar_rect = Rect::from_min_max(
            Pos2::new(left, rect.bottom() - height),
            Pos2::new(left + bar, rect.bottom()),
        );
        egui::Shape::rect_filled(bar_rect, 0.0, color)
    }));
    response.on_hover_ui_at_pointer(|ui| {
        let pointer = ui.ctx().pointer_latest_pos().unwrap_or_default();
        let index = ((pointer.x - rect.left()) / step).floor();
        let mut text = String::new();
        if index >= 0.0 && (index as usize) < SPARK_LEN && index as usize >= SPARK_LEN - count {
            let index = index as usize;
            let age = SPARK_LEN - 1 - index;
            let _ = write!(text, "Probe {} of {count}", count - age);
            if age == 0 {
                text.push_str(" (newest)");
            }
            text.push_str(": ");
            match row.spark[index] {
                Some(rtt) => {
                    format::probe_rtt_ms(Some(rtt), &mut text);
                    text.push_str(" ms");
                }
                None => text.push_str("lost"),
            }
            text.push('\n');
        }
        text.push_str("Scale 0 to ");
        format::rtt_ms(Some(top), &mut text);
        text.push_str(if fixed_us > 0 {
            " ms, the same for all hosts"
        } else {
            " ms for this host"
        });
        ui.label(text);
    });
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, UNIX_EPOCH};

    use pingtool_core::snapshot::{Diag, HostConfigView};
    use pingtool_core::{Family, State};

    use super::*;

    fn row(id: u64, target: &str) -> RowSnapshot {
        RowSnapshot {
            id: HostId(id),
            target: target.into(),
            label: None,
            addr: target.parse().ok(),
            rev_name: None,
            state: State::Up,
            state_since: UNIX_EPOCH,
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

    fn snapshot(seq: u64, rows: Vec<RowSnapshot>) -> Snapshot {
        Snapshot {
            seq,
            taken_at: UNIX_EPOCH,
            rows,
            detail: None,
            counts: [0; State::COUNT],
            diag: Diag::default(),
            events: Arc::new(Vec::new()),
        }
    }

    fn targets(view: &View, snapshot: &Snapshot) -> Vec<String> {
        view.order
            .iter()
            .map(|&i| snapshot.rows[i].target.to_string())
            .collect()
    }

    fn sorted(rows: Vec<RowSnapshot>, column: Column, ascending: bool) -> Vec<String> {
        let snap = snapshot(1, rows);
        let mut view = View::default();
        view.update(&snap, Sort { column, ascending }, &Filter::default(), false);
        targets(&view, &snap)
    }

    #[test]
    fn natural_order() {
        let mut names = vec![
            "sw10", "SW2", "sw1", "fw01", "fw1b", "sw02", "a", "", "sw2a",
        ];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            [
                "", "a", "fw01", "fw1b", "sw1", "SW2", "sw02", "sw2a", "sw10"
            ]
        );
        assert_eq!(
            natural_cmp("x99999999999999999999999", "x100000000000000000000000"),
            Ordering::Less
        );
    }

    #[test]
    fn target_sort_is_natural_and_stable() {
        let rows = vec![row(3, "sw10"), row(1, "sw2"), row(2, "SW2"), row(4, "sw1")];
        assert_eq!(
            sorted(rows.clone(), Column::Target, true),
            ["sw1", "sw2", "SW2", "sw10"]
        );
        // Equal rows keep the order of the HostId in both directions.
        assert_eq!(
            sorted(rows, Column::Target, false),
            ["sw10", "sw2", "SW2", "sw1"]
        );
    }

    #[test]
    fn ip_sort_is_numeric_with_ipv4_first_and_missing_last() {
        let rows = vec![
            row(1, "192.0.2.10"),
            row(2, "fw01.cyberdyne.example"),
            row(3, "2001:db8::1"),
            row(4, "192.0.2.9"),
            row(5, "10.0.0.1"),
        ];
        assert_eq!(
            sorted(rows.clone(), Column::Ip, true),
            [
                "10.0.0.1",
                "192.0.2.9",
                "192.0.2.10",
                "2001:db8::1",
                "fw01.cyberdyne.example"
            ]
        );
        assert_eq!(
            sorted(rows, Column::Ip, false),
            [
                "2001:db8::1",
                "192.0.2.10",
                "192.0.2.9",
                "10.0.0.1",
                "fw01.cyberdyne.example"
            ]
        );
    }

    #[test]
    fn number_sort_has_missing_values_last_in_both_directions() {
        let mut rows = vec![row(1, "a"), row(2, "b"), row(3, "c"), row(4, "d")];
        rows[0].last_rtt_us = Some(900);
        rows[2].last_rtt_us = Some(100);
        rows[3].last_rtt_us = Some(0);
        assert_eq!(
            sorted(rows.clone(), Column::Rtt, true),
            ["d", "c", "a", "b"]
        );
        assert_eq!(sorted(rows, Column::Rtt, false), ["a", "c", "d", "b"]);
    }

    #[test]
    fn rtt_keys_match_the_comparator_with_ties_filters_and_large_ids() {
        let mut rows: Vec<_> = (0..2000)
            .map(|i| {
                let mut r = row(u64::MAX - 6000 + i * 3, "host");
                r.last_rtt_us = match i % 7 {
                    0 => None,
                    1 => Some(0),
                    2 => Some(u32::MAX - 1),
                    _ => Some((i % 13) as u32),
                };
                r
            })
            .collect();
        let mut keys = Vec::new();
        for ascending in [true, false] {
            let sort = Sort {
                column: Column::Rtt,
                ascending,
            };
            for step in [1, 3] {
                let mut order: Vec<_> = (0..rows.len()).step_by(step).collect();
                let mut expected = order.clone();
                expected.sort_by(|&a, &b| {
                    compare(&rows[a], &rows[b], sort).then(rows[a].id.cmp(&rows[b].id))
                });
                assert!(sort_rtt(&mut order, &rows, ascending, &mut keys));
                assert_eq!(order, expected);
            }
        }
        // A failed fast path must leave the entire input order intact.
        rows.swap(3, 5);
        let mut order = [0, 3, 5, 6];
        assert!(!sort_rtt(&mut order, &rows, true, &mut keys));
        assert_eq!(order, [0, 3, 5, 6]);
    }

    #[test]
    fn rtt_fallback_keeps_the_maximum_value_distinct_from_missing() {
        let mut rows = vec![row(2, "b"), row(1, "a"), row(3, "c"), row(4, "d")];
        rows[0].last_rtt_us = Some(0);
        rows[1].last_rtt_us = Some(0);
        rows[2].last_rtt_us = Some(u32::MAX);
        for ordered in [false, true] {
            if ordered {
                rows.swap(0, 1);
            }
            assert_eq!(
                sorted(rows.clone(), Column::Rtt, true),
                ["a", "b", "c", "d"]
            );
            assert_eq!(
                sorted(rows.clone(), Column::Rtt, false),
                ["c", "a", "b", "d"]
            );
        }
    }

    #[test]
    fn state_sort_uses_the_severity() {
        let states = [
            State::Up,
            State::Paused,
            State::Down,
            State::Pending,
            State::Stale,
            State::Degraded,
            State::Unresolved,
        ];
        let rows: Vec<_> = states
            .iter()
            .enumerate()
            .map(|(i, state)| {
                let mut r = row(i as u64, state.as_str());
                r.state = *state;
                r
            })
            .collect();
        assert_eq!(
            sorted(rows, Column::State, true),
            [
                "DOWN",
                "STALE",
                "UNRESOLVED",
                "DEGRADED",
                "PENDING",
                "UP",
                "PAUSED"
            ]
        );
    }

    #[test]
    fn loss_and_label_sort() {
        let mut rows = vec![row(1, "a"), row(2, "b"), row(3, "c")];
        rows[0].loss_pct = Some(6.0);
        rows[1].loss_pct = Some(0.0);
        rows[0].label = Some("core".into());
        rows[2].label = Some("Access".into());
        assert_eq!(sorted(rows.clone(), Column::Loss, false), ["a", "b", "c"]);
        assert_eq!(sorted(rows, Column::Label, true), ["c", "a", "b"]);
    }

    #[test]
    fn filter_matches_target_label_ip_and_name_without_case() {
        let mut rows = vec![
            row(1, "FW01.cyberdyne.example"),
            row(2, "192.0.2.77"),
            row(3, "sw01"),
            row(4, "sw02"),
        ];
        rows[2].label = Some("Core Switch".into());
        rows[3].rev_name = Some("access-SW02.cyberdyne.example".into());
        rows[0].addr = Some("198.51.100.1".parse().unwrap());
        let snap = snapshot(1, rows);
        let mut view = View::default();
        let cases = [
            ("fw01", vec!["FW01.cyberdyne.example"]),
            ("2.77", vec!["192.0.2.77"]),
            ("198.51", vec!["FW01.cyberdyne.example"]),
            ("CORE", vec!["sw01"]),
            ("access-sw", vec!["sw02"]),
            ("  sw0  ", vec!["sw01", "sw02"]),
            ("nothing", vec![]),
            (
                "",
                vec!["192.0.2.77", "FW01.cyberdyne.example", "sw01", "sw02"],
            ),
        ];
        for (text, expected) in cases {
            let filter = Filter {
                text: text.into(),
                state: None,
            };
            view.update(
                &snap,
                Sort {
                    column: Column::Target,
                    ascending: true,
                },
                &filter,
                false,
            );
            assert_eq!(targets(&view, &snap), expected, "{text:?}");
        }
    }

    #[test]
    fn state_filter_combines_with_the_text_filter() {
        let mut rows = vec![row(1, "sw01"), row(2, "sw02"), row(3, "fw01")];
        rows[0].state = State::Down;
        rows[2].state = State::Down;
        let snap = snapshot(1, rows);
        let mut view = View::default();
        let filter = Filter {
            text: "sw".into(),
            state: Some(State::Down),
        };
        view.update(&snap, Sort::default(), &filter, false);
        assert_eq!(targets(&view, &snap), ["sw01"]);
    }

    #[test]
    fn view_is_built_only_when_an_input_changes() {
        let snap = snapshot(1, vec![row(1, "a")]);
        let mut view = View::default();
        assert!(view.update(&snap, Sort::default(), &Filter::default(), false));
        assert!(!view.update(&snap, Sort::default(), &Filter::default(), false));
        let next = snapshot(2, vec![row(1, "a")]);
        assert!(view.update(&next, Sort::default(), &Filter::default(), false));
        let sort = Sort {
            column: Column::Rtt,
            ascending: true,
        };
        assert!(view.update(&next, sort, &Filter::default(), false));
        let filter = Filter {
            text: "a".into(),
            state: None,
        };
        assert!(view.update(&next, sort, &filter, false));
    }

    #[test]
    fn freeze_keeps_the_order_and_adds_new_rows_at_the_end() {
        let sort = Sort {
            column: Column::Rtt,
            ascending: true,
        };
        let mut rows = vec![row(1, "a"), row(2, "b"), row(3, "c")];
        rows[0].last_rtt_us = Some(300);
        rows[1].last_rtt_us = Some(100);
        rows[2].last_rtt_us = Some(200);
        let mut view = View::default();
        let first = snapshot(1, rows.clone());
        view.update(&first, sort, &Filter::default(), false);
        assert_eq!(targets(&view, &first), ["b", "c", "a"]);
        view.update(&first, sort, &Filter::default(), true);

        // The RTTs change and a host is added. The order stays. The values update.
        rows[0].last_rtt_us = Some(1);
        rows.remove(2);
        rows.push(row(4, "d"));
        let second = snapshot(2, rows);
        view.update(&second, sort, &Filter::default(), true);
        assert_eq!(targets(&view, &second), ["b", "a", "d"]);
        assert_eq!(second.rows[view.order[1]].last_rtt_us, Some(1));

        view.update(&second, sort, &Filter::default(), false);
        assert_eq!(targets(&view, &second), ["a", "b", "d"]);
    }

    fn ids(values: &[u64]) -> HashSet<HostId> {
        values.iter().map(|v| HostId(*v)).collect()
    }

    const NONE: Modifiers = Modifiers::NONE;
    const CTRL: Modifiers = Modifiers::COMMAND;
    const SHIFT: Modifiers = Modifiers::SHIFT;

    #[test]
    fn click_ctrl_click_and_shift_click() {
        let order: Vec<HostId> = [5, 3, 9, 1, 7].map(HostId).to_vec();
        let mut s = Selection::default();
        s.click(HostId(3), NONE, &order);
        assert_eq!(s.ids, ids(&[3]));
        s.click(HostId(7), CTRL, &order);
        assert_eq!(s.ids, ids(&[3, 7]));
        s.click(HostId(3), CTRL, &order);
        assert_eq!(s.ids, ids(&[7]));

        // The anchor is 3, the last click without Shift. The range is in the order of the view.
        s.click(HostId(1), SHIFT, &order);
        assert_eq!(s.ids, ids(&[3, 9, 1]));
        s.click(HostId(5), SHIFT, &order);
        assert_eq!(s.ids, ids(&[5, 3]));
        s.click(HostId(7), SHIFT | CTRL, &order);
        assert_eq!(s.ids, ids(&[5, 3, 9, 1, 7]));
        s.click(HostId(9), NONE, &order);
        assert_eq!(s.ids, ids(&[9]));
    }

    #[test]
    fn shift_click_without_an_anchor_selects_one_host() {
        let order: Vec<HostId> = [1, 2, 3].map(HostId).to_vec();
        let mut s = Selection::default();
        s.click(HostId(2), SHIFT, &order);
        assert_eq!(s.ids, ids(&[2]));
    }

    #[test]
    fn selection_survives_a_sort_and_follows_the_ids() {
        let mut rows = vec![row(1, "a"), row(2, "b"), row(3, "c")];
        rows[0].last_rtt_us = Some(3);
        rows[1].last_rtt_us = Some(2);
        rows[2].last_rtt_us = Some(1);
        let snap = snapshot(1, rows);
        let mut view = View::default();
        view.update(&snap, Sort::default(), &Filter::default(), false);
        let mut s = Selection::default();
        s.click(HostId(1), NONE, &view.ids);
        s.click(HostId(2), SHIFT, &view.ids);
        assert_eq!(s.ids, ids(&[1, 2]));
        view.update(
            &snap,
            Sort {
                column: Column::Rtt,
                ascending: true,
            },
            &Filter::default(),
            false,
        );
        assert_eq!(s.ids, ids(&[1, 2]));
        assert_eq!(s.first(&view.ids), Some(HostId(2)));
    }

    #[test]
    fn select_all_and_removed_hosts() {
        let order: Vec<HostId> = [1, 2, 3].map(HostId).to_vec();
        let mut s = Selection::default();
        s.select_all(&order);
        assert_eq!(s.ids, ids(&[1, 2, 3]));
        s.retain_existing(&snapshot(2, vec![row(2, "b")]));
        assert_eq!(s.ids, ids(&[2]));
        assert_eq!(Selection::default().first(&order), None);
    }

    #[test]
    fn column_keys() {
        for column in Column::ALL {
            assert_eq!(Column::from_key(column.key()), Some(column));
        }
        let defaults: Vec<String> = DEFAULT_COLUMNS.iter().map(|k| (*k).to_owned()).collect();
        let columns = columns_from_keys(&defaults);
        assert_eq!(columns.len(), DEFAULT_COLUMNS.len());
        assert_eq!(columns[0], Column::State);
        let keys = ["rtt", "unknown", "rtt", "state"].map(String::from);
        assert_eq!(columns_from_keys(&keys), [Column::Rtt, Column::State]);
        assert_eq!(columns_from_keys(&[]).len(), DEFAULT_COLUMNS.len());
    }

    #[test]
    fn headers_with_a_unit() {
        assert_eq!(Column::Rtt.header(), "RTT (ms)");
        assert_eq!(Column::Loss.header(), "Loss (%)");
        assert!(!Column::Spark.sortable());
    }

    #[test]
    fn sort_by_the_same_column_changes_the_direction() {
        let mut table = Table::new(&[]);
        assert_eq!(table.sort, Sort::default());
        table.sort_by(Column::State);
        assert!(!table.sort.ascending);
        table.sort_by(Column::Rtt);
        assert_eq!(
            table.sort,
            Sort {
                column: Column::Rtt,
                ascending: true
            }
        );
        table.sort_by(Column::Spark);
        assert_eq!(table.sort.column, Column::Rtt);
    }

    #[test]
    fn adjacent_numbers_reuse_only_matching_text_and_style() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut last = None;
            let mut draw = |value, color, muted| {
                value_label(
                    ui,
                    ui.max_rect(),
                    Column::Sent,
                    value,
                    color,
                    muted,
                    &mut last,
                );
                last.as_ref().unwrap().galley.clone()
            };
            let first = draw("0", None, false);
            assert!(Arc::ptr_eq(&first, &draw("0", None, false)));
            let muted = draw("0", None, true);
            assert_ne!(
                first.job.sections[0].format.color,
                muted.job.sections[0].format.color
            );
            let alert = draw("0", Some(egui::Color32::RED), true);
            assert_eq!(alert.job.sections[0].format.color, egui::Color32::RED);
            assert_eq!(draw("1", Some(egui::Color32::RED), true).text(), "1");
        });
        output.textures_delta.clear();
    }

    #[test]
    fn adjacent_cells_do_not_carry_selection_colors_to_the_next_row() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let selected = Some(ui.visuals().selection.stroke.color);
            for column in [Column::Sent, Column::Ip, Column::Label] {
                let mut last = None;
                for color in [selected, None, selected] {
                    ui.visuals_mut().override_text_color = color;
                    value_label(ui, ui.max_rect(), column, "42", None, false, &mut last);
                    let galley = &last.as_ref().unwrap().galley;
                    assert_eq!(
                        galley.job.sections[0].format.color,
                        color.unwrap_or(egui::Color32::PLACEHOLDER)
                    );
                }
            }
        });
        output.textures_delta.clear();
    }

    #[test]
    fn repeated_long_labels_keep_the_full_text_for_the_tooltip() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.set_width(MIN_WIDTH);
            let mut last = None;
            let value = "a long name for a narrow column";
            for _ in 0..2 {
                value_label(
                    ui,
                    ui.max_rect(),
                    Column::Label,
                    value,
                    None,
                    false,
                    &mut last,
                );
                let galley = &last.as_ref().unwrap().galley;
                assert!(galley.elided);
                assert_eq!(galley.text(), value);
                assert_eq!(galley.rows.len(), 1);
            }
        });
        output.textures_delta.clear();
    }

    #[test]
    fn numeric_labels_keep_their_painted_position_in_narrow_and_wide_cells() {
        let ctx = egui::Context::default();
        for width in [MIN_WIDTH, 96.0] {
            for value in ["0", "12.34", "1000000000"] {
                let paint = |nested: bool| {
                    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                        let rect =
                            Rect::from_min_size(Pos2::new(30.0, 40.0), Vec2::new(width, 24.0));
                        let mut cell = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(rect)
                                .layout(Layout::left_to_right(Align::Center)),
                        );
                        let color = egui::Color32::RED;
                        if nested {
                            cell.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    egui::RichText::new(value).monospace().color(color).strong(),
                                );
                            });
                        } else {
                            value_label(
                                &mut cell,
                                rect,
                                Column::Sent,
                                value,
                                Some(color),
                                false,
                                &mut None,
                            );
                        }
                    });
                    output.textures_delta.clear();
                    output
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.text() == value => {
                                Some(t.visual_bounding_rect())
                            }
                            _ => None,
                        })
                        .expect("numeric label")
                };
                assert_eq!(paint(false), paint(true), "{value} at width {width}");
            }
        }
    }

    #[test]
    fn table_draws_2000_rows_without_a_window() {
        let rows: Vec<_> = (0..2000u64)
            .map(|i| {
                let mut r = row(i, &format!("127.0.{}.{}", i / 250, i % 250 + 1));
                r.last_rtt_us = Some((i * 7 % 1000) as u32);
                r.spark_len = 30;
                r.spark = [Some(100); SPARK_LEN];
                r.spark[3] = None;
                r.state_since = SystemTime::now() - Duration::from_secs(i);
                r
            })
            .collect();
        let snap = snapshot(1, rows);
        let mut table = Table::new(&[]);
        table.sort = Sort {
            column: Column::Rtt,
            ascending: true,
        };
        let ctx = egui::Context::default();
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    table.show(ui, &snap, &StateSettings::default(), false, &HashSet::new());
                });
            });
            output.textures_delta.clear();
        }
        assert_eq!(table.view.order.len(), 2000);
        assert_eq!(snap.rows[table.view.order[0]].last_rtt_us, Some(0));
    }

    #[test]
    fn fit_matches_measuring_every_address_and_numbered_target() {
        let ipv4: Vec<_> = (1..=2000)
            .map(|i| row(i, &format!("127.0.{}.{}", i / 256, i % 256)))
            .chain((100..=255).map(|i| row(i + 2000, &format!("{i}.{i}.{i}.{i}"))))
            .collect();
        let ipv6: Vec<_> = (1..=2000)
            .map(|i| row(i, &format!("2001:db8:0:cafe:abcd:9876:a:{i:x}")))
            .collect();
        let names: Vec<_> = (1..=2000)
            .map(|i| row(i, &format!("sw-{i:04}.example.test")))
            .collect();
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, pingtool_core::model::ThemeMode::Light);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            for col in [Column::Target, Column::TargetIp, Column::Ip] {
                let font = if col == Column::Ip {
                    egui::TextStyle::Monospace
                } else {
                    egui::TextStyle::Body
                }
                .resolve(ui.style());
                for hosts in [&ipv4[..2000], &ipv4[..], &ipv6[..], &names[..]] {
                    let expected = hosts
                        .iter()
                        .filter(|r| col != Column::Ip || r.addr.is_some())
                        .map(|r| {
                            let text = text_width(ui, r.target.as_ref(), font.clone());
                            (text.min(col.max_fit()) + CELL_PAD).ceil()
                        })
                        .fold(fit_widths(ui, col, &[]).0, f32::max);
                    let (start, min) = fit_widths(ui, col, hosts);
                    assert_eq!(start, expected, "{col:?}");
                    assert_eq!(min, fit_widths(ui, col, &[]).1);
                }
            }
        });
        output.textures_delta.clear();
    }

    #[test]
    fn monitoring_keeps_the_headers_fixed_and_the_state_labels_visible() {
        use pingtool_core::model::ThemeMode;

        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx, mode);
            let mut table = Table::new(&[]);
            table.sort_by(Column::Rtt);
            let mut snap = snapshot(1, (0..2000).map(|i| row(i, &format!("host-{i}"))).collect());
            let mut baseline = None;
            for frame in 0..8 {
                snap.seq += 1;
                // Change the sort order and the values, but keep the same hosts.
                let count = snap.rows.len();
                for (i, r) in snap.rows.iter_mut().enumerate() {
                    let rank = (i + frame * 97) % count;
                    r.state = State::ALL[rank % State::COUNT];
                    r.sent = 10u64.pow(frame as u32);
                    r.last_rtt_us = Some((rank * (frame + 1) * 1000) as u32);
                }
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0))),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let result = table.show(
                            ui,
                            &snap,
                            &StateSettings::default(),
                            false,
                            &HashSet::new(),
                        );
                        assert!(!result.widths_changed);
                    });
                });
                output.textures_delta.clear();
                assert_eq!(table.view.order.len(), 2000);
                assert_eq!(snap.rows[table.view.order[0]].last_rtt_us, Some(0));
                if frame < 2 {
                    continue; // Let egui finish its initial layout.
                }
                // Check the actual painted positions, not just the cached widths.
                let mut headers = Vec::new();
                let mut labels = HashSet::new();
                for shape in &output.shapes {
                    let egui::Shape::Text(text) = &shape.shape else {
                        continue;
                    };
                    let label = text.galley.text();
                    if table.columns.iter().any(|c| c.header() == label) {
                        headers.push((label.to_owned(), text.pos.x));
                    }
                    // The first seven rows contain every state. The last row
                    // can be partly outside the viewport.
                    if semantics::REGISTRY.iter().any(|look| look.label == label)
                        && labels.insert(label)
                    {
                        assert!(!text.galley.elided, "{label}");
                        assert!(
                            shape.clip_rect.contains_rect(text.visual_bounding_rect()),
                            "{label} {:?} not in {:?}",
                            text.visual_bounding_rect(),
                            shape.clip_rect
                        );
                    }
                }
                assert_eq!(headers.len(), table.columns.len());
                assert_eq!(labels.len(), State::COUNT);
                assert_eq!(&headers, baseline.get_or_insert_with(|| headers.clone()));
            }
        }
    }

    /// Draws `frames` frames of `snap` and returns the outputs.
    fn draw(table: &mut Table, snap: &Snapshot, frames: usize) -> Vec<TableOutput> {
        let ctx = egui::Context::default();
        (0..frames)
            .map(|_| {
                let mut result = None;
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        result = Some(table.show(
                            ui,
                            snap,
                            &StateSettings::default(),
                            false,
                            &HashSet::new(),
                        ));
                    });
                });
                output.textures_delta.clear();
                result.unwrap()
            })
            .collect()
    }

    #[test]
    fn new_values_do_not_change_the_column_widths() {
        let rows: Vec<_> = (1..=20u64)
            .map(|i| row(i, &format!("10.0.0.{i}")))
            .collect();
        let mut table = Table::new(&[]);
        table.widths.insert("target".into(), 150.0);
        let first = draw(&mut table, &snapshot(1, rows.clone()), 3);
        let (generation, fit) = (table.generation, table.fit.widths.clone());
        let mut changed = rows;
        for (i, r) in changed.iter_mut().enumerate() {
            r.last_rtt_us = Some(1_234_567 * (i as u32 + 1));
            r.sent = 999_999;
            r.reason = Some("Destination Host Unreachable from 192.0.2.1".into());
        }
        let second = draw(&mut table, &snapshot(2, changed), 3);
        assert_eq!(table.generation, generation);
        assert_eq!(table.fit.widths, fit);
        // The measured widths are the start widths, so no frame reports a change.
        assert!(first.iter().chain(&second).all(|o| !o.widths_changed));
        assert_eq!(table.widths.get("target"), Some(&150.0));
    }

    #[test]
    fn a_longer_new_host_widens_a_fitted_column_only() {
        let mut table = Table::new(&[]);
        draw(&mut table, &snapshot(1, vec![row(1, "10.0.0.1")]), 1);
        let generation = table.generation;
        let target = table.fit.starts[1];
        let long = row(2, "a-much-longer-host-name.example.net");
        draw(
            &mut table,
            &snapshot(2, vec![row(1, "10.0.0.1"), long.clone()]),
            1,
        );
        assert!(table.fit.starts[1] > target);
        assert_eq!(table.generation, generation + 1);

        // With a user width, the column keeps it and the table keeps its widths.
        let mut table = Table::new(&[]);
        table.widths.insert("target".into(), 120.0);
        draw(&mut table, &snapshot(1, vec![row(1, "10.0.0.1")]), 1);
        let generation = table.generation;
        draw(&mut table, &snapshot(2, vec![row(1, "10.0.0.1"), long]), 1);
        assert_eq!(table.generation, generation);
        assert_eq!(table.start_width(1), 120.0);
    }

    #[test]
    fn the_state_column_fits_the_longest_label_and_long_text_is_capped() {
        let mut table = Table::new(&[]);
        let long = "x".repeat(200);
        draw(&mut table, &snapshot(1, vec![row(1, &long)]), 1);
        let state = table.fit.widths[0];
        assert!(state > MIN_WIDTH && state < 140.0, "{state}");
        assert_eq!(table.fit.widths[1], Column::Target.max_fit() + CELL_PAD);
    }

    #[test]
    fn text_columns_get_smaller_in_a_narrow_window_down_to_the_header() {
        let long = row(1, "2001:db8:aaaa:bbbb:cccc:dddd:eeee:1");
        let mut table = Table::new(&[]);
        draw(&mut table, &snapshot(1, vec![long]), 1);
        let wide = table.start_widths(10_000.0, 6.0);
        let narrow = table.start_widths(700.0, 6.0);
        let target = 1;
        let ip = 2;
        assert!(narrow[target] < wide[target]);
        assert!(narrow[ip] < wide[ip]);
        assert!(narrow[target] >= table.fit.mins[target] - 1.0);
        // Columns with values of a known size keep their width.
        assert_eq!(narrow[3], wide[3]);
        // A user width is never changed.
        table.widths.insert("ip".into(), 250.0);
        assert_eq!(table.start_widths(700.0, 6.0)[ip], 250.0);
    }

    #[test]
    fn keys_move_and_extend_the_selection_in_view_order() {
        let order = [5, 3, 8, 1].map(HostId).to_vec();
        let mut sel = Selection::default();
        assert_eq!(sel.navigate(Nav::By(1), false, &order), Some(0));
        assert_eq!(sel.navigate(Nav::By(1), false, &order), Some(1));
        assert_eq!(sel.ids, HashSet::from([HostId(3)]));
        assert_eq!(sel.navigate(Nav::By(1), true, &order), Some(2));
        assert_eq!(sel.navigate(Nav::By(1), true, &order), Some(3));
        assert_eq!(sel.ids, [3, 8, 1].map(HostId).into_iter().collect());
        assert_eq!(sel.navigate(Nav::By(10), false, &order), Some(3));
        assert_eq!(sel.navigate(Nav::By(-10), false, &order), Some(0));
        assert_eq!(sel.navigate(Nav::Last, false, &order), Some(3));
        assert_eq!(sel.navigate(Nav::First, true, &order), Some(0));
        assert_eq!(sel.ids.len(), 4);
        assert_eq!(
            Selection::default().navigate(Nav::By(-1), false, &order),
            Some(3)
        );
        assert_eq!(Selection::default().navigate(Nav::By(1), false, &[]), None);
    }

    #[test]
    fn a_state_change_gets_a_highlight_but_the_first_snapshot_does_not() {
        let mut table = Table::new(&[]);
        let mut a = row(1, "10.0.0.1");
        let mut b = row(2, "10.0.0.2");
        b.state = State::Pending;
        table.track_changes(&snapshot(1, vec![a.clone(), b.clone()]), false);
        assert!(table.changed_at.is_empty());
        a.state = State::Down;
        b.state = State::Up;
        table.track_changes(&snapshot(2, vec![a.clone(), b.clone()]), false);
        assert!(table.changed_at.contains_key(&HostId(1)));
        // PENDING to UP is the first result, not a change for the operator.
        assert!(!table.changed_at.contains_key(&HostId(2)));
        // With old data, no change is found.
        a.state = State::Up;
        table.changed_at.clear();
        table.track_changes(&snapshot(3, vec![a]), true);
        assert!(table.changed_at.is_empty());
    }

    #[test]
    fn highlights_follow_ids_across_reorders_and_replacements() {
        let mut table = Table::new(&[]);
        let mut a = row(1, "a");
        let mut b = row(2, "b");
        b.state = State::Down;
        let mut c = row(3, "c");
        c.state = State::Down;
        table.track_changes(&snapshot(1, vec![a.clone(), b.clone()]), false);
        table.track_changes(&snapshot(2, vec![b.clone(), a.clone()]), false);
        assert!(table.changed_at.is_empty());
        a.state = State::Down;
        table.track_changes(&snapshot(3, vec![a.clone(), c.clone()]), false);
        assert_eq!(table.changed_at.len(), 1);
        let changed = table.changed_at[&a.id];
        table.track_changes(&snapshot(4, vec![a.clone(), c.clone()]), false);
        assert_eq!(table.changed_at[&a.id], changed);
        table.changed_at.clear();
        c.state = State::Up;
        table.track_changes(&snapshot(5, vec![c.clone()]), true);
        assert!(table.changed_at.is_empty());
        table.track_changes(&snapshot(5, vec![c.clone()]), false);
        assert_eq!(table.changed_at.len(), 1);
        assert!(table.changed_at.contains_key(&c.id));
    }

    #[test]
    fn only_the_values_that_caused_the_state_are_emphasized() {
        let thresholds = StateSettings {
            loss_warn_pct: 5.0,
            rtt_warn_ms: 50.0,
            ..StateSettings::default()
        };
        let mut r = row(1, "10.0.0.1");
        r.loss_pct = Some(10.0);
        r.avg10_us = Some(20_000);
        let degraded = |c| emphasis(c, &r, State::Degraded, &thresholds, true);
        assert_eq!(
            degraded(Column::Loss),
            Some(semantics::color(State::Degraded, true))
        );
        assert_eq!(degraded(Column::Avg10), None);
        assert_eq!(degraded(Column::Rtt), None);
        let down = emphasis(Column::Loss, &r, State::Down, &thresholds, true);
        assert_eq!(down, Some(semantics::color(State::Down, true)));
        assert_eq!(
            emphasis(Column::Loss, &r, State::Up, &thresholds, true),
            None
        );
        r.loss_pct = Some(0.0);
        assert!(is_zero(Column::Loss, &r) && is_zero(Column::Lost, &r));
    }

    #[test]
    fn sparkline_keeps_history_right_aligned_and_marks_loss_and_clipping() {
        let ctx = egui::Context::default();
        let mut r = row(1, "test");
        r.spark_len = 3;
        r.spark[SPARK_LEN - 3..].copy_from_slice(&[Some(0), None, Some(250)]);
        for dark in [false, true] {
            ctx.set_visuals(crate::theme::visuals(dark));
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_max_size(Vec2::new(124.0, 26.0));
                sparkline(ui, ui.max_rect(), &r, 100);
            });
            output.textures_delta.clear();
            let reply = crate::theme::palette(dark).spark;
            let loss = semantics::color(State::Down, dark);
            let bars: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.fill == reply || r.fill == loss => {
                        Some((r.rect.left(), r.rect.height(), r.fill))
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(
                bars,
                [
                    (110.0, 2.0, reply),
                    (114.0, 20.0, loss),
                    (118.0, 20.0, reply)
                ]
            );
        }
    }

    #[test]
    fn spark_scale_steps_with_1_2_5() {
        assert_eq!(spark_scale(0), 100);
        assert_eq!(spark_scale(100), 100);
        assert_eq!(spark_scale(101), 200);
        assert_eq!(spark_scale(450), 500);
        assert_eq!(spark_scale(501), 1000);
        assert_eq!(spark_scale(1_900), 2_000);
        assert_eq!(spark_scale(42_000), 50_000);
        assert_eq!(spark_scale(u32::MAX), u32::MAX);
        // New probes in the same step keep the scale.
        assert_eq!(spark_scale(1_100), spark_scale(1_900));
    }

    fn table_frame(
        ctx: &egui::Context,
        table: &mut Table,
        snap: &Snapshot,
        events: Vec<egui::Event>,
    ) -> Vec<(String, Pos2)> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 480.0))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                table.show(ui, snap, &StateSettings::default(), false, &HashSet::new());
            });
        });
        output.textures_delta.clear();
        output
            .shapes
            .into_iter()
            .filter_map(|s| {
                let egui::Shape::Text(text) = s.shape else {
                    return None;
                };
                let pos = text.visual_bounding_rect().center();
                s.clip_rect
                    .contains(pos)
                    .then(|| (text.galley.text().to_owned(), pos))
            })
            .collect()
    }

    #[test]
    fn keyboard_scroll_reaches_both_ends_and_recovers_after_filtering() {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|s| s.scroll_animation = egui::style::ScrollAnimation::none());
        let snap = snapshot(
            1,
            (1..=2000)
                .map(|id| row(id, &format!("host-{id}")))
                .collect(),
        );
        let mut table = Table::new(&[]);
        let frame = |table: &mut Table, events| {
            table_frame(&ctx, table, &snap, events)
                .into_iter()
                .map(|(text, _)| text)
                .filter(|text| text.starts_with("host-"))
                .collect::<Vec<_>>()
        };
        frame(&mut table, vec![]);
        for (key, id) in [
            (egui::Key::End, 2000),
            (egui::Key::Home, 1),
            (egui::Key::End, 2000),
        ] {
            let event = |pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            frame(&mut table, vec![event(true)]);
            frame(&mut table, vec![event(false)]);
            let shown = frame(&mut table, vec![]);
            assert_eq!(table.selection.ids, ids(&[id]));
            assert!(shown.contains(&format!("host-{id}")), "{shown:?}");
            assert!(shown.len() < 40);
        }
        table.filter.text = "missing".into();
        assert!(frame(&mut table, vec![]).is_empty());
        table.filter.text = "host-1234".into();
        frame(&mut table, vec![]);
        assert_eq!(frame(&mut table, vec![]), ["host-1234"]);
    }

    #[test]
    fn late_columns_handle_row_clicks_and_range_selection() {
        let ctx = egui::Context::default();
        let snap = snapshot(
            1,
            (1..=5).map(|id| row(id, &format!("host-{id}"))).collect(),
        );
        let mut table = Table::new(&[]);
        let labels = table_frame(&ctx, &mut table, &snap, vec![]);
        let center = |label: &str| labels.iter().find(|(text, _)| text == label).unwrap().1;
        let mut click = |host, column: Column, modifiers| {
            let pos = Pos2::new(center(column.header()).x, center(host).y);
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            };
            for event in [egui::Event::PointerMoved(pos), button(true), button(false)] {
                table_frame(
                    &ctx,
                    &mut table,
                    &snap,
                    vec![egui::Event::ModifiersChanged(modifiers), event],
                );
            }
            table.selection.ids.clone()
        };
        assert_eq!(click("host-1", Column::Reason, Modifiers::NONE), ids(&[1]));
        assert_eq!(
            click("host-3", Column::Spark, Modifiers::COMMAND),
            ids(&[1, 3])
        );
        assert_eq!(
            click("host-5", Column::Sent, Modifiers::SHIFT),
            ids(&[3, 4, 5])
        );
    }

    #[test]
    fn a_right_click_opens_the_menu_at_once_and_keeps_the_selection() {
        let rows: Vec<_> = (1..=5u64).map(|i| row(i, &format!("10.0.0.{i}"))).collect();
        let snap = snapshot(1, rows);
        let mut table = Table::new(&[]);
        let ctx = egui::Context::default();
        let mut frame = |events| table_frame(&ctx, &mut table, &snap, events);
        frame(vec![]);
        let pos = egui::pos2(60.0, 75.0);
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(pos)]);
        frame(vec![button(true)]);
        frame(vec![button(false)]);
        let labels = frame(vec![]);
        assert!(
            labels.iter().any(|(s, _)| s == "Reset counters"),
            "the menu is open"
        );
        assert!(table.selection.ids.is_empty(), "the selection stays");
    }

    #[test]
    fn target_ip_shows_an_ip_target_once() {
        let ip = row(1, "192.0.2.7");
        assert_eq!(target_ip(&ip), ("192.0.2.7", None));
        let mut name = row(2, "sw01.example.net");
        name.addr = Some("192.0.2.8".parse().unwrap());
        assert_eq!(target_ip(&name), ("sw01.example.net", name.addr));
        assert_eq!(Column::from_key("target_ip"), Some(Column::TargetIp));
    }
}

#[cfg(test)]
mod order_tests {
    use super::*;

    #[test]
    fn selected_in_order_has_the_order_of_the_view_and_hidden_hosts_last() {
        let mut table = Table::new(&[]);
        table.view.ids = [4, 2, 9].map(HostId).to_vec();
        table.selection.ids = [9, 4, 7, 1].map(HostId).into_iter().collect();
        assert_eq!(table.selected_in_order(), [4, 9, 1, 7].map(HostId));
    }
}

#[cfg(test)]
mod column_tests {
    use super::*;

    #[test]
    fn show_hide_and_move_columns() {
        let mut columns = vec![Column::State, Column::Target, Column::Rtt];
        set_visible(&mut columns, Column::Jitter, true);
        set_visible(&mut columns, Column::Jitter, true);
        assert_eq!(
            columns,
            [Column::State, Column::Target, Column::Rtt, Column::Jitter]
        );
        set_visible(&mut columns, Column::Target, false);
        set_visible(&mut columns, Column::State, false);
        assert_eq!(
            columns,
            [Column::State, Column::Rtt, Column::Jitter],
            "State stays"
        );
        move_column(&mut columns, Column::Jitter, -2);
        assert_eq!(columns, [Column::Jitter, Column::State, Column::Rtt]);
        move_column(&mut columns, Column::Jitter, 5);
        assert_eq!(columns, [Column::State, Column::Rtt, Column::Jitter]);
        move_column(&mut columns, Column::Rtt, -1);
        assert_eq!(columns, [Column::Rtt, Column::State, Column::Jitter]);
        move_column(&mut columns, Column::Late, 1);
        assert_eq!(columns.len(), 3);
    }

    #[test]
    fn column_keys_round_trip() {
        let mut table = Table::new(&[]);
        set_visible(&mut table.columns, Column::ReplyTtl, true);
        move_column(&mut table.columns, Column::ReplyTtl, -100);
        let keys = table.column_keys();
        assert_eq!(keys[0], "reply_ttl");
        assert_eq!(Table::new(&keys).columns, table.columns);
    }
}
