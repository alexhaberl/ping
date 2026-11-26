//! Import and export of host lists.
//!
//! The format has one line for each target text:
//!
//! ```text
//! # Lines that start with # are comments. Empty lines are ignored.
//! # target[,label[,interval_ms[,timeout_ms[,payload_len[,ttl[,df[,family[,paused]]]]]]]]
//! fw01.cyberdyne.example,core firewall
//! 192.0.2.0/28
//! 192.0.2.100-192.0.2.120,,500,800
//! 2001:db8::1,,,,64,,0
//! ```
//!
//! An empty field uses the default. A header line `target,label,...` is optional.
//!
//! The fields `family` (`any`, `v4`, or `v6`) and `paused` (`0` or `1`) are not in the
//! format of docs/spec.md section 8.3. The export writes them, so a restart keeps them.

use std::collections::HashSet;

use crate::model::{Family, HostConfigWithoutId, HostDefaults};
use crate::target;

/// The header line of an export.
pub const HEADER: [&str; 9] = [
    "target",
    "label",
    "interval_ms",
    "timeout_ms",
    "payload_len",
    "ttl",
    "df",
    "family",
    "paused",
];

/// Returns the text of a host list with all fields of each host.
///
/// [`parse`] of the text gives the same hosts, also with other defaults.
pub fn export(hosts: &[HostConfigWithoutId]) -> String {
    let mut out = Vec::with_capacity(hosts.len() * 48 + 128);
    out.extend_from_slice(b"# pingtool host list\n");
    let mut writer = csv::WriterBuilder::new()
        .flexible(false)
        .from_writer(&mut out);
    let _ = writer.write_record(HEADER);
    for host in hosts {
        let family = match host.family {
            Family::Any => "any",
            Family::V4 => "v4",
            Family::V6 => "v6",
        };
        let _ = writer.write_record([
            host.target.as_str(),
            host.label.as_deref().unwrap_or(""),
            &host.interval_ms.to_string(),
            &host.timeout_ms.to_string(),
            &host.payload_len.to_string(),
            &host.ttl.to_string(),
            if host.dont_fragment { "1" } else { "0" },
            family,
            if host.paused { "1" } else { "0" },
        ]);
    }
    drop(writer);
    String::from_utf8(out).unwrap_or_default()
}

/// A line of a host list that was not imported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineError {
    /// Line number, from 1.
    pub line: u64,
    /// What was not correct.
    pub message: String,
}

/// The result of [`parse`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    /// The hosts of all correct lines, after the expansion of ranges and prefixes.
    pub hosts: Vec<HostConfigWithoutId>,
    /// The lines with an error. The other lines are in `hosts`.
    pub errors: Vec<LineError>,
    /// Number of hosts that were skipped because the same target with the same settings
    /// was in the list before.
    pub duplicates: usize,
}

/// Parses the text of a host list. An empty field gets its value from `defaults`.
///
/// A line with an error does not stop the import. The result gives the error with its line
/// number.
pub fn parse(text: &str, defaults: &HostDefaults) -> Parsed {
    let mut parsed = Parsed::default();
    let mut seen = HashSet::new();
    let mut first = true;
    for (index, text) in text.lines().enumerate() {
        let line = index as u64 + 1;
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        // One CSV reader for each line gives a correct line number for each error. A field
        // in quotes cannot have a line break.
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .trim(csv::Trim::All)
            .from_reader(trimmed.as_bytes());
        let record = match reader.records().next() {
            Some(Ok(record)) => record,
            Some(Err(err)) => {
                parsed.errors.push(LineError {
                    line,
                    message: format!("The line was not valid CSV: {err}"),
                });
                continue;
            }
            None => continue,
        };
        let is_header = first
            && record
                .get(0)
                .is_some_and(|f| f.eq_ignore_ascii_case("target"));
        first = false;
        if is_header {
            continue;
        }
        match parse_record(&record, defaults) {
            Ok(hosts) => {
                for host in hosts {
                    if seen.insert(host.clone()) {
                        parsed.hosts.push(host);
                    } else {
                        parsed.duplicates += 1;
                    }
                }
            }
            Err(message) => parsed.errors.push(LineError { line, message }),
        }
    }
    parsed
}

/// Parses a host list for an import into a list that has the hosts `existing` already.
///
/// A host that is in `existing` with the same settings counts as a duplicate and is not in
/// the result.
pub fn parse_for_import(
    text: &str,
    defaults: &HostDefaults,
    existing: &[HostConfigWithoutId],
) -> Parsed {
    let mut parsed = parse(text, defaults);
    let present: HashSet<&HostConfigWithoutId> = existing.iter().collect();
    let before = parsed.hosts.len();
    parsed.hosts.retain(|host| !present.contains(host));
    parsed.duplicates += before - parsed.hosts.len();
    parsed
}

fn parse_record(
    record: &csv::StringRecord,
    defaults: &HostDefaults,
) -> Result<Vec<HostConfigWithoutId>, String> {
    if record.len() > HEADER.len() {
        return Err(format!(
            "The line had {} fields. The maximum is {}.",
            record.len(),
            HEADER.len()
        ));
    }
    let field = |index: usize| record.get(index).filter(|text| !text.is_empty());
    fn number<T: std::str::FromStr>(
        name: &str,
        text: Option<&str>,
        default: T,
    ) -> Result<T, String> {
        match text {
            None => Ok(default),
            Some(text) => text
                .parse()
                .map_err(|_| format!("{name} was \"{text}\". It must be a number.")),
        }
    }
    let targets = target::expand(field(0).unwrap_or("")).map_err(|err| err.to_string())?;
    let flag = |name: &str, index: usize, default: bool| -> Result<bool, String> {
        match field(index).map(str::to_ascii_lowercase).as_deref() {
            None => Ok(default),
            Some("1" | "true" | "yes") => Ok(true),
            Some("0" | "false" | "no") => Ok(false),
            Some(text) => Err(format!("{name} was \"{text}\". It must be 0 or 1.")),
        }
    };
    let dont_fragment = flag("df", 6, defaults.dont_fragment)?;
    let paused = flag("paused", 8, false)?;
    let family = match field(7).map(str::to_ascii_lowercase).as_deref() {
        None => defaults.family,
        Some("any") => Family::Any,
        Some("v4") => Family::V4,
        Some("v6") => Family::V6,
        Some(text) => {
            return Err(format!("family was \"{text}\". It must be any, v4, or v6."));
        }
    };
    let mut template = HostConfigWithoutId::new("template", defaults);
    template.label = field(1).map(str::to_owned);
    template.interval_ms = number("interval_ms", field(2), defaults.interval_ms)?;
    template.timeout_ms = number("timeout_ms", field(3), defaults.timeout_ms)?;
    template.payload_len = number("payload_len", field(4), defaults.payload_len)?;
    template.ttl = number("ttl", field(5), defaults.ttl)?;
    template.dont_fragment = dont_fragment;
    template.family = family;
    template.paused = paused;
    template.validate().map_err(|err| err.to_string())?;
    Ok(targets
        .into_iter()
        .map(|target| HostConfigWithoutId {
            target: target.to_string(),
            ..template.clone()
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_default(text: &str) -> Parsed {
        parse(text, &HostDefaults::default())
    }

    #[test]
    fn example_of_the_specification() {
        let text = "\
# Lines that start with # are comments. Empty lines are ignored.
# target[,label[,interval_ms[,timeout_ms[,payload_len[,ttl[,df]]]]]]
fw01.cyberdyne.example,core firewall

192.0.2.0/28
192.0.2.100-192.0.2.120,,500,800
198.51.100.7-12
2001:db8::1,,,,64,,0
";
        let parsed = parse_default(text);
        assert_eq!(parsed.errors, []);
        assert_eq!(parsed.duplicates, 0);
        assert_eq!(parsed.hosts.len(), 1 + 14 + 21 + 6 + 1);

        let first = &parsed.hosts[0];
        assert_eq!(first.target, "fw01.cyberdyne.example");
        assert_eq!(first.label.as_deref(), Some("core firewall"));
        assert_eq!((first.interval_ms, first.timeout_ms), (1000, 1000));

        let range = &parsed.hosts[15];
        assert_eq!(range.target, "192.0.2.100");
        assert_eq!((range.interval_ms, range.timeout_ms), (500, 800));
        assert_eq!(range.label, None);

        let last = parsed.hosts.last().unwrap();
        assert_eq!(last.target, "2001:db8::1");
        assert_eq!(
            (last.payload_len, last.ttl, last.dont_fragment),
            (64, 64, false)
        );
    }

    #[test]
    fn header_line_is_optional() {
        let parsed = parse_default("target,label,interval_ms\n192.0.2.1,a,200\n");
        assert_eq!(parsed.errors, []);
        assert_eq!(parsed.hosts.len(), 1);
        assert_eq!(parsed.hosts[0].interval_ms, 200);
        // Only the first line can be a header.
        let parsed = parse_default("192.0.2.1\ntarget\n");
        assert_eq!(parsed.hosts.len(), 2);
    }

    #[test]
    fn all_fields() {
        let parsed = parse_default("192.0.2.1, edge ,250,400,1400,3,1\n192.0.2.2,,,,,,yes\n");
        assert_eq!(parsed.errors, []);
        let host = &parsed.hosts[0];
        assert_eq!(host.label.as_deref(), Some("edge"));
        assert_eq!(
            (
                host.interval_ms,
                host.timeout_ms,
                host.payload_len,
                host.ttl,
                host.dont_fragment
            ),
            (250, 400, 1400, 3, true)
        );
        assert!(parsed.hosts[1].dont_fragment);
    }

    #[test]
    fn label_with_a_comma_in_quotes() {
        let parsed = parse_default("192.0.2.1,\"rack 4, row B\"\n");
        assert_eq!(parsed.hosts[0].label.as_deref(), Some("rack 4, row B"));
    }

    #[test]
    fn defaults_fill_the_empty_fields() {
        let defaults = HostDefaults {
            interval_ms: 5000,
            ttl: 9,
            ..Default::default()
        };
        let parsed = parse("192.0.2.1,,,700\n", &defaults);
        let host = &parsed.hosts[0];
        assert_eq!(
            (host.interval_ms, host.timeout_ms, host.ttl),
            (5000, 700, 9)
        );
    }

    #[test]
    fn errors_have_the_line_number_and_the_other_lines_are_imported() {
        let text = "\
192.0.2.1
# comment
192.0.2.300
192.0.2.2,,abc

10.0.0.0/8
192.0.2.3,,50
192.0.2.4,,,,,,maybe
192.0.2.5,a,1000,1000,32,64,0,any,0,extra
192.0.2.6
";
        let parsed = parse_default(text);
        let targets: Vec<_> = parsed.hosts.iter().map(|h| h.target.as_str()).collect();
        assert_eq!(targets, ["192.0.2.1", "192.0.2.6"]);
        let lines: Vec<u64> = parsed.errors.iter().map(|e| e.line).collect();
        assert_eq!(lines, [3, 4, 6, 7, 8, 9]);
        assert_eq!(
            parsed.errors[0].message,
            "\"192.0.2.300\" was not an address and not a valid hostname."
        );
        assert_eq!(
            parsed.errors[1].message,
            "interval_ms was \"abc\". It must be a number."
        );
        assert!(parsed.errors[2].message.contains("16777216 targets"));
        assert_eq!(
            parsed.errors[3].message,
            "interval_ms was 50. It must be from 100 to 3600000."
        );
        assert_eq!(
            parsed.errors[4].message,
            "df was \"maybe\". It must be 0 or 1."
        );
        assert_eq!(
            parsed.errors[5].message,
            "The line had 10 fields. The maximum is 9."
        );
    }

    #[test]
    fn duplicate_with_the_same_settings_is_skipped() {
        let text = "192.0.2.1\n192.0.2.1\n192.0.2.1,,500\n192.0.2.0/30\n192.0.2.1-2\n";
        let parsed = parse_default(text);
        // 192.0.2.1 with an interval of 500 ms is a different host.
        let targets: Vec<_> = parsed
            .hosts
            .iter()
            .map(|h| (h.target.as_str(), h.interval_ms))
            .collect();
        assert_eq!(
            targets,
            [("192.0.2.1", 1000), ("192.0.2.1", 500), ("192.0.2.2", 1000)]
        );
        assert_eq!(parsed.duplicates, 4);
    }

    #[test]
    fn export_and_import_give_the_same_hosts() {
        let defaults = HostDefaults::default();
        let mut hosts = parse(
            "fw01.cyberdyne.example,\"rack 4, row \"\"B\"\"\"\n192.0.2.0/30,,250,400,1400,3,1\n2001:db8::1\n",
            &defaults,
        )
        .hosts;
        hosts[0].family = Family::V6;
        hosts[1].paused = true;
        hosts[3].family = Family::V4;
        assert_eq!(hosts[0].label.as_deref(), Some("rack 4, row \"B\""));
        let text = export(&hosts);
        assert!(
            text.starts_with("# pingtool host list\ntarget,label,interval_ms,"),
            "{text}"
        );

        // Other defaults do not change the hosts, because the export writes all fields.
        let other = HostDefaults {
            interval_ms: 5000,
            timeout_ms: 300,
            payload_len: 8,
            ttl: 9,
            dont_fragment: true,
            family: Family::V6,
        };
        let parsed = parse(&text, &other);
        assert_eq!(parsed.errors, []);
        assert_eq!(parsed.duplicates, 0);
        assert_eq!(parsed.hosts, hosts);
    }

    #[test]
    fn family_and_paused_fields() {
        let parsed =
            parse_default("192.0.2.1,,,,,,,v6,1\n192.0.2.2,,,,,,,ipx\n192.0.2.3,,,,,,,,maybe\n");
        assert_eq!(parsed.hosts.len(), 1);
        assert_eq!(parsed.hosts[0].family, Family::V6);
        assert!(parsed.hosts[0].paused);
        assert_eq!(
            parsed.errors[0].message,
            "family was \"ipx\". It must be any, v4, or v6."
        );
        assert_eq!(
            parsed.errors[1].message,
            "paused was \"maybe\". It must be 0 or 1."
        );
    }

    #[test]
    fn import_skips_the_hosts_that_exist_with_the_same_settings() {
        let defaults = HostDefaults::default();
        let existing = parse("192.0.2.1\n192.0.2.2,,500\n", &defaults).hosts;
        let parsed = parse_for_import(
            "192.0.2.1\n192.0.2.2\n192.0.2.3\n192.0.2.3\nbad host\n",
            &defaults,
            &existing,
        );
        let targets: Vec<_> = parsed.hosts.iter().map(|h| h.target.as_str()).collect();
        // 192.0.2.2 exists with 500 ms. With 1000 ms it is a different host.
        assert_eq!(targets, ["192.0.2.2", "192.0.2.3"]);
        assert_eq!(parsed.duplicates, 2);
        assert_eq!(parsed.errors.len(), 1);
        assert_eq!(parsed.errors[0].line, 5);
    }

    #[test]
    fn empty_text() {
        assert_eq!(parse_default(""), Parsed::default());
        assert_eq!(parse_default("\n# only a comment\n\n"), Parsed::default());
    }
}
