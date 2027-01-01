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
use std::io::{Cursor, SeekFrom};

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
    /// The text was a target list of the old Windows tool "Ping Tool".
    pub legacy: bool,
}

/// The start of the title of a target list of the old Windows tool "Ping Tool", for example
/// "* Ping Tool Targetlist of 22.10.2024 *".
const LEGACY_TITLE: &str = "* ping tool targetlist";

/// Number of lines at the start of a text in which the title of a legacy list can be.
const LEGACY_TITLE_LINES: usize = 5;

/// Reports whether `text` is a target list of the old Windows tool "Ping Tool": one of
/// the first lines that are not empty starts with "* Ping Tool Targetlist", without regard
/// to case.
pub fn is_legacy_target_list(text: &str) -> bool {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(LEGACY_TITLE_LINES)
        .any(|l| l.to_ascii_lowercase().starts_with(LEGACY_TITLE))
}

/// Returns the text of a file for an import.
///
/// Old Windows tools write UTF-16 with a byte order mark, or a code page such as
/// Windows-1252. UTF-8 (with or without a byte order mark) stays as it is. UTF-16 is
/// decoded by its byte order mark. Other bytes are read as Latin-1, so that each byte gives
/// one character and the IPv4 addresses survive.
pub fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], le: bool| -> String {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, true),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, false),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.to_owned(),
            Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
        },
    }
}

/// Returns the first IPv4 address in `line`.
///
/// It finds the same addresses as the regular expression `\b\d{1,3}(\.\d{1,3}){3}\b`,
/// with each number from 0 to 255. A run of digits and dots that touches a letter or a
/// digit is not an address.
pub fn first_ipv4(line: &str) -> Option<std::net::Ipv4Addr> {
    let bytes = line.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        if !bytes[start].is_ascii_digit() {
            start += 1;
            continue;
        }
        let mut end = start;
        while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'.') {
            end += 1;
        }
        // A dot at the end is the end of a sentence or a list number, not of the address.
        let mut run_end = end;
        while run_end > start && bytes[run_end - 1] == b'.' {
            run_end -= 1;
        }
        let before = start.checked_sub(1).map(|i| bytes[i]);
        let after = bytes.get(run_end).copied().filter(|_| run_end == end);
        let bounded = !before.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'.')
            && !after.is_some_and(|b| b.is_ascii_alphanumeric());
        let run = &line[start..run_end];
        if bounded
            && run.split('.').count() == 4
            && run.split('.').all(|part| (1..=3).contains(&part.len()))
            && let Ok(addr) = run.parse()
        {
            return Some(addr);
        }
        start = end;
    }
    None
}

/// Parses a target list of the old Windows tool "Ping Tool":
///
/// ```text
/// * Ping Tool Targetlist of 22.10.2024 *
/// 1. 192.0.2.10 (gw.example.net)
/// 2. 192.0.2.11
/// ```
///
/// Each line gives its first IPv4 address. The list number, the name in parentheses, and
/// all other text are ignored. Lines that start with "*" are the title. A line with text
/// but without an IPv4 address is an error with its line number.
fn parse_legacy(text: &str, defaults: &HostDefaults) -> Parsed {
    let mut parsed = Parsed {
        legacy: true,
        ..Parsed::default()
    };
    let mut seen = HashSet::new();
    for (index, text) in text.lines().enumerate() {
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed.starts_with('*') {
            continue;
        }
        match first_ipv4(trimmed) {
            Some(addr) => {
                let host = HostConfigWithoutId::new(&addr.to_string(), defaults);
                if seen.insert(host.clone()) {
                    parsed.hosts.push(host);
                } else {
                    parsed.duplicates += 1;
                }
            }
            None => parsed.errors.push(LineError {
                line: index as u64 + 1,
                message: "The line has no IPv4 address.".to_owned(),
            }),
        }
    }
    parsed
}

/// Parses the text of a host list. An empty field gets its value from `defaults`.
///
/// A line with an error does not stop the import. The result gives the error with its line
/// number.
pub fn parse(text: &str, defaults: &HostDefaults) -> Parsed {
    let mut parsed = Parsed::default();
    let mut seen = HashSet::new();
    let mut first = true;
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(Cursor::new(&[][..]));
    let mut record = csv::StringRecord::new();
    for (index, text) in text.lines().enumerate() {
        let line = index as u64 + 1;
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        // Reuse the parser and buffers. Reset even after an empty record so a
        // quoted field can never consume the next physical line.
        *reader.get_mut() = Cursor::new(trimmed.as_bytes());
        match reader
            .seek_raw(SeekFrom::Start(0), csv::Position::new())
            .and_then(|()| reader.read_record(&mut record))
        {
            Ok(true) => {}
            Ok(false) => continue,
            Err(err) => {
                parsed.errors.push(LineError {
                    line,
                    message: format!("The line was not valid CSV: {err}"),
                });
                continue;
            }
        }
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
/// The text can also be a target list of the old Windows tool "Ping Tool". Then only the
/// IPv4 addresses are imported, see [`parse_legacy`]. Only the import reads this format.
///
/// A host that is in `existing` with the same settings counts as a duplicate and is not in
/// the result.
pub fn parse_for_import(
    text: &str,
    defaults: &HostDefaults,
    existing: &[HostConfigWithoutId],
) -> Parsed {
    let mut parsed = if is_legacy_target_list(text) {
        parse_legacy(text, defaults)
    } else {
        parse(text, defaults)
    };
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
    fn csv_lines_are_independent_when_reusing_the_reader() {
        let input = concat!(
            "  # comment\r\n\u{feff}target,label\r\n",
            "192.0.2.1,\"one, two\",200,300,32,1,1,v4,1\n",
            "192.0.2.2,\"ends at the newline\n",
            "192.0.2.3\n\u{feff}\n\n",
            "192.0.2.4,,invalid\n",
            "  192.0.2.5,  edge  \r\n",
            "192.0.2.3",
        );
        let parsed = parse_default(input);
        assert_eq!(parsed.errors.len(), 1);
        assert_eq!(parsed.errors[0].line, 8);
        assert_eq!(parsed.duplicates, 1);
        assert_eq!(parsed.hosts.len(), 4);
        assert_eq!(parsed.hosts[0].label.as_deref(), Some("one, two"));
        assert_eq!(
            parsed.hosts[1].label.as_deref(),
            Some("ends at the newline")
        );
        assert_eq!(parsed.hosts[2], parse_default("192.0.2.3").hosts[0]);
        assert_eq!(parsed.hosts[3].label.as_deref(), Some("edge"));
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

    const LEGACY: &str = "\
**************************************\r
\r
* Ping Tool Targetlist of 22.10.2024 *\r
\r
**************************************\r
\r
\r
\r
1. 192.0.2.40 (core-lo0.example.net)\r
\r
2. 198.51.100.250 (gw.36.vlan.example.net)\r
\r
10. 203.0.113.7\r
\r
11. 192.0.2.40\r
\r
12. sw01.example.net\r
";

    #[test]
    fn legacy_target_list_gives_the_ipv4_addresses() {
        assert!(is_legacy_target_list(LEGACY));
        assert!(!is_legacy_target_list("target,label\n192.0.2.1,x\n"));
        let parsed = parse_for_import(LEGACY, &HostDefaults::default(), &[]);
        assert!(parsed.legacy);
        let targets: Vec<&str> = parsed.hosts.iter().map(|h| h.target.as_ref()).collect();
        assert_eq!(targets, ["192.0.2.40", "198.51.100.250", "203.0.113.7"]);
        assert!(parsed.hosts.iter().all(|h| h.label.is_none()));
        assert_eq!(parsed.duplicates, 1);
        assert_eq!(parsed.errors.len(), 1);
        assert_eq!(parsed.errors[0].line, 17);
        // The plain parser does not read this format. Only the import does.
        assert!(!parse(LEGACY, &HostDefaults::default()).legacy);
    }

    #[test]
    fn decode_text_reads_utf16_utf8_and_code_pages() {
        let text = "* Ping Tool Targetlist *\r\n1. 192.0.2.1 (\u{e4}.example.net)\r\n";
        let mut le = vec![0xFF, 0xFE];
        le.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(decode_text(&le), text);
        let mut be = vec![0xFE, 0xFF];
        be.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
        assert_eq!(decode_text(&be), text);
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend(text.as_bytes());
        assert_eq!(decode_text(&bom), text);
        assert_eq!(decode_text(text.as_bytes()), text);
        // Windows-1252: 0xE4 is "\u{e4}".
        let cp1252 = b"1. 192.0.2.1 (\xe4.example.net)";
        assert_eq!(decode_text(cp1252), "1. 192.0.2.1 (\u{e4}.example.net)");
        let parsed = parse_for_import(&decode_text(&le), &HostDefaults::default(), &[]);
        assert_eq!(parsed.hosts.len(), 1);
    }

    #[test]
    fn first_ipv4_works_like_the_regular_expression() {
        let ip = |s: &str| first_ipv4(s).map(|a| a.to_string());
        assert_eq!(
            ip("1. 10.21.4.40 (a.example.net)"),
            Some("10.21.4.40".into())
        );
        assert_eq!(ip("10. 10.217.222.250"), Some("10.217.222.250".into()));
        assert_eq!(ip("end 192.0.2.1."), Some("192.0.2.1".into()));
        assert_eq!(ip("x 300.1.1.1 y 192.0.2.9"), Some("192.0.2.9".into()));
        assert_eq!(ip("gw10.1.2.3"), None);
        assert_eq!(ip("1.2.3.4.5"), None);
        assert_eq!(ip("1234.1.1.1"), None);
        assert_eq!(ip("22.10.2024"), None);
        assert_eq!(ip("no address"), None);
    }

    #[test]
    fn empty_text() {
        assert_eq!(parse_default(""), Parsed::default());
        assert_eq!(parse_default("\n# only a comment\n\n"), Parsed::default());
    }
}
