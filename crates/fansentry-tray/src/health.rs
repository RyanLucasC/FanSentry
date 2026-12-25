//! Once a minute, notes how hot the CPU is for the work it does, to notice dust over the weeks.
//! On a thread of its own, so that the counters of Windows never hold the readings.

use fansentry_core::mode::Mode;
use fansentry_core::monitor::Snapshot;
use fansentry_core::{health, mark_told, HealthLog, Minute, State};
use fansentry_ui::usage::Meter;
use fansentry_wmi::{health_path, local_timestamp};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

const EVERY: Duration = Duration::from_secs(2);
const MINUTE: Duration = Duration::from_secs(60);
/// A minute that took longer than this had the laptop asleep in it.
const TOO_LONG: Duration = Duration::from_secs(75);
/// Minutes between two writes.
const SAVE: u32 = 20;
/// A busier graphics card heats the CPU through the shared heat pipes.
const IDLE_GPU: u8 = 20;

pub struct HealthWatch {
    stop: Sender<()>,
    thread: JoinHandle<()>,
}

impl HealthWatch {
    /// `on_hotter` says that the laptop runs hotter than it used to.
    pub fn start(
        snapshot: Arc<Mutex<Snapshot>>,
        on_hotter: impl Fn() + Send + 'static,
    ) -> HealthWatch {
        let (stop, stopped) = channel();
        let thread = thread::spawn(move || {
            let Some(path) = health_path() else {
                return;
            };
            let (mut log, mut meter) = (HealthLog::default(), Meter::new());
            let (mut since, mut readings, mut minutes) = (Instant::now(), Vec::new(), 0u32);
            while let Err(RecvTimeoutError::Timeout) = stopped.recv_timeout(EVERY) {
                readings.push(look(
                    &snapshot.lock().unwrap_or_else(PoisonError::into_inner),
                ));
                if since.elapsed() < MINUTE {
                    continue;
                }
                // Read every time: it measures what happened since the last one.
                let usage = meter.read();
                let steady = since.elapsed() < TOO_LONG
                    && usage.gpu.is_some_and(|v| v < IDLE_GPU)
                    && plugged_in();
                if let (true, Some((mode, cpu_c)), Some(cpu_use)) =
                    (steady, average(&readings), usage.cpu)
                {
                    log.add(
                        &local_timestamp(),
                        Minute {
                            mode,
                            cpu_use,
                            cpu_c,
                        },
                    );
                }
                readings.clear();
                since = Instant::now();
                minutes += 1;
                if minutes % SAVE == 0 {
                    let _ = log.save(&path);
                    let now = local_timestamp();
                    // Without the note that it was told, it would be said again and again.
                    if health(&path, &now).1 && mark_told(&path, &now).is_ok() {
                        on_hotter();
                    }
                }
            }
            let _ = log.save(&path);
        });
        HealthWatch { stop, thread }
    }

    pub fn finish(self) {
        let _ = self.stop.send(());
        let limit = Instant::now() + Duration::from_millis(500);
        while !self.thread.is_finished() && Instant::now() < limit {
            thread::sleep(Duration::from_millis(20));
        }
    }
}

fn look(snapshot: &Snapshot) -> Option<(Mode, u8)> {
    if snapshot.state != State::Normal {
        return None;
    }
    Some((Mode::shown_by(&snapshot.reading)?, snapshot.reading.cpu_c?))
}

/// Mode and average temperature of a whole minute. A failed reading or a change of mode spoils it.
fn average(readings: &[Option<(Mode, u8)>]) -> Option<(Mode, u8)> {
    let mode = (*readings.first()?)?.0;
    let mut sum = 0;
    for reading in readings {
        let (other, cpu_c) = (*reading)?;
        if other != mode {
            return None;
        }
        sum += u32::from(cpu_c);
    }
    let count = readings.len() as u32;
    Some((mode, ((sum + count / 2) / count) as u8))
}

/// On battery the CPU does less in the same time.
fn plugged_in() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: writes to a live local variable.
    unsafe { GetSystemPowerStatus(&mut status) }.is_ok() && status.ACLineStatus == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_minute_in_one_mode_counts() {
        let b = |c| Some((Mode::Balanced, c));
        assert_eq!(average(&[b(60), b(61), b(63)]), b(61));
        assert_eq!(average(&[b(60), None, b(63)]), None);
        assert_eq!(average(&[b(60), Some((Mode::GMode, 60))]), None);
        assert_eq!(average(&[]), None);
    }
}
