//! Host table: virtual rows, sort, filter, selection.
//!
//! The table draws only the visible rows. It sorts and filters only when a new snapshot
//! arrives or when the user changes the sort or the filter. The selection uses
//! [`HostId`], so it stays through sorts, filters, and snapshots.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::net::IpAddr;
use std::time::SystemTime;

use egui::{Align, Layout, Modifiers, Pos2, Rect, Sense, Ui, Vec2};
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
    pub const ALL: [Column; 25] = [
        Column::State,
        Column::Target,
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
                | Column::Label
                | Column::Ip
                | Column::Name
                | Column::Spark
                | Column::StateSince
                | Column::Reason
                | Column::Df
        )
    }

    /// Returns the start width of the column in points.
    fn width(self) -> f32 {
        match self {
            Column::State => 120.0,
            Column::Target => 200.0,
            Column::Label | Column::Name => 160.0,
            Column::Ip => 130.0,
            Column::Reason => 260.0,
            Column::Spark => 96.0,
            Column::StateSince => 90.0,
            Column::Df => 40.0,
            _ => 80.0,
        }
    }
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
        Column::Target => text_missing_last(Some(&a.target), Some(&b.target), asc),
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
    buf: String,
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
            self.order.extend(
                rows.iter()
                    .enumerate()
                    .filter(|(_, row)| filter.matches(row, &needle, buf))
                    .map(|(index, _)| index),
            );
            // A stable sort with the HostId as the last key: equal rows keep their position.
            self.order.sort_by(|&a, &b| {
                compare(&rows[a], &rows[b], sort).then(rows[a].id.cmp(&rows[b].id))
            });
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
}

impl Selection {
    /// Changes the selection for a click on `id`. `order` is the current order of the table.
    ///
    /// - A click selects one host.
    /// - A Ctrl-click adds a host or removes it.
    /// - A Shift-click selects the range from the anchor to `id`. With Ctrl, it adds the range.
    pub fn click(&mut self, id: HostId, modifiers: Modifiers, order: &[HostId]) {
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

/// What happened in one frame of the table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableOutput {
    /// The selection changed.
    pub selection_changed: bool,
    /// The user selected an action in the context menu.
    pub action: Option<RowAction>,
    /// The user changed the visible columns or their order.
    pub columns_changed: bool,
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
    seq_of_selection_check: u64,
    buf: String,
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
        if select_all && !ui.ctx().egui_wants_keyboard_input() {
            self.selection.select_all(&self.view.ids);
            changed = true;
        }

        let text_height = ui.text_style_height(&egui::TextStyle::Body);
        let row_height = crate::theme::row_height(self.density, text_height);
        let dark = ui.visuals().dark_mode;
        let now = SystemTime::now();

        let mut builder = TableBuilder::new(ui)
            // The widths belong to one set of columns. A new set gets new widths.
            .id_salt(("hosts", &self.columns))
            .striped(true)
            .resizable(true)
            .sense(Sense::click())
            .cell_layout(Layout::left_to_right(Align::Center));
        for column in &self.columns {
            builder = builder.column(Width::initial(column.width()).at_least(32.0).clip(true));
        }

        let mut clicked_header = None;
        let mut pending_columns: Option<Vec<Column>> = None;
        let mut clicked_row = None;
        let mut right_clicked = None;
        let mut action = None;
        let selected_count = self.selection.ids.len();
        let Self {
            columns,
            view,
            selection,
            sort,
            buf,
            ..
        } = self;
        builder
            .header(row_height, |mut header| {
                for &column in columns.iter() {
                    header.col(|ui| {
                        let response = header_cell(ui, column, *sort);
                        if response.clicked() {
                            clicked_header = Some(column);
                        }
                        response.context_menu(|ui| {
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
            .body(|body| {
                body.rows(row_height, view.order.len(), |mut table_row| {
                    let row = &snapshot.rows[view.order[table_row.index()]];
                    let selected = selection.ids.contains(&row.id);
                    table_row.set_selected(selected);
                    // A pause shows at once. The next snapshot shows the state that the
                    // engine applied.
                    let state = if stale {
                        State::Stale
                    } else if pausing.contains(&row.id) {
                        State::Paused
                    } else {
                        row.state
                    };
                    for &column in columns.iter() {
                        table_row.col(|ui| {
                            cell(ui, column, row, state, thresholds, now, buf);
                            if stale {
                                semantics::hatch(ui.painter(), ui.max_rect(), dark);
                            }
                        });
                    }
                    let response = table_row.response();
                    if response.clicked() {
                        clicked_row = Some(row.id);
                    }
                    if response.secondary_clicked() && !selected {
                        right_clicked = Some(row.id);
                    }
                    // A right click on a row that is not selected selects only that row.
                    let count = if selected { selected_count } else { 1 };
                    response.context_menu(|ui| {
                        if let Some(chosen) = context_menu(ui, count) {
                            action = Some(chosen);
                            ui.close();
                        }
                    });
                });
            });

        if let Some(column) = clicked_header {
            self.sort_by(column);
        }
        if let Some(id) = clicked_row {
            self.selection.click(id, modifiers, &self.view.ids);
            changed = true;
        }
        if let Some(id) = right_clicked {
            self.selection.click(id, Modifiers::NONE, &self.view.ids);
            changed = true;
        }
        let columns_changed = pending_columns.is_some();
        if let Some(columns) = pending_columns {
            self.columns = columns;
        }
        TableOutput {
            selection_changed: changed,
            action,
            columns_changed,
        }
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

/// Shows the items of the context menu for `count` hosts. Returns the selected action.
fn context_menu(ui: &mut Ui, count: usize) -> Option<RowAction> {
    let hosts = if count == 1 {
        "1 host".to_owned()
    } else {
        format!("{count} hosts")
    };
    let mut chosen = None;
    let mut item = |ui: &mut Ui, text: String, action| {
        if ui.button(text).clicked() {
            chosen = Some(action);
        }
    };
    item(ui, format!("Pause {hosts}"), RowAction::Pause);
    item(ui, format!("Resume {hosts}"), RowAction::Resume);
    item(ui, format!("Reset counters of {hosts}"), RowAction::Reset);
    item(ui, "Edit settings...".to_owned(), RowAction::Edit);
    ui.separator();
    item(ui, "Copy target".to_owned(), RowAction::CopyTarget);
    item(ui, "Copy IP".to_owned(), RowAction::CopyIp);
    ui.separator();
    item(ui, format!("Remove {hosts}"), RowAction::Remove);
    chosen
}

/// Draws a header cell: the name of the column and a triangle for the sort direction.
fn header_cell(ui: &mut Ui, column: Column, sort: Sort) -> egui::Response {
    let sorted = sort.column == column;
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

/// Shows `text` right-aligned.
fn right(ui: &mut Ui, text: &str) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.label(text);
    });
}

/// Draws one cell. `buf` is a text buffer that the function uses again for each cell.
///
/// `state` is the state to show. With an old snapshot it is `STALE`, so that no row shows a
/// state as if it were current.
fn cell(
    ui: &mut Ui,
    column: Column,
    row: &RowSnapshot,
    state: State,
    thresholds: &StateSettings,
    now: SystemTime,
    buf: &mut String,
) {
    buf.clear();
    match column {
        Column::State => {
            semantics::state_cell(ui, state).on_hover_ui(|ui| {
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
            sparkline(ui, row);
            return;
        }
        Column::StateSince => {
            let age = now.duration_since(row.state_since).unwrap_or_default();
            semantics::relative_age(age.as_secs(), buf);
            let since = row.state_since;
            ui.label(buf.as_str()).on_hover_ui(|ui| {
                ui.label(format::rfc3339_local(since));
            });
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
        Column::Rtt => format::rtt_ms(row.last_rtt_us, buf),
        Column::Avg10 => format::rtt_ms(row.avg10_us, buf),
        Column::Min => format::rtt_ms(row.min_us, buf),
        Column::Max => format::rtt_ms(row.max_us, buf),
        Column::Avg => format::rtt_ms(row.avg_us, buf),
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
    if column.numeric() {
        right(ui, buf);
    } else {
        ui.label(buf.as_str());
    }
}

/// Draws the last 30 results as vertical bars. A higher bar is a larger RTT. A lost probe is
/// a bar of full height in the `DOWN` color.
fn sparkline(ui: &mut Ui, row: &RowSnapshot) {
    let size = Vec2::new(
        ui.available_width().max(SPARK_LEN as f32),
        ui.available_height(),
    );
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let count = usize::from(row.spark_len);
    if count == 0 {
        return;
    }
    let dark = ui.visuals().dark_mode;
    let lost_color = semantics::color(State::Down, dark);
    let ok_color = ui.visuals().text_color().gamma_multiply(0.6);
    let max = row
        .spark
        .iter()
        .flatten()
        .max()
        .copied()
        .unwrap_or(1)
        .max(1) as f32;
    let rect = rect.shrink2(Vec2::new(0.0, 2.0));
    let step = rect.width() / SPARK_LEN as f32;
    let bar = (step - 1.0).max(1.0);
    let painter = ui.painter();
    for (i, value) in row.spark.iter().enumerate().skip(SPARK_LEN - count) {
        let left = rect.left() + i as f32 * step;
        let (height, color) = match value {
            // At least 2 points, so a small RTT is still visible.
            Some(rtt) => ((*rtt as f32 / max * rect.height()).max(2.0), ok_color),
            None => (rect.height(), lost_color),
        };
        let bar_rect = Rect::from_min_max(
            Pos2::new(left, rect.bottom() - height),
            Pos2::new(left + bar, rect.bottom()),
        );
        painter.rect_filled(bar_rect, 0.0, color);
    }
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
