//! Backend trait and backend events. A backend sends probes and receives replies.

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(windows)]
pub mod windows;
