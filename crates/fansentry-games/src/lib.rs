//! Per-game profiles and the Windows power mode.
//!
//! It never touches the games themselves: it only asks Windows which window is in front and
//! which file that process was started from, with the most limited access right there is.

mod apps;
mod power;
mod registry;
mod rules;
mod system;
mod watcher;

pub use apps::{command_center_running, foreground_program, is_running, running_apps, RunningApp};
pub use power::{
    enter_power, leave_power, power_mode, set_power_mode, PowerMode, PowerSource, Restore,
};
pub use rules::{load_rules, save_rules, GameRule, Rules, MAX_RULES, MAX_SCENE};
pub use watcher::{Change, Watcher};
