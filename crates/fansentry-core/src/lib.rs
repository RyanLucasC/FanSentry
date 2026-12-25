//! FanSentry's plain rules. This crate never touches the hardware.

mod detector;
mod emergency;
mod health;
mod heat;
mod history;
mod language;
pub mod mode;
pub mod monitor;
mod query;
mod reading;
mod settings;
mod unit;

pub use detector::{Detector, Limits, State};
pub use emergency::Emergency;
pub use health::{health, mark_cleaned, mark_told, Health, HealthLog, Minute, FIRST_DAYS};
pub use heat::HeatWarning;
pub use history::{each_since, recent, History};
pub use language::{tr, Language};
pub use query::{Query, ReadError, Source};
pub use reading::{is_measured, max_speed, Inventory, Profile, Reading, CPU_FAN, GPU_FAN};
pub use settings::{Theme, HEAT_LIMITS};

/// FanSentry's version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub use unit::{temperature, Unit};
