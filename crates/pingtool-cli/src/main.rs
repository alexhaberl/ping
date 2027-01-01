//! pingtool-cli - headless front end of pingtool.
//!
//! Usage:
//!
//!     pingtool-cli run   --hosts FILE [--interval MS] [--timeout MS]
//!                        [--format table|jsonl] [--duration S]
//!     pingtool-cli bench --count N [--interval MS] [--duration S]
//!
//! Exit status: 0 for a normal stop, 1 for a usage error, 2 if no ICMP socket opens.

use std::fmt::Write as _;
use std::io::{self, Write};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use clap::{Args, Parser, Subcommand, ValueEnum};
use pingtool_core::model::HostDefaults;
use pingtool_core::snapshot::SendDeviation;
use pingtool_core::{
    Engine, HostConfigWithoutId, Settings, Snapshot, StartError, State, format, hostfile,
};

const EXIT_OK: u8 = 0;
const EXIT_USAGE: u8 = 1;
const EXIT_NO_SOCKET: u8 = 2;

/// Time between two reads of the snapshot.
const POLL: Duration = Duration::from_millis(50);

/// Set by the platform's interrupt handler. The main loop stops when it is true.
static STOP: AtomicBool = AtomicBool::new(false);

/// Monitor many hosts with ICMP echo, without a GUI.
#[derive(Parser)]
#[command(name = "pingtool-cli", version)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Ping the hosts of a host list until interrupted (Ctrl+C).
    Run(RunArgs),
    /// Ping addresses in 127.0.0.0/8 and print measurements of the engine.
    Bench(BenchArgs),
}

#[derive(Args)]
struct RunArgs {
    /// Host list: one target for each line, see the README.
    #[arg(long, value_name = "FILE")]
    hosts: PathBuf,
    /// Interval for hosts without an interval in the host list, in milliseconds.
    #[arg(long, value_name = "MS")]
    interval: Option<u32>,
    /// Timeout for hosts without a timeout in the host list, in milliseconds.
    #[arg(long, value_name = "MS")]
    timeout: Option<u32>,
    /// table: all hosts at each second. jsonl: one JSON object for each state change.
    #[arg(long, value_enum, default_value = "table")]
    format: Format,
    /// Stop after this time in seconds.
    #[arg(long, value_name = "S")]
    duration: Option<f64>,
    /// Print final load and shutdown measurements on stderr for integration tests.
    #[arg(long, hide = true)]
    diagnostics: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    Table,
    Jsonl,
}

#[derive(Args)]
struct BenchArgs {
    /// Number of loopback entries, starting at 127.0.0.1.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..=1_000_000))]
    count: u32,
    /// Interval in milliseconds.
    #[arg(long, value_name = "MS", default_value_t = 1000)]
    interval: u32,
    /// Time of the measurement in seconds.
    #[arg(long, value_name = "S", default_value_t = 10.0)]
    duration: f64,
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => {
            let _ = err.print();
            // --help and --version are not errors.
            let code = if err.use_stderr() {
                EXIT_USAGE
            } else {
                EXIT_OK
            };
            return ExitCode::from(code);
        }
    };
    tracing_subscriber::fmt().with_writer(io::stderr).init();
    install_signal_handlers();
    let code = match cli.command {
        Cmd::Run(args) => run(&args),
        Cmd::Bench(args) => bench(&args),
    };
    ExitCode::from(code)
}

#[cfg(unix)]
fn install_signal_handlers() {
    extern "C" fn on_signal(_signal: libc::c_int) {
        STOP.store(true, Ordering::SeqCst);
    }
    let handler = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
    // SAFETY: The handler only stores into an atomic, which is safe in a signal handler.
    unsafe {
        libc::signal(libc::SIGINT, handler);
        libc::signal(libc::SIGTERM, handler);
    }
}

#[cfg(windows)]
fn install_signal_handlers() {
    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler,
    };

    unsafe extern "system" fn on_signal(control: u32) -> i32 {
        if matches!(control, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
            STOP.store(true, Ordering::SeqCst);
            return 1;
        }
        0
    }

    // SAFETY: The handler is a static function that only accesses the atomic stop flag.
    unsafe { SetConsoleCtrlHandler(Some(on_signal), 1) };
}

#[cfg(not(any(unix, windows)))]
fn install_signal_handlers() {}

/// Prints a start error and returns the exit status for it.
fn start_failed(err: &StartError) -> u8 {
    eprintln!("{err}");
    match err {
        StartError::NoIcmpPermission { .. } | StartError::Socket(_) => EXIT_NO_SOCKET,
        StartError::Thread(_) => EXIT_USAGE,
    }
}

fn check_range(name: &str, value: u32, (min, max): (u32, u32)) -> Result<(), u8> {
    if (min..=max).contains(&value) {
        return Ok(());
    }
    eprintln!("--{name} was {value}. It must be from {min} to {max}.");
    Err(EXIT_USAGE)
}

fn run(args: &RunArgs) -> u8 {
    let mut defaults = HostDefaults::default();
    if let Some(interval) = args.interval {
        if let Err(code) = check_range("interval", interval, pingtool_core::model::INTERVAL_MS) {
            return code;
        }
        defaults.interval_ms = interval;
    }
    if let Some(timeout) = args.timeout {
        if let Err(code) = check_range("timeout", timeout, pingtool_core::model::TIMEOUT_MS) {
            return code;
        }
        defaults.timeout_ms = timeout;
    }
    let text = match std::fs::read_to_string(&args.hosts) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("Cannot read the host list {}: {err}", args.hosts.display());
            return EXIT_USAGE;
        }
    };
    let parsed = hostfile::parse(&text, &defaults);
    for error in &parsed.errors {
        eprintln!("{}:{}: {}", args.hosts.display(), error.line, error.message);
    }
    if parsed.duplicates > 0 {
        eprintln!("Skipped {} duplicate targets.", parsed.duplicates);
    }
    if parsed.hosts.is_empty() {
        eprintln!(
            "The host list {} has no valid target.",
            args.hosts.display()
        );
        return EXIT_USAGE;
    }

    let settings = Settings {
        defaults,
        ..Default::default()
    };
    let engine = match Engine::start(settings, parsed.hosts, Box::new(|| {})) {
        Ok(engine) => engine,
        Err(err) => return start_failed(&err),
    };
    eprintln!("{}", engine.backend_info());

    let start = Instant::now();
    let cpu_start = args.diagnostics.then(|| resources().0);
    let mut next_table = start + Duration::from_secs(1);
    let mut last_event = 0;
    let mut out = String::new();
    while !STOP.load(Ordering::SeqCst) {
        if args
            .duration
            .is_some_and(|limit| start.elapsed().as_secs_f64() >= limit)
        {
            break;
        }
        thread::sleep(POLL);
        let snapshot = engine.snapshot();
        out.clear();
        match args.format {
            Format::Jsonl => last_event = write_events(&snapshot, last_event, &mut out),
            Format::Table => {
                if Instant::now() >= next_table {
                    next_table += Duration::from_secs(1);
                    write_table(&snapshot, &mut out);
                }
            }
        }
        if !out.is_empty() && io::stdout().write_all(out.as_bytes()).is_err() {
            // The reader of the output is gone.
            break;
        }
    }
    if let Some(cpu_start) = cpu_start {
        let snapshot = engine.snapshot();
        let elapsed = start.elapsed().as_secs_f64();
        let (cpu, rss) = resources();
        let shutdown = Instant::now();
        engine.shutdown();
        let shutdown_ms = shutdown.elapsed().as_secs_f64() * 1000.0;
        let d = &snapshot.diag;
        let (p99_us, p99_bound) = diagnostic_p99(d.send_dev_percentile_us(99.0));
        let no_reply = snapshot
            .rows
            .iter()
            .filter(|row| row.state == State::Down && row.reason.as_deref() == Some("no reply"))
            .count();
        let lost: u64 = snapshot.rows.iter().map(|row| row.lost).sum();
        let received: u64 = snapshot.rows.iter().map(|row| row.received).sum();
        eprintln!(
            "hosts={} up={} down_no_reply={} received={received} lost={lost} peak_active={} peak_retained={} send_errors={} retries={} p99_us={p99_us} p99_bound={p99_bound} cpu_pct={:.2} peak_rss_bytes={rss} shutdown_ms={shutdown_ms:.3}",
            snapshot.rows.len(),
            snapshot.counts[State::Up.index()],
            no_reply,
            d.peak_active,
            d.peak_retained,
            d.send_errors,
            d.send_again,
            (cpu - cpu_start) * 100.0 / elapsed.max(f64::EPSILON),
        );
    } else {
        engine.shutdown();
    }
    EXIT_OK
}

/// Adds a JSON string with quotes to `out`.
fn json_string(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Adds one JSON line for each event after `last` to `out`. Returns the number of the
/// newest event.
fn write_events(snapshot: &Snapshot, last: u64, out: &mut String) -> u64 {
    let mut newest = last;
    for event in snapshot.events.iter().filter(|event| event.seq > last) {
        let _ = write!(
            out,
            "{{\"time\":\"{}\",\"id\":{},\"target\":",
            format::rfc3339_local(event.time),
            event.id
        );
        json_string(&event.target, out);
        let _ = write!(
            out,
            ",\"from\":\"{}\",\"to\":\"{}\",\"reason\":",
            event.from, event.to
        );
        match &event.reason {
            Some(reason) => json_string(reason, out),
            None => out.push_str("null"),
        }
        out.push_str("}\n");
        newest = event.seq;
    }
    newest
}

/// Adds a summary line and one line for each host to `out`.
fn write_table(snapshot: &Snapshot, out: &mut String) {
    let _ = write!(
        out,
        "\n{}  hosts {}",
        format::rfc3339_local(snapshot.taken_at),
        snapshot.rows.len()
    );
    // DOWN is first, because it needs the most attention.
    for state in [State::Down]
        .into_iter()
        .chain(State::ALL.into_iter().filter(|s| *s != State::Down))
    {
        let _ = write!(out, "  {state} {}", snapshot.counts[state.index()]);
    }
    let _ = writeln!(
        out,
        "\n{:<10} {:<32} {:<39} {:>8} {:>10} {:>8} {:>7} {:>7} {:>7}  REASON",
        "STATE", "TARGET", "IP", "RTT (ms)", "AVG10 (ms)", "LOSS (%)", "SENT", "RECV", "LOST"
    );
    let (mut rtt, mut avg10, mut loss) = (String::new(), String::new(), String::new());
    for row in &snapshot.rows {
        rtt.clear();
        avg10.clear();
        loss.clear();
        format::probe_rtt_ms(row.last_rtt_us, &mut rtt);
        format::probe_rtt_ms(row.avg10_us, &mut avg10);
        format::loss_pct(row.loss_pct, &mut loss);
        let _ = write!(out, "{:<10} {:<32} ", row.state.as_str(), row.target);
        match row.addr {
            Some(addr) => {
                let _ = write!(out, "{addr:<39}");
            }
            None => {
                let _ = write!(out, "{:<39}", format::MISSING);
            }
        }
        let _ = writeln!(
            out,
            " {rtt:>8} {avg10:>10} {loss:>8} {:>7} {:>7} {:>7}  {}",
            row.sent,
            row.received,
            row.lost,
            row.reason.as_deref().unwrap_or(format::MISSING)
        );
    }
}

/// Returns the CPU time of this process in seconds and its peak resident set size in bytes.
#[cfg(unix)]
fn resources() -> (f64, u64) {
    // SAFETY: All-zero bytes are a valid rusage, and getrusage writes only into it.
    let usage = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        usage
    };
    let seconds = |tv: libc::timeval| tv.tv_sec as f64 + tv.tv_usec as f64 / 1e6;
    // Darwin reports bytes. Linux reports KiB.
    let rss_unit = if cfg!(target_os = "macos") { 1 } else { 1024 };
    (
        seconds(usage.ru_utime) + seconds(usage.ru_stime),
        usage.ru_maxrss as u64 * rss_unit,
    )
}

#[cfg(windows)]
fn resources() -> (f64, u64) {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    let mut memory = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: The process pseudo-handle is valid without closing it. The API output
    // pointers refer to correctly sized and initialized local structs.
    let (have_cpu, have_memory) = unsafe {
        let process = GetCurrentProcess();
        (
            GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) != 0,
            K32GetProcessMemoryInfo(process, &mut memory, memory.cb) != 0,
        )
    };
    let seconds = |time: FILETIME| {
        let ticks = (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
        ticks as f64 / 10_000_000.0
    };
    let cpu = if have_cpu {
        seconds(user) + seconds(kernel)
    } else {
        0.0
    };
    let peak_rss = if have_memory {
        memory.PeakWorkingSetSize as u64
    } else {
        0
    };
    (cpu, peak_rss)
}

#[cfg(not(any(unix, windows)))]
fn resources() -> (f64, u64) {
    (0.0, 0)
}

// Keep p99_us numeric for scripts, including the previous zero for no samples.
fn diagnostic_p99(bound: Option<SendDeviation>) -> (u64, &'static str) {
    match bound {
        Some(SendDeviation::AtMost(us)) => (us, "at_most"),
        Some(SendDeviation::AtLeast(us)) => (us, "at_least"),
        None => (0, "none"),
    }
}

fn format_send_deviation(bound: Option<SendDeviation>) -> String {
    match bound {
        Some(SendDeviation::AtMost(us)) => format!("<= {:.1} ms", us as f64 / 1000.0),
        Some(SendDeviation::AtLeast(us)) => format!(">= {:.1} ms", us as f64 / 1000.0),
        None => format::MISSING.to_owned(),
    }
}

fn bench(args: &BenchArgs) -> u8 {
    if let Err(code) = check_range("interval", args.interval, pingtool_core::model::INTERVAL_MS) {
        return code;
    }
    if !(args.duration > 0.0 && args.duration <= 86_400.0) {
        eprintln!(
            "--duration was {}. It must be more than 0 and at most 86400.",
            args.duration
        );
        return EXIT_USAGE;
    }
    let mut settings = Settings::default();
    settings.defaults.interval_ms = args.interval;
    settings.resolve.reverse = false;
    settings.log.csv = false;
    let first = u32::from(Ipv4Addr::new(127, 0, 0, 1));
    let hosts: Vec<HostConfigWithoutId> = (0..args.count)
        .map(|i| {
            // Only 127.0.0.1 is guaranteed to be assigned on a fresh Mac.
            let offset = if cfg!(target_os = "macos") { 0 } else { i };
            let addr = Ipv4Addr::from(first + offset).to_string();
            let mut host = HostConfigWithoutId::new(&addr, &settings.defaults);
            if cfg!(target_os = "macos") {
                host.label = Some(format!("loopback-{i}"));
            }
            host
        })
        .collect();

    let (cpu_before, _) = resources();
    let engine = match Engine::start(settings, hosts, Box::new(|| {})) {
        Ok(engine) => engine,
        Err(err) => return start_failed(&err),
    };
    println!(
        "hosts {}, interval {} ms, duration {} s, {}",
        args.count,
        args.interval,
        args.duration,
        engine.backend_info()
    );

    let start = Instant::now();
    let mut all_up_after = None;
    while !STOP.load(Ordering::SeqCst) && start.elapsed().as_secs_f64() < args.duration {
        thread::sleep(POLL);
        if all_up_after.is_none() {
            let snapshot = engine.snapshot();
            if snapshot.counts[State::Up.index()] == args.count {
                all_up_after = Some(start.elapsed());
            }
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    let snapshot = engine.snapshot();
    let (cpu_after, peak_rss) = resources();
    engine.shutdown();

    let up = snapshot.counts[State::Up.index()];
    match all_up_after {
        Some(after) => println!(
            "up {up} of {}, all up after {:.2} s",
            args.count,
            after.as_secs_f64()
        ),
        None => println!("up {up} of {}, not all up in the measured time", args.count),
    }
    let (mut sent, mut received, mut lost, mut late) = (0u64, 0u64, 0u64, 0u64);
    let (mut rtt_sum, mut rtt_min, mut rtt_max) = (0f64, u32::MAX, 0u32);
    for row in &snapshot.rows {
        sent += row.sent;
        received += row.received;
        lost += row.lost;
        late += row.late;
        rtt_sum += f64::from(row.avg_us.unwrap_or(0)) * row.received as f64;
        rtt_min = rtt_min.min(row.min_us.unwrap_or(u32::MAX));
        rtt_max = rtt_max.max(row.max_us.unwrap_or(0));
    }
    println!(
        "sent {sent}, received {received}, lost {lost}, late {late}, replies/s {:.1}",
        received as f64 / elapsed
    );
    let diag = &snapshot.diag;
    let percentile = |p| format_send_deviation(diag.send_dev_percentile_us(p));
    println!(
        "send time against the plan: p50 {}, p90 {}, p99 {}, max {}",
        percentile(50.0),
        percentile(90.0),
        percentile(99.0),
        percentile(100.0)
    );
    if received > 0 {
        println!(
            "rtt mean {:.3} ms, min {:.3} ms, max {:.3} ms",
            rtt_sum / received as f64 / 1000.0,
            f64::from(rtt_min) / 1000.0,
            f64::from(rtt_max) / 1000.0
        );
    }
    let cpu = cpu_after - cpu_before;
    println!(
        "cpu {cpu:.2} s ({:.1} % of one core), peak rss {:.1} MB",
        cpu / elapsed * 100.0,
        peak_rss as f64 / 1e6
    );
    println!(
        "skipped {}, send_again {}, foreign {}, clock_step {}",
        diag.skipped, diag.send_again, diag.foreign, diag.clock_step
    );
    EXIT_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_p99_preserves_the_bound_in_microseconds() {
        use SendDeviation::{AtLeast, AtMost};

        assert_eq!(diagnostic_p99(None), (0, "none"));
        assert_eq!(diagnostic_p99(Some(AtMost(6300))), (6300, "at_most"));
        assert_eq!(diagnostic_p99(Some(AtLeast(6300))), (6300, "at_least"));
    }

    #[test]
    fn send_deviation_bounds() {
        use SendDeviation::{AtLeast, AtMost};

        assert_eq!(format_send_deviation(None), format::MISSING);
        assert_eq!(format_send_deviation(Some(AtMost(6300))), "<= 6.3 ms");
        assert_eq!(format_send_deviation(Some(AtLeast(6300))), ">= 6.3 ms");
    }

    #[test]
    fn json_string_escapes() {
        let mut out = String::new();
        json_string("a\"b\\c\nd\u{1}é", &mut out);
        assert_eq!(out, "\"a\\\"b\\\\c\\nd\\u0001é\"");
    }

    #[test]
    fn cli_definition_is_valid() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }
}
