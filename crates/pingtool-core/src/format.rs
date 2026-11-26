//! Text for numbers and times. The GUI and the CLI use the same text.

use std::fmt::Write;
use std::time::{SystemTime, UNIX_EPOCH};

/// The text for a value that is missing. A missing value is never shown as 0.
pub const MISSING: &str = "-";

/// Writes an RTT in milliseconds into `out`. The unit is not part of the text.
///
/// Below 10 ms the text has two decimals, below 100 ms one decimal, and above that no
/// decimals. A missing value is "-". The function adds to `out` and does not allocate if
/// `out` has space.
pub fn rtt_ms(us: Option<u32>, out: &mut String) {
    let Some(us) = us else {
        out.push_str(MISSING);
        return;
    };
    let ms = f64::from(us) / 1000.0;
    let _ = if us < 10_000 {
        write!(out, "{ms:.2}")
    } else if us < 100_000 {
        write!(out, "{ms:.1}")
    } else {
        write!(out, "{ms:.0}")
    };
}

/// Writes a loss value in percent with one decimal into `out`. A missing value is "-".
pub fn loss_pct(pct: Option<f32>, out: &mut String) {
    match pct {
        Some(pct) => {
            let _ = write!(out, "{pct:.1}");
        }
        None => out.push_str(MISSING),
    }
}

/// Returns `time` in the RFC 3339 format in UTC with milliseconds, for example
/// `2026-11-26T13:03:11.204Z`.
pub fn rfc3339_utc(time: SystemTime) -> String {
    let since_epoch = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = since_epoch.as_secs();
    let (year, month, day) = civil_from_days((secs / 86_400) as i64);
    let rest = secs % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60,
        since_epoch.subsec_millis()
    )
}

/// Returns the year, month, and day for a number of days since 1970-01-01.
///
/// This is the algorithm `civil_from_days` of Howard Hinnant.
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn rtt(us: Option<u32>) -> String {
        let mut out = String::new();
        rtt_ms(us, &mut out);
        out
    }

    #[test]
    fn rtt_decimals() {
        assert_eq!(rtt(Some(0)), "0.00");
        assert_eq!(rtt(Some(420)), "0.42");
        assert_eq!(rtt(Some(9_994)), "9.99");
        assert_eq!(rtt(Some(10_000)), "10.0");
        assert_eq!(rtt(Some(12_449)), "12.4");
        assert_eq!(rtt(Some(99_940)), "99.9");
        assert_eq!(rtt(Some(100_000)), "100");
        assert_eq!(rtt(Some(1_234_567)), "1235");
    }

    #[test]
    fn missing_value_is_a_dash() {
        assert_eq!(rtt(None), "-");
        let mut out = String::new();
        loss_pct(None, &mut out);
        assert_eq!(out, "-");
    }

    #[test]
    fn loss_has_one_decimal() {
        let mut out = String::new();
        loss_pct(Some(0.0), &mut out);
        out.push(' ');
        loss_pct(Some(6.04), &mut out);
        out.push(' ');
        loss_pct(Some(100.0), &mut out);
        assert_eq!(out, "0.0 6.0 100.0");
    }

    #[test]
    fn functions_add_to_the_text() {
        let mut out = String::from("rtt ");
        rtt_ms(Some(1500), &mut out);
        assert_eq!(out, "rtt 1.50");
    }

    #[test]
    fn rfc3339() {
        let at = |secs, ms| UNIX_EPOCH + Duration::from_secs(secs) + Duration::from_millis(ms);
        assert_eq!(rfc3339_utc(at(0, 0)), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            rfc3339_utc(at(1_795_698_191, 204)),
            "2026-11-26T13:03:11.204Z"
        );
        // A leap day and the last second of a year.
        assert_eq!(
            rfc3339_utc(at(1_709_164_800, 0)),
            "2024-02-29T00:00:00.000Z"
        );
        assert_eq!(
            rfc3339_utc(at(1_735_689_599, 999)),
            "2024-12-31T23:59:59.999Z"
        );
    }
}
