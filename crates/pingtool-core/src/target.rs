//! Target parser: address, hostname, range, CIDR prefix.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr};

use ipnet::IpNet;
use thiserror::Error;

/// Largest number of targets that one target text can give.
pub const MAX_EXPANSION: u64 = 65_536;

/// Shortest permitted IPv6 prefix. A shorter prefix has more than [`MAX_EXPANSION`] addresses.
pub const IPV6_PREFIX_MIN: u8 = 112;

/// One host to ping: an address, or a hostname that the resolver must look up.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// An IPv4 or IPv6 address.
    Addr(IpAddr),
    /// A hostname.
    Name(String),
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Target::Addr(addr) => addr.fmt(f),
            Target::Name(name) => name.fmt(f),
        }
    }
}

/// The cause for which a target text was not accepted.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum TargetError {
    /// The text has no characters.
    #[error("The target was empty. Give a hostname, an address, a range, or a CIDR prefix.")]
    Empty,
    /// The text has a `/` but is not a CIDR prefix.
    #[error(
        "\"{0}\" was not a CIDR prefix. Write an address and a prefix length, for example 192.0.2.0/28."
    )]
    InvalidCidr(String),
    /// The text starts with an IPv4 address and a `-`, but the end of the range is not valid.
    #[error(
        "\"{0}\" was not a range. Write 192.0.2.10-192.0.2.20 or 192.0.2.10-20, with the smaller address first."
    )]
    InvalidRange(String),
    /// The text gives more targets than [`MAX_EXPANSION`].
    #[error(
        "\"{text}\" gives {count} targets. The maximum is 65536. Divide it into smaller parts."
    )]
    TooMany {
        /// The target text.
        text: String,
        /// The number of targets that the text gives. `u64::MAX` if it is larger.
        count: u64,
    },
    /// The IPv6 prefix is shorter than [`IPV6_PREFIX_MIN`].
    #[error("\"{text}\" has the prefix length {prefix}. An IPv6 prefix must be /112 or longer.")]
    Ipv6PrefixTooShort {
        /// The target text.
        text: String,
        /// The prefix length of the text.
        prefix: u8,
    },
    /// The text is not an address and not a valid hostname.
    #[error("\"{0}\" was not an address and not a valid hostname.")]
    InvalidName(String),
    /// The text is an IPv6 link-local address. pingtool cannot send to it.
    #[error("\"{0}\" is an IPv6 link-local address. {LINK_LOCAL_TEXT}")]
    LinkLocal(String),
}

/// Why pingtool does not accept a link-local address.
pub const LINK_LOCAL_TEXT: &str = "pingtool does not support link-local addresses (fe80::/10), because they need an interface. Use a global or a unique local address.";

/// Reports whether `addr` is an IPv6 link-local unicast address (fe80::/10).
pub fn is_link_local(addr: &IpAddr) -> bool {
    match addr {
        IpAddr::V6(v6) => v6.segments()[0] & 0xFFC0 == 0xFE80,
        IpAddr::V4(_) => false,
    }
}

/// Parses one target text and returns all targets that it gives.
///
/// These forms are valid:
///
/// - An IPv4 or IPv6 address.
/// - A hostname.
/// - An IPv4 range: `192.0.2.10-192.0.2.20` or `192.0.2.10-20`.
/// - A CIDR prefix. For an IPv4 prefix of `/30` or shorter, the result does not include
///   the network address and the broadcast address.
///
/// A text that gives more than [`MAX_EXPANSION`] targets is an error.
pub fn expand(text: &str) -> Result<Vec<Target>, TargetError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(TargetError::Empty);
    }
    if text.contains('/') {
        return expand_cidr(text);
    }
    if let Some((start, end)) = text.split_once('-')
        && let Ok(start) = start.trim().parse::<Ipv4Addr>()
    {
        return expand_range(text, start, end.trim());
    }
    if let Ok(addr) = text.parse::<IpAddr>() {
        if is_link_local(&addr) {
            return Err(TargetError::LinkLocal(text.to_owned()));
        }
        return Ok(vec![Target::Addr(addr)]);
    }
    // An address with a zone, for example fe80::1%eth0.
    if let Some((addr, _zone)) = text.split_once('%')
        && addr.parse::<std::net::Ipv6Addr>().is_ok()
    {
        return Err(TargetError::LinkLocal(text.to_owned()));
    }
    if is_hostname(text) {
        return Ok(vec![Target::Name(text.to_owned())]);
    }
    Err(TargetError::InvalidName(text.to_owned()))
}

fn expand_cidr(text: &str) -> Result<Vec<Target>, TargetError> {
    let net = text
        .parse::<IpNet>()
        .map_err(|_| TargetError::InvalidCidr(text.to_owned()))?
        .trunc();
    match net {
        IpNet::V4(net) => {
            let count = 1u64 << (32 - net.prefix_len());
            if count > MAX_EXPANSION {
                return Err(TargetError::TooMany {
                    text: text.to_owned(),
                    count,
                });
            }
            // hosts() removes the network and broadcast addresses for /30 and shorter.
            Ok(net.hosts().map(|a| Target::Addr(a.into())).collect())
        }
        IpNet::V6(net) => {
            if net.prefix_len() < IPV6_PREFIX_MIN {
                return Err(TargetError::Ipv6PrefixTooShort {
                    text: text.to_owned(),
                    prefix: net.prefix_len(),
                });
            }
            Ok(net.hosts().map(|a| Target::Addr(a.into())).collect())
        }
    }
}

fn expand_range(text: &str, start: Ipv4Addr, end: &str) -> Result<Vec<Target>, TargetError> {
    let invalid = || TargetError::InvalidRange(text.to_owned());
    let end = if let Ok(end) = end.parse::<Ipv4Addr>() {
        end
    } else {
        // Short form: the end is the last octet only.
        let last = end.parse::<u8>().map_err(|_| invalid())?;
        let [a, b, c, _] = start.octets();
        Ipv4Addr::new(a, b, c, last)
    };
    let (first, last) = (u32::from(start), u32::from(end));
    if last < first {
        return Err(invalid());
    }
    let count = u64::from(last - first) + 1;
    if count > MAX_EXPANSION {
        return Err(TargetError::TooMany {
            text: text.to_owned(),
            count,
        });
    }
    Ok((first..=last)
        .map(|a| Target::Addr(Ipv4Addr::from(a).into()))
        .collect())
}

/// Reports whether `text` has the form of a hostname.
///
/// A text whose last label has only digits is not a hostname. It is an address with an error,
/// for example `192.0.2.300`.
fn is_hostname(text: &str) -> bool {
    let name = text.strip_suffix('.').unwrap_or(text);
    if name.is_empty() || name.len() > 253 {
        return false;
    }
    let label_ok = |label: &str| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    if !name.split('.').all(label_ok) {
        return false;
    }
    let last = name.rsplit('.').next().unwrap_or(name);
    !last.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(input: &str) -> Vec<String> {
        expand(input)
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn single_addresses() {
        assert_eq!(
            expand(" 192.0.2.20 ").unwrap(),
            vec![Target::Addr("192.0.2.20".parse().unwrap())]
        );
        assert_eq!(
            expand("2001:db8::1").unwrap(),
            vec![Target::Addr("2001:db8::1".parse().unwrap())]
        );
    }

    #[test]
    fn hostnames() {
        for name in [
            "fw01.cyberdyne.example",
            "localhost",
            "fw-01.cyberdyne.example",
            "sw_01",
            "fw01.cyberdyne.example.",
            "10-20.cyberdyne.example",
            "1e100.example",
        ] {
            assert_eq!(
                expand(name).unwrap(),
                vec![Target::Name(name.to_owned())],
                "{name}"
            );
        }
    }

    #[test]
    fn invalid_names() {
        for name in [
            "192.0.2.300",
            "192.0.2",
            "fw01..example",
            "-fw01.example",
            "fw01-.example",
            "fw 01",
            "fw01:example",
            ".",
            "2001:db8::zz",
        ] {
            assert_eq!(
                expand(name),
                Err(TargetError::InvalidName(name.to_owned())),
                "{name}"
            );
        }
        let long_label = "a".repeat(64);
        assert!(expand(&long_label).is_err());
        assert!(expand(&"a".repeat(63)).is_ok());
    }

    #[test]
    fn link_local_addresses_are_an_error() {
        for text in [
            "fe80::1",
            "FE80::abcd",
            "febf::1",
            "fe80::1%eth0",
            "fe80::1%2",
        ] {
            assert_eq!(
                expand(text),
                Err(TargetError::LinkLocal(text.to_owned())),
                "{text}"
            );
        }
        assert!(
            expand("fe80::1")
                .unwrap_err()
                .to_string()
                .contains("need an interface")
        );
        // fec0::/10 and fd00::/8 are not link-local.
        assert!(expand("fec0::1").is_ok());
        assert!(expand("fd00::1").is_ok());
        assert!(is_link_local(&"fe80::1".parse().unwrap()));
        assert!(!is_link_local(&"192.0.2.1".parse().unwrap()));
    }

    #[test]
    fn empty_text() {
        assert_eq!(expand(""), Err(TargetError::Empty));
        assert_eq!(expand("  \t"), Err(TargetError::Empty));
    }

    #[test]
    fn full_range() {
        let all = texts("192.0.2.100-192.0.2.120");
        assert_eq!(all.len(), 21);
        assert_eq!(all[0], "192.0.2.100");
        assert_eq!(all[20], "192.0.2.120");
    }

    #[test]
    fn short_range() {
        assert_eq!(
            texts("198.51.100.7-12"),
            [
                "198.51.100.7",
                "198.51.100.8",
                "198.51.100.9",
                "198.51.100.10",
                "198.51.100.11",
                "198.51.100.12"
            ]
        );
        assert_eq!(texts("192.0.2.5-5"), ["192.0.2.5"]);
        assert_eq!(texts("192.0.2.5 - 192.0.2.6"), ["192.0.2.5", "192.0.2.6"]);
    }

    #[test]
    fn range_over_an_octet_boundary() {
        let all = texts("192.0.2.254-192.0.3.1");
        assert_eq!(
            all,
            ["192.0.2.254", "192.0.2.255", "192.0.3.0", "192.0.3.1"]
        );
    }

    #[test]
    fn invalid_ranges() {
        for text in [
            "192.0.2.20-192.0.2.10",
            "192.0.2.20-10",
            "192.0.2.20-256",
            "192.0.2.20-",
            "192.0.2.20-abc",
            "192.0.2.20-2001:db8::1",
        ] {
            assert_eq!(
                expand(text),
                Err(TargetError::InvalidRange(text.to_owned())),
                "{text}"
            );
        }
    }

    #[test]
    fn range_limit() {
        assert_eq!(expand("10.0.0.0-10.0.255.255").unwrap().len(), 65_536);
        assert_eq!(
            expand("10.0.0.0-10.1.0.0"),
            Err(TargetError::TooMany {
                text: "10.0.0.0-10.1.0.0".into(),
                count: 65_537
            })
        );
    }

    #[test]
    fn ipv4_cidr_excludes_network_and_broadcast() {
        let all = texts("192.0.2.0/28");
        assert_eq!(all.len(), 14);
        assert_eq!(all[0], "192.0.2.1");
        assert_eq!(all[13], "192.0.2.14");
        assert_eq!(texts("192.0.2.0/30"), ["192.0.2.1", "192.0.2.2"]);
    }

    #[test]
    fn ipv4_cidr_31_and_32_keep_all_addresses() {
        assert_eq!(texts("192.0.2.0/31"), ["192.0.2.0", "192.0.2.1"]);
        assert_eq!(texts("192.0.2.7/32"), ["192.0.2.7"]);
    }

    #[test]
    fn cidr_with_host_bits_uses_the_network() {
        assert_eq!(texts("192.0.2.5/30"), ["192.0.2.5", "192.0.2.6"]);
    }

    #[test]
    fn ipv4_cidr_limit() {
        assert_eq!(expand("10.0.0.0/16").unwrap().len(), 65_534);
        assert_eq!(
            expand("10.0.0.0/15"),
            Err(TargetError::TooMany {
                text: "10.0.0.0/15".into(),
                count: 131_072
            })
        );
        assert!(matches!(
            expand("0.0.0.0/0"),
            Err(TargetError::TooMany { .. })
        ));
    }

    #[test]
    fn ipv6_cidr() {
        let all = texts("2001:db8::/126");
        assert_eq!(
            all,
            ["2001:db8::", "2001:db8::1", "2001:db8::2", "2001:db8::3"]
        );
        assert_eq!(expand("2001:db8::/112").unwrap().len(), 65_536);
        assert_eq!(texts("2001:db8::1/128"), ["2001:db8::1"]);
    }

    #[test]
    fn ipv6_prefix_too_short() {
        assert_eq!(
            expand("2001:db8::/111"),
            Err(TargetError::Ipv6PrefixTooShort {
                text: "2001:db8::/111".into(),
                prefix: 111
            })
        );
        assert!(matches!(
            expand("2001:db8::/64"),
            Err(TargetError::Ipv6PrefixTooShort { prefix: 64, .. })
        ));
    }

    #[test]
    fn invalid_cidr() {
        for text in [
            "192.0.2.0/33",
            "192.0.2.0/",
            "/24",
            "fw01.cyberdyne.example/24",
            "192.0.2.0/24/2",
            "2001:db8::/129",
        ] {
            assert_eq!(
                expand(text),
                Err(TargetError::InvalidCidr(text.to_owned())),
                "{text}"
            );
        }
    }

    #[test]
    fn error_text_gives_the_cause_and_the_fix() {
        assert_eq!(
            expand("10.0.0.0/15").unwrap_err().to_string(),
            "\"10.0.0.0/15\" gives 131072 targets. The maximum is 65536. Divide it into smaller parts."
        );
    }
}
