//! Data model: `HostId`, `HostConfig`, `HostPatch`, `Settings`.

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Smallest and largest permitted `interval_ms`.
pub const INTERVAL_MS: (u32, u32) = (100, 3_600_000);
/// Smallest and largest permitted `timeout_ms`.
pub const TIMEOUT_MS: (u32, u32) = (50, 30_000);
/// Largest permitted `payload_len` in bytes.
pub const PAYLOAD_LEN_MAX: u16 = 65_000;
/// Smallest permitted `ttl`.
pub const TTL_MIN: u8 = 1;

/// A HostId identifies one host for the lifetime of the engine.
///
/// The engine gives each new host the next value of a counter and never uses a value again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct HostId(pub u64);

impl fmt::Display for HostId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// The address family that a hostname resolves to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    /// IPv4 or IPv6. IPv4 has priority.
    #[default]
    Any,
    /// IPv4 only.
    V4,
    /// IPv6 only.
    V6,
}

/// A value of the configuration that is not in its permitted range.
#[derive(Clone, Debug, PartialEq, Error)]
pub enum ConfigError {
    /// A number is not in its range.
    #[error("{field} was {value}. It must be from {min} to {max}.")]
    OutOfRange {
        /// Name of the field or settings key.
        field: &'static str,
        /// The value that was not accepted.
        value: f64,
        /// Smallest permitted value.
        min: f64,
        /// Largest permitted value.
        max: f64,
    },
    /// The target text has no characters.
    #[error("The target was empty. Give a hostname or an address.")]
    EmptyTarget,
}

fn check_range<T: Into<f64> + Copy>(
    field: &'static str,
    value: T,
    min: T,
    max: T,
) -> Result<(), ConfigError> {
    let (value, min, max) = (value.into(), min.into(), max.into());
    if value < min || value > max {
        return Err(ConfigError::OutOfRange {
            field,
            value,
            min,
            max,
        });
    }
    Ok(())
}

/// The configuration of a host that does not have a [`HostId`] yet.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HostConfigWithoutId {
    /// The text the user typed, without spaces at the start and the end.
    pub target: String,
    /// Free text for the label column.
    pub label: Option<String>,
    /// Time between two probes in milliseconds.
    pub interval_ms: u32,
    /// Time after which a probe without a reply is lost, in milliseconds.
    pub timeout_ms: u32,
    /// Size of the ICMP payload in bytes.
    pub payload_len: u16,
    /// TTL (IPv4) or hop limit (IPv6) of the probes.
    pub ttl: u8,
    /// Set the DF flag. IPv4 only.
    pub dont_fragment: bool,
    /// A paused host sends no probes.
    pub paused: bool,
    /// The address family that a hostname resolves to.
    pub family: Family,
}

impl HostConfigWithoutId {
    /// Returns a configuration for `target` with the values of `defaults`.
    pub fn new(target: &str, defaults: &HostDefaults) -> Self {
        Self {
            target: target.trim().to_owned(),
            label: None,
            interval_ms: defaults.interval_ms,
            timeout_ms: defaults.timeout_ms,
            payload_len: defaults.payload_len,
            ttl: defaults.ttl,
            dont_fragment: defaults.dont_fragment,
            paused: false,
            family: defaults.family,
        }
    }

    /// Returns an error if a value is not in its permitted range.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.target.trim().is_empty() {
            return Err(ConfigError::EmptyTarget);
        }
        check_range(
            "interval_ms",
            self.interval_ms,
            INTERVAL_MS.0,
            INTERVAL_MS.1,
        )?;
        check_range("timeout_ms", self.timeout_ms, TIMEOUT_MS.0, TIMEOUT_MS.1)?;
        check_range("payload_len", self.payload_len, 0, PAYLOAD_LEN_MAX)?;
        check_range("ttl", self.ttl, TTL_MIN, u8::MAX)
    }

    /// Returns the configuration with `id`.
    pub fn with_id(self, id: HostId) -> HostConfig {
        HostConfig {
            id,
            target: self.target,
            label: self.label,
            interval_ms: self.interval_ms,
            timeout_ms: self.timeout_ms,
            payload_len: self.payload_len,
            ttl: self.ttl,
            dont_fragment: self.dont_fragment,
            paused: self.paused,
            family: self.family,
        }
    }
}

/// The configuration of one host. The fields are those of [`HostConfigWithoutId`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub struct HostConfig {
    /// The identifier from the engine.
    pub id: HostId,
    pub target: String,
    pub label: Option<String>,
    pub interval_ms: u32,
    pub timeout_ms: u32,
    pub payload_len: u16,
    pub ttl: u8,
    pub dont_fragment: bool,
    pub paused: bool,
    pub family: Family,
}

impl HostConfig {
    /// Returns the configuration without the identifier.
    pub fn without_id(&self) -> HostConfigWithoutId {
        HostConfigWithoutId {
            target: self.target.clone(),
            label: self.label.clone(),
            interval_ms: self.interval_ms,
            timeout_ms: self.timeout_ms,
            payload_len: self.payload_len,
            ttl: self.ttl,
            dont_fragment: self.dont_fragment,
            paused: self.paused,
            family: self.family,
        }
    }

    /// Returns an error if a value is not in its permitted range.
    pub fn validate(&self) -> Result<(), ConfigError> {
        self.without_id().validate()
    }
}

/// A change of the configuration of one or more hosts.
///
/// A field that is `None` stays unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct HostPatch {
    pub target: Option<String>,
    /// `Some(None)` removes the label.
    pub label: Option<Option<String>>,
    pub interval_ms: Option<u32>,
    pub timeout_ms: Option<u32>,
    pub payload_len: Option<u16>,
    pub ttl: Option<u8>,
    pub dont_fragment: Option<bool>,
    pub paused: Option<bool>,
    pub family: Option<Family>,
}

impl HostPatch {
    /// Reports whether the patch changes no field.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Writes the fields that are not `None` into `config`.
    ///
    /// If the result is not valid, apply returns the error and `config` stays unchanged.
    pub fn apply(&self, config: &mut HostConfig) -> Result<(), ConfigError> {
        let mut new = config.clone();
        if let Some(target) = &self.target {
            new.target = target.trim().to_owned();
        }
        if let Some(label) = &self.label {
            new.label = label.clone();
        }
        if let Some(value) = self.interval_ms {
            new.interval_ms = value;
        }
        if let Some(value) = self.timeout_ms {
            new.timeout_ms = value;
        }
        if let Some(value) = self.payload_len {
            new.payload_len = value;
        }
        if let Some(value) = self.ttl {
            new.ttl = value;
        }
        if let Some(value) = self.dont_fragment {
            new.dont_fragment = value;
        }
        if let Some(value) = self.paused {
            new.paused = value;
        }
        if let Some(value) = self.family {
            new.family = value;
        }
        new.validate()?;
        *config = new;
        Ok(())
    }
}

/// Global settings. This is the content of `settings.toml`.
///
/// A key that is missing in the file gets its default value.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Values for new hosts.
    pub defaults: HostDefaults,
    /// Thresholds of the state machine.
    pub state: StateSettings,
    /// Name resolution.
    pub resolve: ResolveSettings,
    /// GUI settings.
    pub ui: UiSettings,
    /// Event log.
    pub log: LogSettings,
}

impl Settings {
    /// Returns an error if a value is not in its permitted range.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let d = &self.defaults;
        check_range(
            "defaults.interval_ms",
            d.interval_ms,
            INTERVAL_MS.0,
            INTERVAL_MS.1,
        )?;
        check_range(
            "defaults.timeout_ms",
            d.timeout_ms,
            TIMEOUT_MS.0,
            TIMEOUT_MS.1,
        )?;
        check_range("defaults.payload_len", d.payload_len, 0, PAYLOAD_LEN_MAX)?;
        check_range("defaults.ttl", d.ttl, TTL_MIN, u8::MAX)?;
        check_range("state.down_after", self.state.down_after, 1, 1000)?;
        check_range("state.up_after", self.state.up_after, 1, 1000)?;
        check_range("state.loss_warn_pct", self.state.loss_warn_pct, 0.0, 100.0)?;
        check_range("state.rtt_warn_ms", self.state.rtt_warn_ms, 0.0, 60_000.0)?;
        check_range("state.loss_window", self.state.loss_window, 1, 600)?;
        check_range("resolve.refresh_s", self.resolve.refresh_s, 1, 86_400)?;
        check_range("resolve.retry_s", self.resolve.retry_s, 1, 86_400)?;
        if let Some(ms) = self.ui.publish_ms_override {
            check_range("ui.publish_ms_override", ms, 10, 5000)?;
        }
        check_range("ui.zoom", self.ui.zoom, 0.5, 3.0)?;
        check_range("ui.spark_scale_ms", self.ui.spark_scale_ms, 0, 60_000)
    }
}

/// Values for new hosts. See [`HostConfigWithoutId`] for the fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(missing_docs)]
pub struct HostDefaults {
    pub interval_ms: u32,
    pub timeout_ms: u32,
    pub payload_len: u16,
    pub ttl: u8,
    pub dont_fragment: bool,
    pub family: Family,
}

impl Default for HostDefaults {
    fn default() -> Self {
        Self {
            interval_ms: 1000,
            timeout_ms: 1000,
            payload_len: 32,
            ttl: 64,
            dont_fragment: false,
            family: Family::Any,
        }
    }
}

/// Thresholds of the state machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StateSettings {
    /// Consecutive lost probes until `DOWN`.
    pub down_after: u32,
    /// Consecutive replies until a `DOWN` host is not `DOWN`.
    pub up_after: u32,
    /// A loss window at or above this value in percent gives `DEGRADED`.
    pub loss_warn_pct: f32,
    /// An average 10 at or above this value in milliseconds gives `DEGRADED`. 0 stops the check.
    pub rtt_warn_ms: f32,
    /// Size of the loss window in probes. The history holds 600 probes.
    pub loss_window: u32,
}

impl Default for StateSettings {
    fn default() -> Self {
        Self {
            down_after: 3,
            up_after: 1,
            loss_warn_pct: 5.0,
            rtt_warn_ms: 0.0,
            loss_window: 100,
        }
    }
}

/// When the engine resolves a hostname.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResolveMode {
    /// One time, when the host is added.
    #[default]
    Once,
    /// Again after each `resolve.refresh_s`.
    Continuous,
}

/// Name resolution.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ResolveSettings {
    /// When the engine resolves a hostname.
    pub mode: ResolveMode,
    /// Time between two lookups for `continuous`, in seconds.
    pub refresh_s: u32,
    /// Time until the next lookup after a failed lookup, in seconds.
    pub retry_s: u32,
    /// Get reverse names for the name column.
    pub reverse: bool,
    /// Count a failed lookup as a lost probe at each interval.
    pub unresolved_counts_as_lost: bool,
}

impl Default for ResolveSettings {
    fn default() -> Self {
        Self {
            mode: ResolveMode::Once,
            refresh_s: 300,
            retry_s: 30,
            reverse: true,
            unresolved_counts_as_lost: false,
        }
    }
}

/// GUI settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiSettings {
    /// Number of snapshots and redraws each second. Auto selects it from the session.
    pub update_rate: UpdateRate,
    /// A fixed time between two snapshots in milliseconds, instead of `update_rate`. Not in
    /// settings.toml: only for tests that need fast snapshots.
    #[serde(skip)]
    pub publish_ms_override: Option<u32>,
    /// Keys of the visible table columns, in their order.
    pub columns: Vec<String>,
    /// Widths in points that the user gave to columns, by column key.
    pub column_widths: std::collections::BTreeMap<String, f32>,
    /// GUI zoom factor.
    pub zoom: f32,
    /// Light, dark, or the theme of the system.
    pub theme: ThemeMode,
    /// Row height and spacing of the GUI.
    pub density: Density,
    /// Top of the RTT scale of the "Last 30" column in milliseconds, the same for all
    /// hosts. 0 gives each host its own scale.
    pub spark_scale_ms: u32,
    /// Keep the detail panel open when no host is selected.
    pub detail_pinned: bool,
}

impl UiSettings {
    /// Returns the time between two snapshots in milliseconds.
    pub fn publish_ms(&self) -> u32 {
        self.publish_ms_override
            .unwrap_or_else(|| self.update_rate.interval_ms(remote_session()))
    }
}

/// The number of snapshots, and thus of GUI redraws, each second.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateRate {
    /// 1 per second in a remote desktop session (see [`remote_session`]), else 4.
    #[default]
    #[serde(rename = "auto")]
    Auto,
    /// 1 per second.
    #[serde(rename = "1")]
    Hz1,
    /// 2 per second.
    #[serde(rename = "2")]
    Hz2,
    /// 4 per second.
    #[serde(rename = "4")]
    Hz4,
}

impl UpdateRate {
    /// All rates, in the order of the settings dialog.
    pub const ALL: [UpdateRate; 4] = [Self::Auto, Self::Hz1, Self::Hz2, Self::Hz4];

    /// Returns the time between two snapshots in milliseconds. `remote` is true in a remote
    /// desktop session, where each redraw costs the host much.
    pub fn interval_ms(self, remote: bool) -> u32 {
        match self {
            Self::Auto if remote => 1000,
            Self::Auto | Self::Hz4 => 250,
            Self::Hz1 => 1000,
            Self::Hz2 => 500,
        }
    }
}

/// Reports whether the process runs in a farglass session: `XDG_SESSION_DESKTOP` is
/// `farglass`, or `XDG_SESSION_TYPE` is `web`. farglass sends the window to a web browser
/// and must compare the whole window after each redraw. The result is read one time.
pub fn remote_session() -> bool {
    static REMOTE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *REMOTE.get_or_init(|| {
        let var = |name| std::env::var(name).unwrap_or_default();
        is_remote(&var("XDG_SESSION_DESKTOP"), &var("XDG_SESSION_TYPE"))
    })
}

/// Reports whether the session variables name a farglass session.
fn is_remote(desktop: &str, session_type: &str) -> bool {
    desktop.eq_ignore_ascii_case("farglass") || session_type.eq_ignore_ascii_case("web")
}

/// The color theme of the GUI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    /// Follow the theme of the system.
    #[default]
    System,
    /// Light theme.
    Light,
    /// Dark theme.
    Dark,
}

/// Row height and spacing of the GUI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    /// Rows of 20 points.
    Compact,
    /// Rows of 23 points.
    #[default]
    Normal,
    /// Rows of 27 points.
    Comfortable,
}

/// Keys of the table columns that are visible by default, in their order.
pub const DEFAULT_COLUMNS: [&str; 12] = [
    "state",
    "target",
    "ip",
    "rtt",
    "avg10",
    "loss",
    "sent",
    "received",
    "lost",
    "spark",
    "state_since",
    "reason",
];

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            update_rate: UpdateRate::Auto,
            publish_ms_override: None,
            columns: DEFAULT_COLUMNS.iter().map(|c| (*c).to_owned()).collect(),
            column_widths: std::collections::BTreeMap::new(),
            zoom: 1.0,
            theme: ThemeMode::System,
            density: Density::Normal,
            spark_scale_ms: 0,
            detail_pinned: false,
        }
    }
}

/// Event log.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LogSettings {
    /// Write state-change events to a CSV file.
    pub csv: bool,
}

impl Default for LogSettings {
    fn default() -> Self {
        Self { csv: true }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> HostConfig {
        HostConfigWithoutId::new(" fw01.cyberdyne.example ", &HostDefaults::default())
            .with_id(HostId(7))
    }

    #[test]
    fn new_host_has_the_defaults_of_the_spec() {
        let c = config();
        assert_eq!(c.target, "fw01.cyberdyne.example");
        assert_eq!(
            (c.interval_ms, c.timeout_ms, c.payload_len, c.ttl),
            (1000, 1000, 32, 64)
        );
        assert!(!c.dont_fragment && !c.paused);
        assert_eq!(c.family, Family::Any);
        assert_eq!(c.label, None);
        assert_eq!(c.validate(), Ok(()));
    }

    #[test]
    fn validate_rejects_values_outside_the_limits() {
        for (patch, field) in [
            (
                HostPatch {
                    interval_ms: Some(99),
                    ..Default::default()
                },
                "interval_ms",
            ),
            (
                HostPatch {
                    interval_ms: Some(3_600_001),
                    ..Default::default()
                },
                "interval_ms",
            ),
            (
                HostPatch {
                    timeout_ms: Some(49),
                    ..Default::default()
                },
                "timeout_ms",
            ),
            (
                HostPatch {
                    timeout_ms: Some(30_001),
                    ..Default::default()
                },
                "timeout_ms",
            ),
            (
                HostPatch {
                    payload_len: Some(65_001),
                    ..Default::default()
                },
                "payload_len",
            ),
            (
                HostPatch {
                    ttl: Some(0),
                    ..Default::default()
                },
                "ttl",
            ),
        ] {
            let mut c = config();
            let before = c.clone();
            let err = patch.apply(&mut c).unwrap_err();
            assert!(
                matches!(err, ConfigError::OutOfRange { field: f, .. } if f == field),
                "{err}"
            );
            assert_eq!(c, before, "a failed patch must not change the config");
        }
    }

    #[test]
    fn validate_accepts_the_limits() {
        let mut c = config();
        let patch = HostPatch {
            interval_ms: Some(100),
            timeout_ms: Some(30_000),
            payload_len: Some(65_000),
            ttl: Some(255),
            ..Default::default()
        };
        assert_eq!(patch.apply(&mut c), Ok(()));
        let patch = HostPatch {
            interval_ms: Some(3_600_000),
            timeout_ms: Some(50),
            payload_len: Some(0),
            ttl: Some(1),
            ..Default::default()
        };
        assert_eq!(patch.apply(&mut c), Ok(()));
    }

    #[test]
    fn patch_changes_only_the_given_fields() {
        let mut c = config();
        c.label = Some("core".into());
        let patch = HostPatch {
            interval_ms: Some(500),
            ..Default::default()
        };
        assert!(!patch.is_empty());
        patch.apply(&mut c).unwrap();
        assert_eq!(c.interval_ms, 500);
        assert_eq!(c.label.as_deref(), Some("core"));
        assert_eq!(c.timeout_ms, 1000);

        let patch = HostPatch {
            label: Some(None),
            ..Default::default()
        };
        patch.apply(&mut c).unwrap();
        assert_eq!(c.label, None);
        assert!(HostPatch::default().is_empty());
    }

    #[test]
    fn empty_target_is_an_error() {
        let mut c = config();
        let patch = HostPatch {
            target: Some("  ".into()),
            ..Default::default()
        };
        assert_eq!(patch.apply(&mut c), Err(ConfigError::EmptyTarget));
    }

    #[test]
    fn settings_have_the_defaults_of_the_spec() {
        let s = Settings::default();
        assert_eq!(s.state.down_after, 3);
        assert_eq!(s.state.up_after, 1);
        assert_eq!(s.state.loss_warn_pct, 5.0);
        assert_eq!(s.state.rtt_warn_ms, 0.0);
        assert_eq!(s.state.loss_window, 100);
        assert_eq!(s.resolve.mode, ResolveMode::Once);
        assert_eq!((s.resolve.refresh_s, s.resolve.retry_s), (300, 30));
        assert!(s.resolve.reverse && !s.resolve.unresolved_counts_as_lost);
        assert_eq!(s.ui.update_rate, UpdateRate::Auto);
        assert_eq!(s.ui.zoom, 1.0);
        assert!(s.log.csv);
        assert_eq!(s.validate(), Ok(()));
    }

    #[test]
    fn settings_toml_round_trip() {
        let mut s = Settings::default();
        s.defaults.family = Family::V6;
        s.resolve.mode = ResolveMode::Continuous;
        s.state.rtt_warn_ms = 150.0;
        let text = toml::to_string(&s).unwrap();
        assert!(text.contains("family = \"v6\""), "{text}");
        assert!(text.contains("mode = \"continuous\""), "{text}");
        assert_eq!(toml::from_str::<Settings>(&text).unwrap(), s);
    }

    #[test]
    fn missing_keys_in_toml_get_the_defaults() {
        let s: Settings = toml::from_str("[state]\ndown_after = 5\n").unwrap();
        assert_eq!(s.state.down_after, 5);
        assert_eq!(s.state.up_after, 1);
        assert_eq!(s.defaults, HostDefaults::default());
        assert_eq!(toml::from_str::<Settings>("").unwrap(), Settings::default());
    }

    #[test]
    fn settings_validate_names_the_key() {
        let mut s = Settings::default();
        s.state.loss_warn_pct = 101.0;
        let err = s.validate().unwrap_err();
        assert_eq!(
            err.to_string(),
            "state.loss_warn_pct was 101. It must be from 0 to 100."
        );
    }

    #[test]
    fn update_rate_auto_is_1_hz_in_farglass() {
        assert!(is_remote("farglass", ""));
        assert!(is_remote("", "web"));
        assert!(!is_remote("GNOME", "wayland"));
        assert_eq!(UpdateRate::Auto.interval_ms(true), 1000);
        assert_eq!(UpdateRate::Auto.interval_ms(false), 250);
        assert_eq!(UpdateRate::Hz1.interval_ms(false), 1000);
        assert_eq!(UpdateRate::Hz2.interval_ms(true), 500);
        assert_eq!(UpdateRate::Hz4.interval_ms(true), 250);
        let ui: UiSettings = toml::from_str("update_rate = \"2\"").unwrap();
        assert_eq!(ui.update_rate, UpdateRate::Hz2);
        // A file of version 0.2.0 with publish_ms still loads.
        let ui: UiSettings = toml::from_str("publish_ms = 1000").unwrap();
        assert_eq!(ui.update_rate, UpdateRate::Auto);
    }
}
