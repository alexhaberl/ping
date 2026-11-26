//! Resolver: thread pool and cache for forward and reverse lookups.
//!
//! The lookups run on pool threads. The engine thread owns the [`Resolver`] with its cache
//! and never waits for a lookup.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};

use crate::model::{Family, HostId};

/// Number of pool threads.
pub const THREADS: usize = 16;

/// Time for which a reverse lookup result stays in the cache.
pub const REVERSE_TTL: Duration = Duration::from_secs(3600);

/// The lookup functions of the pool threads. Tests replace them.
pub trait Lookup: Send + Sync + 'static {
    /// Returns all addresses of `name`, or the error text of the resolver.
    fn forward(&self, name: &str) -> Result<Vec<IpAddr>, String>;

    /// Returns the name of `addr`. Returns `None` if the address has no name.
    fn reverse(&self, addr: IpAddr) -> Option<String>;
}

/// The resolver of the operating system: `getaddrinfo` and `getnameinfo`.
///
/// It uses `/etc/hosts` and the name service switch.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemLookup;

/// Returns the text of the resolver without the prefix of the library.
///
/// "failed to lookup address information: Name or service not known" becomes
/// "Name or service not known".
fn resolver_text(err: &dyn std::fmt::Display) -> String {
    let text = err.to_string();
    match text.rsplit_once(": ") {
        Some((_, cause)) if !cause.is_empty() => cause.to_owned(),
        _ => text,
    }
}

impl Lookup for SystemLookup {
    fn forward(&self, name: &str) -> Result<Vec<IpAddr>, String> {
        let addrs: Vec<IpAddr> = dns_lookup::lookup_host(name)
            .map_err(|err| resolver_text(&std::io::Error::from(err)))?
            .collect();
        if addrs.is_empty() {
            return Err("No address associated with hostname".to_owned());
        }
        Ok(addrs)
    }

    fn reverse(&self, addr: IpAddr) -> Option<String> {
        let name = dns_lookup::lookup_addr(&addr).ok()?;
        // Without a PTR record, getnameinfo returns the address as text.
        if name.is_empty() || name.parse::<IpAddr>().is_ok() {
            return None;
        }
        Some(name)
    }
}

/// Returns the address of `addrs` for `family`. `Any` uses IPv4 if the name has one.
fn pick(addrs: &[IpAddr], family: Family) -> Result<IpAddr, Arc<str>> {
    let v4 = addrs.iter().find(|a| a.is_ipv4());
    let v6 = addrs.iter().find(|a| a.is_ipv6());
    let (found, text) = match family {
        Family::Any => (v4.or(v6), "No address associated with hostname"),
        Family::V4 => (v4, "No IPv4 address associated with hostname"),
        Family::V6 => (v6, "No IPv6 address associated with hostname"),
    };
    found.copied().ok_or_else(|| text.into())
}

enum Job {
    Forward { name: Arc<str>, family: Family },
    Reverse(IpAddr),
}

enum Done {
    Forward {
        name: Arc<str>,
        family: Family,
        result: Result<IpAddr, Arc<str>>,
    },
    Reverse {
        addr: IpAddr,
        name: Option<Arc<str>>,
    },
}

/// A lookup result for the engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved {
    /// The result of a forward lookup for one host.
    Forward {
        /// The host that asked.
        id: HostId,
        /// The address, or the error text of the resolver.
        result: Result<IpAddr, Arc<str>>,
    },
    /// The result of a reverse lookup.
    Reverse {
        /// The address that was looked up.
        addr: IpAddr,
        /// The name. `None` if the address has no name.
        name: Option<Arc<str>>,
    },
}

type ForwardKey = (Arc<str>, Family);

/// The resolver with its cache.
pub struct Resolver {
    jobs: Sender<Job>,
    done: Receiver<Done>,
    refresh: Duration,
    retry: Duration,
    forward_cache: HashMap<ForwardKey, (Result<IpAddr, Arc<str>>, Instant)>,
    reverse_cache: HashMap<IpAddr, (Option<Arc<str>>, Instant)>,
    /// Hosts that wait for a forward lookup that is in work.
    forward_waiters: HashMap<ForwardKey, Vec<HostId>>,
    reverse_pending: HashMap<IpAddr, ()>,
    /// Results that need no lookup. The next call of `poll` returns them.
    ready: Vec<Resolved>,
}

impl Resolver {
    /// Starts the pool threads with the resolver of the operating system.
    ///
    /// `refresh` is the time for which a forward result stays in the cache. `retry` is that
    /// time for a failed lookup.
    pub fn new(refresh: Duration, retry: Duration) -> std::io::Result<Self> {
        Self::with_lookup(SystemLookup, THREADS, refresh, retry)
    }

    /// Starts `threads` pool threads that use `lookup`.
    pub fn with_lookup(
        lookup: impl Lookup,
        threads: usize,
        refresh: Duration,
        retry: Duration,
    ) -> std::io::Result<Self> {
        let (jobs, job_rx) = unbounded::<Job>();
        let (done_tx, done) = unbounded::<Done>();
        let lookup = Arc::new(lookup);
        for i in 0..threads {
            let (job_rx, done_tx, lookup) = (job_rx.clone(), done_tx.clone(), lookup.clone());
            // A thread stops when the Resolver is dropped and the job channel closes.
            thread::Builder::new()
                .name(format!("resolver-{i}"))
                .spawn(move || worker(&job_rx, &done_tx, &*lookup))?;
        }
        Ok(Self {
            jobs,
            done,
            refresh,
            retry,
            forward_cache: HashMap::new(),
            reverse_cache: HashMap::new(),
            forward_waiters: HashMap::new(),
            reverse_pending: HashMap::new(),
            ready: Vec::new(),
        })
    }

    /// Sets the cache times for the results that arrive after this call.
    pub fn set_times(&mut self, refresh: Duration, retry: Duration) {
        self.refresh = refresh;
        self.retry = retry;
    }

    /// Asks for the address of `target` for the host `id`.
    ///
    /// The result comes from a later call of [`Resolver::poll`]. A target that is an address
    /// and a result in the cache need no lookup.
    pub fn resolve(&mut self, now: Instant, id: HostId, target: &str, family: Family) {
        if let Ok(addr) = target.parse::<IpAddr>() {
            self.ready.push(Resolved::Forward {
                id,
                result: Ok(addr),
            });
            return;
        }
        let key: ForwardKey = (target.into(), family);
        if let Some((result, expires)) = self.forward_cache.get(&key)
            && now < *expires
        {
            self.ready.push(Resolved::Forward {
                id,
                result: result.clone(),
            });
            return;
        }
        if let Some(waiters) = self.forward_waiters.get_mut(&key) {
            waiters.push(id);
            return;
        }
        let job = Job::Forward {
            name: key.0.clone(),
            family,
        };
        self.forward_waiters.insert(key, vec![id]);
        let _ = self.jobs.send(job);
    }

    /// Asks for the name of `addr`. The result comes from a later call of [`Resolver::poll`].
    pub fn reverse(&mut self, now: Instant, addr: IpAddr) {
        if let Some((name, expires)) = self.reverse_cache.get(&addr)
            && now < *expires
        {
            self.ready.push(Resolved::Reverse {
                addr,
                name: name.clone(),
            });
            return;
        }
        if self.reverse_pending.insert(addr, ()).is_none() {
            let _ = self.jobs.send(Job::Reverse(addr));
        }
    }

    /// Adds all results that are available to `out`. The function does not wait.
    pub fn poll(&mut self, now: Instant, out: &mut Vec<Resolved>) {
        out.append(&mut self.ready);
        for done in self.done.try_iter() {
            match done {
                Done::Forward {
                    name,
                    family,
                    result,
                } => {
                    let ttl = if result.is_ok() {
                        self.refresh
                    } else {
                        self.retry
                    };
                    let key = (name, family);
                    let waiters = self.forward_waiters.remove(&key).unwrap_or_default();
                    out.extend(waiters.into_iter().map(|id| Resolved::Forward {
                        id,
                        result: result.clone(),
                    }));
                    self.forward_cache.insert(key, (result, now + ttl));
                }
                Done::Reverse { addr, name } => {
                    self.reverse_pending.remove(&addr);
                    let ttl = if name.is_some() {
                        REVERSE_TTL
                    } else {
                        self.retry
                    };
                    self.reverse_cache.insert(addr, (name.clone(), now + ttl));
                    out.push(Resolved::Reverse { addr, name });
                }
            }
        }
    }

    /// Returns the number of lookups that are in work.
    pub fn pending(&self) -> usize {
        self.forward_waiters.len() + self.reverse_pending.len()
    }
}

fn worker(jobs: &Receiver<Job>, done: &Sender<Done>, lookup: &dyn Lookup) {
    for job in jobs {
        let result = match job {
            Job::Forward { name, family } => {
                let result = lookup
                    .forward(&name)
                    .map_err(Arc::from)
                    .and_then(|addrs| pick(&addrs, family));
                Done::Forward {
                    name,
                    family,
                    result,
                }
            }
            Job::Reverse(addr) => Done::Reverse {
                addr,
                name: lookup.reverse(addr).map(Arc::from),
            },
        };
        if done.send(result).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    const REFRESH: Duration = Duration::from_secs(300);
    const RETRY: Duration = Duration::from_secs(30);

    /// A lookup with a fixed table. It counts the calls.
    #[derive(Clone, Default)]
    struct Table {
        forward: Arc<Mutex<HashMap<String, Vec<IpAddr>>>>,
        forward_calls: Arc<AtomicUsize>,
        reverse_calls: Arc<AtomicUsize>,
    }

    impl Table {
        fn with(entries: &[(&str, &[&str])]) -> Self {
            let table = Table::default();
            for (name, addrs) in entries {
                table.set(name, addrs);
            }
            table
        }

        fn set(&self, name: &str, addrs: &[&str]) {
            let addrs = addrs.iter().map(|a| a.parse().unwrap()).collect();
            self.forward.lock().unwrap().insert(name.to_owned(), addrs);
        }

        fn forward_calls(&self) -> usize {
            self.forward_calls.load(Ordering::SeqCst)
        }
    }

    impl Lookup for Table {
        fn forward(&self, name: &str) -> Result<Vec<IpAddr>, String> {
            self.forward_calls.fetch_add(1, Ordering::SeqCst);
            self.forward
                .lock()
                .unwrap()
                .get(name)
                .cloned()
                .ok_or_else(|| "Name or service not known".to_owned())
        }

        fn reverse(&self, addr: IpAddr) -> Option<String> {
            self.reverse_calls.fetch_add(1, Ordering::SeqCst);
            (addr == "192.0.2.1".parse::<IpAddr>().unwrap())
                .then(|| "fw01.cyberdyne.example".to_owned())
        }
    }

    fn resolver(table: &Table) -> Resolver {
        Resolver::with_lookup(table.clone(), 2, REFRESH, RETRY).unwrap()
    }

    /// Calls `poll` until `n` results are available.
    fn wait(resolver: &mut Resolver, now: Instant, n: usize) -> Vec<Resolved> {
        let mut out = Vec::new();
        let start = Instant::now();
        while out.len() < n {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "no result: {out:?}"
            );
            resolver.poll(now, &mut out);
            thread::sleep(Duration::from_millis(1));
        }
        out
    }

    fn forward(id: u64, result: Result<&str, &str>) -> Resolved {
        Resolved::Forward {
            id: HostId(id),
            result: result.map(|addr| addr.parse().unwrap()).map_err(Arc::from),
        }
    }

    const NAME: &str = "fw01.cyberdyne.example";

    #[test]
    fn forward_lookup() {
        let table = Table::with(&[(NAME, &["192.0.2.1"])]);
        let mut r = resolver(&table);
        let now = Instant::now();
        r.resolve(now, HostId(1), NAME, Family::Any);
        assert_eq!(r.pending(), 1);
        assert_eq!(wait(&mut r, now, 1), [forward(1, Ok("192.0.2.1"))]);
        assert_eq!(r.pending(), 0);
    }

    #[test]
    fn address_literal_needs_no_lookup() {
        let table = Table::default();
        let mut r = resolver(&table);
        let now = Instant::now();
        r.resolve(now, HostId(1), "192.0.2.7", Family::Any);
        r.resolve(now, HostId(2), "2001:db8::7", Family::V4);
        let mut out = Vec::new();
        r.poll(now, &mut out);
        assert_eq!(
            out,
            [forward(1, Ok("192.0.2.7")), forward(2, Ok("2001:db8::7"))]
        );
        assert_eq!(table.forward_calls(), 0);
    }

    #[test]
    fn cache_hit_until_refresh() {
        let table = Table::with(&[(NAME, &["192.0.2.1"])]);
        let mut r = resolver(&table);
        let now = Instant::now();
        r.resolve(now, HostId(1), NAME, Family::Any);
        wait(&mut r, now, 1);

        // The address changes. The cache gives the old address until the refresh time.
        table.set(NAME, &["192.0.2.2"]);
        let later = now + REFRESH - Duration::from_secs(1);
        r.resolve(later, HostId(2), NAME, Family::Any);
        assert_eq!(wait(&mut r, later, 1), [forward(2, Ok("192.0.2.1"))]);
        assert_eq!(table.forward_calls(), 1);

        let expired = now + REFRESH;
        r.resolve(expired, HostId(3), NAME, Family::Any);
        assert_eq!(wait(&mut r, expired, 1), [forward(3, Ok("192.0.2.2"))]);
        assert_eq!(table.forward_calls(), 2);
    }

    #[test]
    fn failure_is_cached_until_retry() {
        let table = Table::default();
        let mut r = resolver(&table);
        let now = Instant::now();
        r.resolve(now, HostId(1), NAME, Family::Any);
        let failed = forward(1, Err("Name or service not known"));
        assert_eq!(wait(&mut r, now, 1), std::slice::from_ref(&failed));

        // The name exists now. Before the retry time the cache gives the failure.
        table.set(NAME, &["192.0.2.1"]);
        let later = now + RETRY - Duration::from_secs(1);
        r.resolve(later, HostId(1), NAME, Family::Any);
        assert_eq!(wait(&mut r, later, 1), [failed]);
        assert_eq!(table.forward_calls(), 1);

        let retry = now + RETRY;
        r.resolve(retry, HostId(1), NAME, Family::Any);
        assert_eq!(wait(&mut r, retry, 1), [forward(1, Ok("192.0.2.1"))]);
        assert_eq!(table.forward_calls(), 2);
    }

    #[test]
    fn family_preference() {
        let table = Table::with(&[
            ("dual.cyberdyne.example", &["2001:db8::1", "192.0.2.1"]),
            ("v6.cyberdyne.example", &["2001:db8::6"]),
            ("v4.cyberdyne.example", &["192.0.2.4"]),
        ]);
        let mut r = resolver(&table);
        let now = Instant::now();
        let cases = [
            (1, "dual.cyberdyne.example", Family::Any, Ok("192.0.2.1")),
            (2, "dual.cyberdyne.example", Family::V4, Ok("192.0.2.1")),
            (3, "dual.cyberdyne.example", Family::V6, Ok("2001:db8::1")),
            (4, "v6.cyberdyne.example", Family::Any, Ok("2001:db8::6")),
            (
                5,
                "v6.cyberdyne.example",
                Family::V4,
                Err("No IPv4 address associated with hostname"),
            ),
            (
                6,
                "v4.cyberdyne.example",
                Family::V6,
                Err("No IPv6 address associated with hostname"),
            ),
        ];
        for (id, name, family, _) in &cases {
            r.resolve(now, HostId(*id), name, *family);
        }
        let mut out = wait(&mut r, now, cases.len());
        out.sort_by_key(|resolved| match resolved {
            Resolved::Forward { id, .. } => id.0,
            Resolved::Reverse { .. } => u64::MAX,
        });
        let expected: Vec<_> = cases
            .iter()
            .map(|(id, _, _, result)| forward(*id, *result))
            .collect();
        assert_eq!(out, expected);
    }

    #[test]
    fn hosts_with_the_same_name_share_one_lookup() {
        let table = Table::with(&[(NAME, &["192.0.2.1"])]);
        let mut r = resolver(&table);
        let now = Instant::now();
        for id in 0..50 {
            r.resolve(now, HostId(id), NAME, Family::Any);
        }
        // A host waits for the lookup that is in work, or gets the result from the cache.
        let out = wait(&mut r, now, 50);
        assert_eq!(out.len(), 50);
        assert!(
            out.iter()
                .all(|resolved| matches!(resolved, Resolved::Forward { result: Ok(_), .. }))
        );
        assert_eq!(table.forward_calls(), 1);
        assert_eq!(r.pending(), 0);
    }

    #[test]
    fn reverse_lookup_and_cache() {
        let table = Table::default();
        let mut r = resolver(&table);
        let now = Instant::now();
        let with_name: IpAddr = "192.0.2.1".parse().unwrap();
        let without_name: IpAddr = "192.0.2.9".parse().unwrap();
        r.reverse(now, with_name);
        r.reverse(now, with_name);
        r.reverse(now, without_name);
        let mut out = wait(&mut r, now, 2);
        out.sort_by_key(|resolved| match resolved {
            Resolved::Reverse { addr, .. } => *addr,
            Resolved::Forward { .. } => unreachable!(),
        });
        assert_eq!(
            out,
            [
                Resolved::Reverse {
                    addr: with_name,
                    name: Some("fw01.cyberdyne.example".into())
                },
                Resolved::Reverse {
                    addr: without_name,
                    name: None
                },
            ]
        );
        assert_eq!(table.reverse_calls.load(Ordering::SeqCst), 2);

        // A name stays for one hour. A missing name stays for the retry time.
        let later = now + RETRY;
        r.reverse(later, with_name);
        r.reverse(later, without_name);
        wait(&mut r, later, 2);
        assert_eq!(table.reverse_calls.load(Ordering::SeqCst), 3);
        let hour = now + REVERSE_TTL;
        r.reverse(hour, with_name);
        wait(&mut r, hour, 1);
        assert_eq!(table.reverse_calls.load(Ordering::SeqCst), 4);
    }

    #[test]
    fn resolver_text_removes_the_library_prefix() {
        assert_eq!(
            resolver_text(&"failed to lookup address information: Name or service not known"),
            "Name or service not known"
        );
        assert_eq!(resolver_text(&"Temporary failure"), "Temporary failure");
    }

    #[test]
    fn system_lookup_resolves_localhost() {
        let addrs = SystemLookup.forward("localhost").unwrap();
        assert!(addrs.iter().all(IpAddr::is_loopback), "{addrs:?}");
        assert!(!addrs.is_empty());
    }

    #[test]
    fn system_lookup_gives_the_resolver_error() {
        // The top-level domain .invalid never resolves (RFC 2606).
        let err = SystemLookup
            .forward("nohost.cyberdyne.invalid")
            .unwrap_err();
        assert!(!err.contains("failed to lookup"), "{err}");
        assert!(!err.is_empty());
    }

    #[test]
    fn system_resolver_with_the_pool() {
        let mut r = Resolver::new(REFRESH, RETRY).unwrap();
        let now = Instant::now();
        r.resolve(now, HostId(1), "localhost", Family::Any);
        let out = wait(&mut r, now, 1);
        let Resolved::Forward {
            result: Ok(addr), ..
        } = &out[0]
        else {
            panic!("{out:?}");
        };
        assert!(addr.is_loopback());
    }
}
