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
    pub failures_in_a_row: u32,
    /// Time without observing (laptop asleep) that restarts the count.
    pub gap: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            cpu_hot_c: 85,
            cpu_cool_c: 80,
            min_speed: 3_000,
            min_speed_quiet: 3_000,
            wait: Duration::from_secs(20),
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
    /// Unknown: several readings in a row failed.
    NoReading,
}

/// Only observes and warns. It fixes nothing.
#[derive(Debug, Default)]
pub struct Detector {
    limits: Limits,
    suspected_since: Option<Duration>,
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
            ..Limits::default()
        })
    }

    /// `now` is the time since monitoring began.
    pub fn observe(&mut self, now: Duration, reading: &Reading) -> State {
        if self
            .last
            .is_some_and(|u| now.saturating_sub(u) > self.limits.gap)
        {
            self.suspected_since = None;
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
            && self.seen.is_some_and(|t| self.state(t) != State::Stuck)
        {
            self.suspected_since = None;
        }
        self.seen = Some(now);
        self.failures = 0;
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
        self.state(now)
    }

    fn state(&self, now: Duration) -> State {
        match self.suspected_since {
            None => State::Normal,
            Some(began) if now.saturating_sub(began) >= self.limits.wait => State::Stuck,
            Some(_) => State::Suspected,
        }
    }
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
