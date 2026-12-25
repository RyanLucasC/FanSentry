use crate::{Inventory, Profile, Reading};
use std::time::Duration;

/// Values measured on the G15 5515. Other models change `min_speed` (see `Inventory`).
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub cpu_hot_c: u8,
    /// Once suspected, only cooling down to this clears it. Otherwise hovering near the limit would hide the problem.
    pub cpu_cool_c: u8,
    pub min_speed: u16,
    /// Same, while the profile asks for a slow fan.
    pub min_speed_quiet: u16,
    pub wait: Duration,
    /// A fan at 0 RPM is a problem well before the CPU is that hot. `None` on models where nobody
    /// measured at what temperature the fan starts.
    pub stopped: Option<Stopped>,
    pub failures_in_a_row: u32,
    /// Time without observing (laptop asleep) that restarts the count.
    pub gap: Duration,
}

/// Limits for a fan that does not turn at all.
#[derive(Debug, Clone, Copy)]
pub struct Stopped {
    pub cpu_hot_c: u8,
    pub cpu_cool_c: u8,
    pub wait: Duration,
}

/// The G15 5515 left both fans at 0 RPM for almost 3 minutes, twice, right after being turned on.
/// The CPU went from 65 to 91 degrees. In the 14,000 readings of that day these limits match only
/// those two times.
const STOPPED: Stopped = Stopped {
    cpu_hot_c: 75,
    cpu_cool_c: 70,
    wait: Duration::from_secs(10),
};

impl Default for Limits {
    fn default() -> Self {
        Limits {
            cpu_hot_c: 85,
            cpu_cool_c: 80,
            min_speed: 3_000,
            min_speed_quiet: 3_000,
            wait: Duration::from_secs(20),
            stopped: Some(STOPPED),
            failures_in_a_row: 3,
            gap: Duration::from_secs(90),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Normal,
    /// Hot CPU with a slow fan, still within the waiting time.
    Suspected,
    /// It stayed that way for the whole wait.
    Stuck,
    /// The graphics card fan is at 0 RPM with the laptop warm, and the CPU fan seems fine.
    GpuFanStopped,
    /// Unknown: several readings in a row failed.
    NoReading,
}

impl State {
    /// Is a fan failing?
    pub fn is_alert(self) -> bool {
        matches!(self, State::Stuck | State::GpuFanStopped)
    }
}

/// Only observes and warns. It fixes nothing.
#[derive(Debug, Default)]
pub struct Detector {
    limits: Limits,
    suspected_since: Option<Duration>,
    stopped_since: Option<Duration>,
    /// Same, for the graphics card fan. In 15,000 readings it never went below 1,900 RPM while the
    /// CPU fan was turning: heat pipes join the two, so it always turns.
    gpu_stopped_since: Option<Duration>,
    last: Option<Duration>,
    /// Last time with numbers.
    seen: Option<Duration>,
    failures: u32,
}

impl Detector {
    pub fn new(limits: Limits) -> Detector {
        Detector {
            limits,
            ..Detector::default()
        }
    }

    /// For the fan of a given laptop.
    pub fn for_laptop(inventory: &Inventory) -> Detector {
        Detector::new(Limits {
            min_speed: inventory.slow_cpu_rpm,
            min_speed_quiet: inventory.quiet_cpu_rpm,
            stopped: inventory.measured.then_some(STOPPED),
            ..Limits::default()
        })
    }

    /// `now` is the time since monitoring began.
    pub fn observe(&mut self, now: Duration, reading: &Reading) -> State {
        if self
            .last
            .is_some_and(|u| now.saturating_sub(u) > self.limits.gap)
        {
            self.forget();
            self.failures = 0;
        }
        self.last = Some(now);
        let (Some(temperature), Some(speed)) = (reading.cpu_c, reading.cpu_rpm) else {
            // A single failure does not clear the suspicion: the problem may still be there.
            self.failures += 1;
            return if self.failures >= self.limits.failures_in_a_row {
                State::NoReading
            } else {
                self.state(now)
            };
        };
        // After a blind period, one reading is not enough to say the fan stayed slow all along.
        if self.failures >= self.limits.failures_in_a_row
            && self.seen.is_some_and(|t| !self.state(t).is_alert())
        {
            self.forget();
        }
        self.seen = Some(now);
        self.failures = 0;
        // It turns again after an alert: the time stopped does not count against a fan that is still
        // speeding up. A fan that keeps stopping and starting gets no such pardon.
        if speed > 0 && self.stopped_long(now) {
            self.suspected_since = None;
        }
        let hot = if self.suspected_since.is_some() {
            self.limits.cpu_cool_c
        } else {
            self.limits.cpu_hot_c
        };
        let slow = match reading.profile {
            Some(Profile::Quiet | Profile::Cool | Profile::LowPower | Profile::Custom) => {
                self.limits.min_speed_quiet
            }
            _ => self.limits.min_speed,
        };
        if temperature >= hot && speed < slow {
            self.suspected_since.get_or_insert(now);
        } else {
            self.suspected_since = None;
        }
        let still = self.limits.stopped.is_some_and(|l| {
            let hot = if self.stopped_since.is_some() {
                l.cpu_cool_c
            } else {
                l.cpu_hot_c
            };
            speed == 0 && temperature >= hot
        });
        if still {
            self.stopped_since.get_or_insert(now);
        } else {
            self.stopped_since = None;
        }
        let hottest = temperature.max(reading.gpu_c.unwrap_or(0));
        let gpu_still = self.limits.stopped.is_some_and(|l| {
            let hot = if self.gpu_stopped_since.is_some() {
                l.cpu_cool_c
            } else {
                l.cpu_hot_c
            };
            hottest >= hot
        });
        match reading.gpu_rpm {
            Some(0) if gpu_still => {
                self.gpu_stopped_since.get_or_insert(now);
            }
            // Its speed is not known yet.
            None if gpu_still && !reading.no_gpu_fan => {}
            _ => self.gpu_stopped_since = None,
        }
        self.state(now)
    }

    fn forget(&mut self) {
        (self.suspected_since, self.stopped_since) = (None, None);
        self.gpu_stopped_since = None;
    }

    /// At 0 RPM for the whole wait.
    fn stopped_long(&self, now: Duration) -> bool {
        self.limits
            .stopped
            .is_some_and(|l| lasted(self.stopped_since, now, l.wait))
    }

    fn state(&self, now: Duration) -> State {
        if lasted(self.suspected_since, now, self.limits.wait) || self.stopped_long(now) {
            State::Stuck
        } else if self
            .limits
            .stopped
            .is_some_and(|l| lasted(self.gpu_stopped_since, now, l.wait))
        {
            State::GpuFanStopped
        } else if self.suspected_since.is_some() || self.stopped_since.is_some() {
            State::Suspected
        } else {
            State::Normal
        }
    }
}

fn lasted(since: Option<Duration>, now: Duration, wait: Duration) -> bool {
    since.is_some_and(|began| now.saturating_sub(began) >= wait)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(c: u8, rpm: u16) -> Reading {
        Reading {
            cpu_c: Some(c),
            cpu_rpm: Some(rpm),
            ..Reading::default()
        }
    }
    const fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn alerts_only_after_the_wait() {
        let mut d = Detector::default();
        assert_eq!(d.observe(s(0), &reading(91, 2_800)), State::Suspected);
        assert_eq!(d.observe(s(19), &reading(91, 2_800)), State::Suspected);
        assert_eq!(d.observe(s(20), &reading(91, 2_800)), State::Stuck);
        assert_eq!(d.observe(s(22), &reading(82, 5_000)), State::Normal);
    }

    #[test]
    fn respects_the_exact_limits() {
        let mut d = Detector::default();
        assert_eq!(d.observe(s(0), &reading(84, 2_800)), State::Normal);
        assert_eq!(d.observe(s(1), &reading(85, 3_000)), State::Normal);
        assert_eq!(d.observe(s(2), &reading(85, 2_999)), State::Suspected);
    }

    #[test]
    fn recovery_restarts_the_count() {
        let mut d = Detector::default();
        d.observe(s(0), &reading(91, 2_800));
        d.observe(s(15), &reading(91, 3_200));
        assert_eq!(d.observe(s(25), &reading(91, 2_800)), State::Suspected);
    }

    #[test]
    fn stopped_fan_is_normal_when_cool() {
        let mut d = Detector::default();
        for t in 0..100 {
            assert_eq!(d.observe(s(t), &reading(45, 0)), State::Normal);
        }
    }

    #[test]
    fn a_stopped_fan_alerts_sooner() {
        let mut d = Detector::default();
        assert_eq!(d.observe(s(0), &reading(74, 0)), State::Normal);
        assert_eq!(d.observe(s(2), &reading(75, 0)), State::Suspected);
        assert_eq!(d.observe(s(10), &reading(71, 0)), State::Suspected);
        assert_eq!(d.observe(s(12), &reading(70, 0)), State::Stuck);
        // It turns again, or the CPU cooled down.
        assert_eq!(d.observe(s(14), &reading(76, 2_000)), State::Normal);
        assert_eq!(d.observe(s(16), &reading(76, 0)), State::Suspected);
        assert_eq!(d.observe(s(18), &reading(69, 0)), State::Normal);
    }

    #[test]
    fn a_stopped_graphics_card_fan_alerts_too() {
        let l = |c, gpu_c, gpu_rpm| Reading {
            gpu_c: Some(gpu_c),
            gpu_rpm,
            ..reading(c, 3_500)
        };
        let mut d = Detector::default();
        assert_eq!(d.observe(s(0), &l(74, 60, Some(0))), State::Normal);
        // Either of the two heats up the same heat pipes.
        d.observe(s(2), &l(60, 75, Some(0)));
        d.observe(s(8), &l(76, 60, None));
        assert_eq!(d.observe(s(12), &l(71, 60, Some(0))), State::GpuFanStopped);
        assert_eq!(d.observe(s(14), &l(76, 60, Some(1_900))), State::Normal);
        // The CPU fan matters more.
        for t in 20..=30 {
            d.observe(
                s(t),
                &Reading {
                    cpu_rpm: Some(0),
                    ..l(80, 60, Some(0))
                },
            );
        }
        assert_eq!(d.state(s(30)), State::Stuck);
    }

    #[test]
    fn a_fan_that_turns_again_gets_time_to_speed_up() {
        let mut d = Detector::default();
        d.observe(s(0), &reading(91, 0));
        assert_eq!(d.observe(s(30), &reading(91, 0)), State::Stuck);
        assert_eq!(d.observe(s(32), &reading(90, 2_000)), State::Suspected);
        assert_eq!(d.observe(s(52), &reading(90, 2_000)), State::Stuck);
    }

    #[test]
    fn a_fan_that_keeps_stopping_and_starting_alerts() {
        let mut d = Detector::default();
        for t in 0..10 {
            let rpm = if t % 3 == 2 { 2_000 } else { 0 };
            assert_eq!(d.observe(s(t * 2), &reading(95, rpm)), State::Suspected);
        }
        assert_eq!(d.observe(s(20), &reading(95, 2_000)), State::Stuck);
    }

    #[test]
    fn without_measured_limits_a_stopped_fan_waits_for_the_heat() {
        let mut d = Detector::new(Limits {
            stopped: None,
            ..Limits::default()
        });
        for t in 0..60 {
            assert_eq!(d.observe(s(t), &reading(80, 0)), State::Normal);
        }
        d.observe(s(60), &reading(86, 0));
        assert_eq!(d.observe(s(80), &reading(86, 0)), State::Stuck);
    }

    #[test]
    fn single_failure_keeps_the_suspicion() {
        let mut d = Detector::default();
        d.observe(s(0), &reading(91, 2_800));
        assert_eq!(d.observe(s(10), &Reading::default()), State::Suspected);
        assert_eq!(d.observe(s(20), &reading(91, 2_800)), State::Stuck);
    }

    #[test]
    fn a_blind_period_restarts_the_count_but_keeps_an_alert() {
        for (seen, after) in [(0, State::Suspected), (20, State::Stuck)] {
            let mut d = Detector::default();
            d.observe(s(0), &reading(91, 2_800));
            d.observe(s(seen), &reading(91, 2_800));
            for t in 1..=3 {
                d.observe(s(seen + t), &Reading::default());
            }
            assert_eq!(d.observe(s(seen + 60), &reading(91, 2_800)), after);
        }
    }

    #[test]
    fn repeated_failures_raise_an_alert() {
        let mut d = Detector::default();
        assert_eq!(d.observe(s(0), &Reading::default()), State::Normal);
        assert_eq!(d.observe(s(2), &Reading::default()), State::Normal);
        assert_eq!(d.observe(s(4), &Reading::default()), State::NoReading);
    }

    #[test]
    fn hovering_near_the_limit_does_not_hide_a_stuck_fan() {
        let mut d = Detector::default();
        let l = |c| Reading {
            cpu_c: Some(c),
            cpu_rpm: Some(2_800),
            ..Reading::default()
        };
        let mut end = State::Normal;
        for i in 0..=12u64 {
            end = d.observe(
                Duration::from_secs(i * 2),
                &l(if i % 2 == 0 { 86 } else { 83 }),
            );
        }
        assert_eq!(end, State::Stuck);
        assert_eq!(d.observe(Duration::from_secs(26), &l(79)), State::Normal);
    }

    #[test]
    fn sleeping_time_does_not_count() {
        let mut d = Detector::default();
        let l = Reading {
            cpu_c: Some(90),
            cpu_rpm: Some(2_800),
            ..Reading::default()
        };
        assert_eq!(d.observe(Duration::from_secs(0), &l), State::Suspected);
        assert_eq!(d.observe(Duration::from_secs(3_600), &l), State::Suspected);
        assert_eq!(d.observe(Duration::from_secs(3_620), &l), State::Stuck);
    }
}
