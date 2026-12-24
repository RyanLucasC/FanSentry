use std::time::Duration;

/// A peak shorter than this is normal and does not deserve a warning.
const LASTING: Duration = Duration::from_secs(10);
/// Cooling this much below the limit ends the warning. Otherwise it would flicker near the limit.
const COOLED: u8 = 5;

/// High temperature warning, at the limit the person chose. It only changes a color: no
/// notification and no sound, so as not to interrupt a game. The stuck fan alert is another one.
#[derive(Debug, Default)]
pub struct HeatWarning {
    since: Option<Duration>,
    active: bool,
}

impl HeatWarning {
    /// `now` is any clock that only moves forward. Returns whether the CPU counts as too hot.
    pub fn observe(&mut self, now: Duration, cpu_c: Option<u8>, limit: Option<u8>) -> bool {
        let (Some(c), Some(limit)) = (cpu_c, limit) else {
            *self = HeatWarning::default();
            return false;
        };
        if c >= limit {
            let since = *self.since.get_or_insert(now);
            self.active |= now.saturating_sub(since) >= LASTING;
        } else {
            self.since = None;
            self.active &= c > limit.saturating_sub(COOLED);
        }
        self.active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds one reading every 2 seconds and returns how many times the warning turned on.
    fn times(readings: Vec<Option<u8>>, limit: Option<u8>) -> usize {
        let mut h = HeatWarning::default();
        let on: Vec<bool> = (0..)
            .step_by(2)
            .zip(readings)
            .map(|(t, c)| h.observe(Duration::from_secs(t), c, limit))
            .collect();
        usize::from(on[0]) + on.windows(2).filter(|w| !w[0] && w[1]).count()
    }

    #[test]
    fn only_heat_that_lasts_counts() {
        assert_eq!(times(vec![Some(95); 60], Some(95)), 1);
        assert_eq!(times(vec![Some(94); 60], Some(95)), 0);
        assert_eq!(
            times([Some(99), Some(99), Some(80)].repeat(20), Some(95)),
            0
        );
        assert_eq!(times([Some(99), Some(99), None].repeat(20), Some(95)), 0);
        assert_eq!(times(vec![Some(110); 60], None), 0);
    }

    #[test]
    fn stays_on_near_the_limit_and_ends_when_it_cools() {
        let near = [[Some(95); 8], [Some(92); 8]].concat().repeat(50);
        assert_eq!(times(near, Some(95)), 1);
        let wave = [[Some(97); 8], [Some(90); 8]].concat().repeat(5);
        assert_eq!(times(wave, Some(95)), 5);
    }
}
