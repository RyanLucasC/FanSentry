//! FanSentry's plain rules. This crate never touches the hardware.

mod detector;
mod history;
mod language;
pub mod monitor;
mod query;
mod reading;

pub use detector::{Detector, Limits, State};
pub use history::{recent, History};
pub use language::{tr, Language};
pub use query::{Query, ReadError, Source};
pub use reading::{max_speed, Inventory, Profile, Reading, CPU_FAN, GPU_FAN};

/// FanSentry's version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
