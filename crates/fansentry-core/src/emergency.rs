use crate::Reading;
use std::time::Duration;

/// The G15 5515 reached 98 degrees twice in 15,000 readings, for one reading each time. Staying
/// there means that nothing else worked.
const HOT_C: u8 = 98;
const HOT_FOR: Duration = Duration::from_secs(10);
/// Down to this, a countdown for the heat ends by itself.
const SAFE_C: u8 = 94;
/// A fan at 0 RPM with the laptop this warm. By `STILL_FOR`, Balanced and G-Mode were both tried.
const STILL_C: u8 = 75;
const STILL_COOL_C: u8 = 70;
const STILL_FOR: Duration = Duration::from_secs(45);
/// Time to cancel.
const COUNTDOWN: Duration = Duration::from_secs(60);
/// After the person canceled, or Windows did not hibernate, how long until it counts again.
const QUIET: Duration = Duration::from_secs(600);

/// Last resort: decides when the laptop must hibernate, which keeps everything that is open. It
/// only counts. Without a reading nothing is known, so it neither gives up nor gets to the end.
#[derive(Debug, Default)]
pub struct Emergency {
    hot_since: Option<Duration>,
    /// For the CPU fan and the graphics card fan.
    still_since: [Option<Duration>; 2],
    counting: Option<Duration>,
    quiet_until: Duration,
}

impl Emergency {
    /// Seconds left to hibernate, if it is counting. Zero comes only once, and means now.
    pub fn observe(&mut self, now: Duration, reading: &Reading, allowed: bool) -> Option<u8> {
        let hottest = reading.cpu_c.max(reading.gpu_c);
        let counting = self.counting.is_some();
        if let Some(c) = reading.cpu_c {
            if c >= HOT_C {
                self.hot_since.get_or_insert(now);
            } else if !counting || c <= SAFE_C {
                self.hot_since = None;
            }
        }
        for (since, rpm) in self.still_since.iter_mut().zip(reading.fans()) {
            let limit = if since.is_some() {
                STILL_COOL_C + 1
            } else {
                STILL_C
            };
            match (hottest, rpm) {
                (Some(c), _) if c < limit => *since = None,
                (_, Some(1..)) => *since = None,
                (Some(_), Some(0)) => {
                    since.get_or_insert(now);
                }
                _ => {}
            }
        }
        let lasted = |since: Option<Duration>, wait| {
            since.is_some_and(|began| now.saturating_sub(began) >= wait)
        };
        let danger = lasted(self.hot_since, HOT_FOR)
            || self
                .still_since
                .iter()
                .any(|since| lasted(*since, STILL_FOR));
        if !allowed || !danger || now < self.quiet_until {
            self.counting = None;
            return None;
        }
        let began = *self.counting.get_or_insert(now);
        let left = COUNTDOWN
            .saturating_sub(now.saturating_sub(began))
            .as_secs() as u8;
        let confirmed = reading.cpu_c.is_some_and(|c| c >= HOT_C) || reading.fan_stopped();
        if left == 0 && confirmed {
            self.cancel(now);
            return Some(0);
        }
        Some(left.max(1))
    }

    pub fn cancel(&mut self, now: Duration) {
        (self.counting, self.quiet_until) = (None, now + QUIET);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(cpu_c: u8, cpu_rpm: u16, gpu_rpm: u16) -> Reading {
        Reading {
            cpu_c: Some(cpu_c),
            cpu_rpm: Some(cpu_rpm),
            gpu_rpm: Some(gpu_rpm),
            ..Reading::default()
        }
    }

    /// Seconds of the range in which it counts, and those in which it hibernates.
    fn feed(e: &mut Emergency, range: std::ops::Range<u64>, r: &Reading) -> (Vec<u64>, Vec<u64>) {
        let (mut counts, mut ends) = (Vec::new(), Vec::new());
        for n in range {
            match e.observe(Duration::from_secs(n), r, true) {
                Some(0) => ends.push(n),
                Some(_) => counts.push(n),
                None => {}
            }
        }
        (counts, ends)
    }

    #[test]
    fn heat_that_does_not_go_away_hibernates_once() {
        let mut e = Emergency::default();
        assert_eq!(
            feed(&mut e, 0..100, &at(97, 5_000, 4_700)),
            (vec![], vec![])
        );
        let (counts, ends) = feed(&mut e, 100..700, &at(98, 5_000, 4_700));
        assert_eq!((counts[0], counts.len(), ends), (110, 60, vec![170]));
        // If the laptop is still on after a while, it counts again.
        let (counts, _) = feed(&mut e, 700..780, &at(98, 5_000, 4_700));
        assert_eq!(counts[0], 770);
    }

    #[test]
    fn a_stopped_fan_hibernates_after_the_other_tries() {
        for stopped in [at(80, 0, 3_000), at(80, 3_000, 0)] {
            let mut e = Emergency::default();
            let (counts, ends) = feed(&mut e, 0..200, &stopped);
            assert_eq!((counts[0], ends), (45, vec![105]));
        }
        let mut e = Emergency::default();
        assert_eq!(feed(&mut e, 0..300, &at(74, 0, 0)), (vec![], vec![]));
    }

    #[test]
    fn it_ends_when_the_danger_does_or_the_person_cancels() {
        let mut e = Emergency::default();
        feed(&mut e, 0..60, &at(80, 0, 0));
        assert_eq!(
            e.observe(Duration::from_secs(60), &at(80, 5_000, 4_700), true),
            None
        );
        feed(&mut e, 100..130, &at(99, 5_000, 4_700));
        // Near the limit it goes on. Cooler, it ends.
        assert!(e
            .observe(Duration::from_secs(130), &at(96, 5_000, 4_700), true)
            .is_some());
        assert_eq!(
            e.observe(Duration::from_secs(131), &at(94, 5_000, 4_700), true),
            None
        );
        feed(&mut e, 200..230, &at(99, 5_000, 4_700));
        e.cancel(Duration::from_secs(230));
        assert_eq!(
            feed(&mut e, 230..830, &at(99, 5_000, 4_700)),
            (vec![], vec![])
        );
    }

    #[test]
    fn without_a_reading_or_permission_it_never_hibernates() {
        let mut e = Emergency::default();
        feed(&mut e, 0..60, &at(80, 0, 0));
        let (counts, ends) = feed(&mut e, 60..300, &Reading::default());
        assert_eq!((counts.len(), ends), (240, vec![]));
        assert_eq!(
            e.observe(Duration::from_secs(301), &at(80, 0, 0), true),
            Some(0)
        );
        let mut e = Emergency::default();
        for n in 0..300 {
            assert_eq!(
                e.observe(Duration::from_secs(n), &at(99, 0, 0), false),
                None
            );
        }
    }
}
