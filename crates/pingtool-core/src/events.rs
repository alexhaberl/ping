//! State-change events and the CSV writer.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};

use crossbeam_channel::{Sender, unbounded};

use crate::format;
use crate::model::HostId;
use crate::state::State;

/// The header line of an events file.
pub const CSV_HEADER: [&str; 6] = ["time", "id", "target", "from", "to", "reason"];

/// Number of events that the engine keeps for the snapshot.
pub const EVENTS_MAX: usize = 1000;

/// A state change of one host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// Number of the event. The engine counts from 1 and never uses a number again.
    pub seq: u64,
    /// Wall-clock time of the change.
    pub time: SystemTime,
    /// The host.
    pub id: HostId,
    /// The target text of the host.
    pub target: Arc<str>,
    /// The state before the change.
    pub from: State,
    /// The state after the change.
    pub to: State,
    /// The detail for the new state, for example "no reply".
    pub reason: Option<Arc<str>>,
}

/// Returns the name of the events file for `time` with the UTC offset `offset` in seconds:
/// `events-YYYY-MM-DD.csv` with the local date.
pub fn file_name(time: SystemTime, offset: i64) -> String {
    let (year, month, day) = format::local_date(time, offset);
    format!("events-{year:04}-{month:02}-{day:02}.csv")
}

/// The fields of one line of an events file.
pub fn csv_fields(event: &Event, offset: i64) -> [String; 6] {
    [
        format::rfc3339_with_offset(event.time, offset),
        event.id.to_string(),
        event.target.to_string(),
        event.from.to_string(),
        event.to.to_string(),
        event.reason.as_deref().unwrap_or("").to_owned(),
    ]
}

/// Appends events to the events file of their local date.
pub struct CsvLog {
    dir: PathBuf,
    current: Option<(String, csv::Writer<File>)>,
}

impl CsvLog {
    /// Returns a log that writes into `dir`. The directory is made at the first event.
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
            current: None,
        }
    }

    /// Appends `event` to the file of its local date for the UTC offset `offset`.
    ///
    /// A new file starts with the header line. At the first event after local midnight,
    /// the log changes to the file of the new date.
    pub fn append(&mut self, event: &Event, offset: i64) -> io::Result<()> {
        let name = file_name(event.time, offset);
        if self
            .current
            .as_ref()
            .is_none_or(|(current, _)| *current != name)
        {
            fs::create_dir_all(&self.dir)?;
            let path = self.dir.join(&name);
            let file = OpenOptions::new().create(true).append(true).open(&path)?;
            let empty = file.metadata()?.len() == 0;
            let mut writer = csv::WriterBuilder::new().from_writer(file);
            if empty {
                writer.write_record(CSV_HEADER)?;
            }
            self.current = Some((name, writer));
        }
        let (_, writer) = self.current.as_mut().expect("set above");
        writer.write_record(csv_fields(event, offset))?;
        // A reader of the file sees each event at once.
        writer.flush()
    }
}

/// A thread that writes events to the events files, so that the engine never waits for
/// the disk.
pub struct EventWriter {
    sender: Option<Sender<Event>>,
    thread: Option<JoinHandle<()>>,
}

impl EventWriter {
    /// Starts the writer thread for the directory `dir`.
    pub fn start(dir: &Path) -> io::Result<Self> {
        let (sender, receiver) = unbounded::<Event>();
        let mut log = CsvLog::new(dir);
        let thread = thread::Builder::new()
            .name("events".to_owned())
            .spawn(move || {
                let mut failed = false;
                for event in receiver {
                    let secs = event
                        .time
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs() as i64;
                    match log.append(&event, format::utc_offset_s(secs)) {
                        Ok(()) => failed = false,
                        // Log the first error of a series, not each event.
                        Err(err) if !failed => {
                            failed = true;
                            tracing::error!(error = %err, "The event was not written to the events file");
                        }
                        Err(_) => {}
                    }
                }
            })?;
        Ok(Self {
            sender: Some(sender),
            thread: Some(thread),
        })
    }

    /// Queues an event for the file. The call does not wait for the disk.
    pub fn write(&self, event: &Event) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(event.clone());
        }
    }
}

impl Drop for EventWriter {
    /// Writes the queued events and stops the thread.
    fn drop(&mut self) {
        self.sender.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("pingtool-events-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn event(secs: u64, from: State, to: State, reason: Option<&str>) -> Event {
        Event {
            seq: 0,
            time: UNIX_EPOCH + Duration::from_secs(secs) + Duration::from_millis(204),
            id: HostId(7),
            target: "fw01.cyberdyne.example".into(),
            from,
            to,
            reason: reason.map(Arc::from),
        }
    }

    #[test]
    fn file_name_has_the_local_date() {
        let at = UNIX_EPOCH + Duration::from_secs(1_795_735_800); // 2026-11-26T23:30:00Z
        assert_eq!(file_name(at, 0), "events-2026-11-26.csv");
        assert_eq!(file_name(at, 3600), "events-2026-11-27.csv");
        assert_eq!(file_name(at, -12 * 3600), "events-2026-11-26.csv");
    }

    #[test]
    fn log_writes_a_header_and_rolls_over_at_local_midnight() {
        let dir = temp_dir("rollover");
        let mut log = CsvLog::new(&dir);
        let offset = 3600;
        // 22:59:59 UTC is 23:59:59 at +01:00. 23:00:00 UTC is 00:00:00 of the next day.
        let before = 1_795_733_999;
        log.append(
            &event(before, State::Up, State::Down, Some("no reply")),
            offset,
        )
        .unwrap();
        log.append(&event(before + 1, State::Down, State::Up, None), offset)
            .unwrap();
        let first = fs::read_to_string(dir.join("events-2026-11-26.csv")).unwrap();
        let second = fs::read_to_string(dir.join("events-2026-11-27.csv")).unwrap();
        assert_eq!(
            first,
            "time,id,target,from,to,reason\n\
             2026-11-26T23:59:59.204+01:00,7,fw01.cyberdyne.example,UP,DOWN,no reply\n"
        );
        assert_eq!(
            second,
            "time,id,target,from,to,reason\n\
             2026-11-27T00:00:00.204+01:00,7,fw01.cyberdyne.example,DOWN,UP,\n"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn log_appends_to_an_existing_file_without_a_second_header() {
        let dir = temp_dir("append");
        let at = 1_795_698_191;
        CsvLog::new(&dir)
            .append(&event(at, State::Pending, State::Up, None), 0)
            .unwrap();
        CsvLog::new(&dir)
            .append(&event(at + 5, State::Up, State::Paused, None), 0)
            .unwrap();
        let text = fs::read_to_string(dir.join("events-2026-11-26.csv")).unwrap();
        assert_eq!(text.matches("time,id,target").count(), 1);
        assert_eq!(text.lines().count(), 3);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reason_with_a_comma_is_quoted() {
        let dir = temp_dir("quote");
        let mut log = CsvLog::new(&dir);
        log.append(
            &event(1_795_698_191, State::Up, State::Down, Some("a, b")),
            0,
        )
        .unwrap();
        let text = fs::read_to_string(dir.join("events-2026-11-26.csv")).unwrap();
        assert!(text.ends_with(",UP,DOWN,\"a, b\"\n"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn writer_thread_writes_all_events_before_the_end() {
        let dir = temp_dir("thread");
        let writer = EventWriter::start(&dir).unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        for _ in 0..100 {
            writer.write(&event(now, State::Up, State::Down, None));
        }
        drop(writer);
        let total: usize = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| {
                fs::read_to_string(entry.unwrap().path())
                    .unwrap()
                    .lines()
                    .count()
                    - 1
            })
            .sum();
        assert_eq!(total, 100);
        let _ = fs::remove_dir_all(&dir);
    }
}
