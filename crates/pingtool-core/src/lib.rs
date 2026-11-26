//! Engine of pingtool: ICMP echo for many hosts.
//!
//! This crate has no GUI dependency. The GUI and the CLI use the same engine.

pub mod backend;
pub mod clock;
pub mod config;
pub mod events;
pub mod hostfile;
pub mod model;
pub mod packet;
pub mod resolver;
pub mod scheduler;
pub mod snapshot;
pub mod state;
pub mod stats;
pub mod target;
