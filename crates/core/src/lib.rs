//! Core of the system monitor widget: metric collectors, the sampler loop and
//! the pure math behind every number on screen.
//!
//! * [`collector`] – the `Collector` trait and readings.
//! * [`sampler`] – one tokio loop, per-collector scheduling and back-off,
//!   one batched [`snapshot::Snapshot`] per tick.
//! * [`collectors`] – real CPU / GPU / RAM / network / latency / disk sources
//!   (Windows APIs behind `cfg(windows)`, stubs elsewhere).
//! * Pure helpers: [`rate`], [`rtt`], [`units`], [`bands`], [`backoff`],
//!   [`gpu_math`], [`adapter`].

pub mod adapter;
pub mod backoff;
pub mod bands;
pub mod collector;
pub mod collectors;
pub mod fake;
pub mod gpu_math;
pub mod rate;
pub mod rtt;
pub mod sampler;
pub mod snapshot;
pub mod units;

pub use collector::{Collector, CollectorError, Reading};
pub use sampler::{Command, Sampler};
pub use snapshot::{Snapshot, SNAPSHOT_EVENT};
