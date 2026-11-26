//! State-change events and the CSV writer.

use std::sync::Arc;
use std::time::SystemTime;

use crate::model::HostId;
use crate::state::State;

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
