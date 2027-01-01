//! Tests of the pingtool-cli binary and the loopback test of the engine.
//!
//! Windows and macOS must provide working ICMP sockets without elevated rights.

use std::process::{Command, Output};
use std::thread;
use std::time::{Duration, Instant};

use pingtool_core::{Engine, HostConfigWithoutId, Settings, State};

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pingtool-cli"))
        .args(args)
        .output()
        .expect("pingtool-cli did not start")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn unavailable_icmp(reason: impl std::fmt::Display) {
    if cfg!(any(windows, target_os = "macos")) {
        panic!("Native ICMP check could not run: {reason}");
    } else {
        eprintln!("SKIPPED: {reason}");
    }
}

/// Reports whether the test must stop because the machine does not permit ICMP sockets.
fn no_icmp(output: &Output) -> bool {
    if output.status.code() == Some(2) {
        unavailable_icmp(stderr(output));
        return true;
    }
    false
}

fn host_file(name: &str, text: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("pingtool-test-{}-{name}", std::process::id()));
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn usage_errors_give_exit_status_1() {
    for args in [
        &[][..],
        &["run"],
        &["run", "--hosts"],
        &["run", "--hosts", "/nonexistent/hosts.csv"],
        &["run", "--hosts", "x", "--format", "xml"],
        &["run", "--hosts", "x", "--interval", "5"],
        &["bench"],
        &["bench", "--count", "0"],
        &["bench", "--count", "5", "--duration", "0"],
        &["frobnicate"],
    ] {
        let output = cli(args);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{args:?}: {}",
            stderr(&output)
        );
        assert!(!stderr(&output).is_empty(), "{args:?}");
    }
}

#[test]
fn help_and_version_give_exit_status_0() {
    let output = cli(&["--help"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).contains("bench"));
    let output = cli(&["--version"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).starts_with("pingtool-cli "));
}

#[test]
fn host_list_without_a_valid_target_is_a_usage_error() {
    let path = host_file("bad.csv", "# nothing\n192.0.2.300\n");
    let output = cli(&["run", "--hosts", path.to_str().unwrap()]);
    let _ = std::fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(1));
    let err = stderr(&output);
    assert!(
        err.contains(":2: \"192.0.2.300\" was not an address"),
        "{err}"
    );
    assert!(err.contains("has no valid target"), "{err}");
}

#[test]
fn run_prints_one_json_line_for_each_state_change() {
    let path = host_file(
        "jsonl.csv",
        "127.0.0.1,loop \"one\"\nlocalhost\nbad line here\n",
    );
    let output = cli(&[
        "run",
        "--hosts",
        path.to_str().unwrap(),
        "--format",
        "jsonl",
        "--duration",
        "1.5",
    ]);
    let _ = std::fs::remove_file(&path);
    if no_icmp(&output) {
        return;
    }
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        stderr(&output).contains(":3: "),
        "the line with the error has its number"
    );
    let out = stdout(&output);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2, "{out}");
    for line in &lines {
        assert!(line.starts_with("{\"time\":\"20"), "{line}");
        assert!(
            line.contains("\"from\":\"PENDING\",\"to\":\"UP\",\"reason\":null}"),
            "{line}"
        );
    }
    assert!(out.contains("\"target\":\"127.0.0.1\""), "{out}");
    assert!(out.contains("\"target\":\"localhost\""), "{out}");
}

#[test]
fn run_prints_a_table_at_each_second() {
    let second = if cfg!(target_os = "macos") {
        "127.0.0.1"
    } else {
        "127.0.0.2"
    };
    let path = host_file("table.csv", &format!("127.0.0.1\n{second},,200\n"));
    let output = cli(&[
        "run",
        "--hosts",
        path.to_str().unwrap(),
        "--duration",
        "2.3",
    ]);
    let _ = std::fs::remove_file(&path);
    if no_icmp(&output) {
        return;
    }
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let out = stdout(&output);
    assert_eq!(out.matches("STATE ").count(), 2, "{out}");
    assert!(out.contains("hosts 2  DOWN 0  UP 2"), "{out}");
    assert!(out.contains("RTT (ms)"), "{out}");
    let last = out.lines().last().unwrap();
    assert!(last.starts_with(&format!("UP         {second}")), "{last}");
    assert!(
        stderr(&output).contains("ICMP"),
        "the backend mode is on stderr"
    );
}

#[test]
fn bench_prints_the_measurements() {
    let output = cli(&[
        "bench",
        "--count",
        "50",
        "--interval",
        "200",
        "--duration",
        "1.5",
    ]);
    if no_icmp(&output) {
        return;
    }
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let out = stdout(&output);
    assert!(out.contains("hosts 50, interval 200 ms"), "{out}");
    assert!(out.contains("up 50 of 50, all up after"), "{out}");
    for text in [
        "replies/s",
        "send time against the plan: p50",
        "rtt mean",
        "cpu ",
        "peak rss",
        "skipped 0",
    ] {
        assert!(out.contains(text), "{text} is missing in:\n{out}");
    }
}

/// Darwin uses 2000 entries on one assigned address, as in the IPv6 test.
#[test]
fn loopback_2000_hosts_are_up_within_3_seconds() {
    let mut settings = Settings::default();
    settings.resolve.reverse = false;
    let hosts: Vec<HostConfigWithoutId> = (1..=2000u32)
        .map(|i| {
            let id = if cfg!(target_os = "macos") { 1 } else { i };
            let addr = std::net::Ipv4Addr::from(0x7F00_0000 + id).to_string();
            HostConfigWithoutId::new(&addr, &settings.defaults)
        })
        .collect();
    if !cfg!(target_os = "macos") {
        assert_eq!(hosts.last().unwrap().target, "127.0.7.208");
    }
    let engine = match Engine::start(settings, hosts, Box::new(|| {})) {
        Ok(engine) => engine,
        Err(err) => {
            unavailable_icmp(err);
            return;
        }
    };
    let start = Instant::now();
    loop {
        let snapshot = engine.snapshot();
        let up = snapshot.counts[State::Up.index()];
        if up == 2000 {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "{up} of 2000 hosts were UP after 3 s, counts {:?}, diag {:?}",
            snapshot.counts,
            snapshot.diag
        );
        thread::sleep(Duration::from_millis(20));
    }
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.diag.foreign, 0);
    assert_eq!(snapshot.diag.clock_step, 0);
    assert!(snapshot.rows.iter().all(|row| row.lost == 0));
    engine.shutdown();
}

/// IPv6: the address ::1 and a name with only an AAAA record (ip6-loopback in /etc/hosts).
#[cfg(target_os = "linux")]
#[test]
fn ipv6_loopback_and_a_name_with_only_an_ipv6_address_are_up() {
    let path = host_file("v6.csv", "::1,literal\nip6-loopback,name\n");
    let output = cli(&[
        "run",
        "--hosts",
        path.to_str().unwrap(),
        "--format",
        "jsonl",
        "--duration",
        "1.5",
    ]);
    let _ = std::fs::remove_file(&path);
    if no_icmp(&output) {
        return;
    }
    let out = stdout(&output);
    if !out.contains("\"target\":\"ip6-loopback\"") && stderr(&output).contains("IPv4 only") {
        eprintln!("SKIPPED: no IPv6 ICMP socket");
        return;
    }
    for target in ["::1", "ip6-loopback"] {
        let line = format!("\"target\":\"{target}\",\"from\":\"PENDING\",\"to\":\"UP\"");
        assert!(
            out.contains(&line),
            "{target} is not UP:\n{out}\n{}",
            stderr(&output)
        );
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn cli_reports_both_loopback_addresses_up() {
    let path = host_file("loopback.csv", "127.0.0.1,ipv4\n::1,ipv6\n");
    let output = cli(&[
        "run",
        "--hosts",
        path.to_str().unwrap(),
        "--format",
        "jsonl",
        "--duration",
        "2",
    ]);
    let _ = std::fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let out = stdout(&output);
    for target in ["127.0.0.1", "::1"] {
        assert!(
            out.contains(&format!(
                "\"target\":\"{target}\",\"from\":\"PENDING\",\"to\":\"UP\""
            )),
            "{out}"
        );
    }
}

/// The loopback test of docs/spec.md section 10.2 for IPv6. IPv6 has one loopback address,
/// so 500 hosts use ::1. Each probe has its own sequence number for the address.
#[test]
fn loopback_500_hosts_on_ipv6_are_up_within_3_seconds() {
    let mut settings = Settings::default();
    settings.resolve.reverse = false;
    // Darwin counts both requests and replies on ::1 against the system-wide
    // ICMPv6 limit, which can be close to 500 packets/s. Spread the 500
    // initial sends without changing the three-second deadline or the OS.
    #[cfg(target_os = "macos")]
    {
        settings.defaults.interval_ms = 2300;
    }
    let hosts: Vec<HostConfigWithoutId> = (0..500)
        .map(|_| HostConfigWithoutId::new("::1", &settings.defaults))
        .collect();
    let engine = match Engine::start(settings, hosts, Box::new(|| {})) {
        Ok(engine) => engine,
        Err(err) => {
            unavailable_icmp(err);
            return;
        }
    };
    if engine.backend_info().v6.is_none() {
        unavailable_icmp("no IPv6 ICMP socket");
        return;
    }
    let start = Instant::now();
    loop {
        let snapshot = engine.snapshot();
        if snapshot.counts[State::Up.index()] == 500 {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "{} of 500 hosts were UP after 3 s, diag {:?}",
            snapshot.counts[State::Up.index()],
            snapshot.diag
        );
        thread::sleep(Duration::from_millis(20));
    }
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.diag.foreign, 0);
    let reply_hop_limit = if cfg!(windows) { None } else { Some(64) };
    assert!(
        snapshot
            .rows
            .iter()
            .all(|row| row.lost == 0 && row.reply_ttl == reply_hop_limit)
    );
    engine.shutdown();
}
