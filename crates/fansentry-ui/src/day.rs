//! Last 24 hours, kept minute by minute.

use crate::chart::chart_y;
use crate::text::ago;
use fansentry_core::{temperature, Reading};
use std::collections::VecDeque;
use std::fmt::Write;
use std::time::{Duration, Instant};

pub const DAY: Duration = Duration::from_secs(86_400);
/// The monitor reads every 2 seconds.
const EACH: u32 = 2;
/// Where each temperature range of the summary begins, in Celsius. The first one begins at zero.
pub const RANGES: [u8; 3] = [60, 75, 90];

#[derive(Default)]
struct Minute {
    index: u64,
    cpu_max: Option<u8>,
    gpu_max: Option<u8>,
    rpm_max: Option<u16>,
    sum: u32,
    count: u32,
    ranges: [u32; 4],
}

pub struct Day {
    began: Instant,
    minutes: VecDeque<Minute>,
}

/// What the summary page shows.
#[derive(Debug, Default, PartialEq)]
pub struct Summary {
    /// Highest temperature and how long ago it was.
    pub cpu_max: Option<(u8, Duration)>,
    pub cpu_average: Option<u8>,
    pub gpu_max: Option<u8>,
    pub rpm_max: Option<u16>,
    /// Seconds in each range.
    pub ranges: [u32; 4],
}

impl Day {
    pub fn new() -> Day {
        Day {
            began: Instant::now(),
            minutes: VecDeque::new(),
        }
    }

    /// Seconds, counted from 24 hours before the window opened.
    fn now(&self) -> u64 {
        (DAY + self.began.elapsed()).as_secs()
    }

    /// Readings must arrive from the oldest to the newest.
    pub fn add(&mut self, age: Duration, l: &Reading) {
        let now = self.now();
        let index = now.saturating_sub(age.as_secs()) / 60;
        while self
            .minutes
            .front()
            .is_some_and(|m| m.index + 1440 < now / 60)
        {
            self.minutes.pop_front();
        }
        // A clock set back would bring rows out of order: they stay in the last minute.
        if self.minutes.back().is_none_or(|m| m.index < index) {
            self.minutes.push_back(Minute {
                index,
                ..Minute::default()
            });
        }
        let Some(m) = self.minutes.back_mut() else {
            return;
        };
        m.cpu_max = m.cpu_max.max(l.cpu_c);
        m.gpu_max = m.gpu_max.max(l.gpu_c);
        m.rpm_max = m.rpm_max.max(l.cpu_rpm);
        if let Some(c) = l.cpu_c {
            m.sum += u32::from(c);
            m.count += 1;
            m.ranges[RANGES.iter().filter(|r| c >= **r).count()] += 1;
        }
    }

    pub fn summary(&self) -> Summary {
        let mut s = Summary::default();
        let (mut sum, mut count) = (0u32, 0u32);
        let now = self.now();
        for m in &self.minutes {
            if let Some(c) = m
                .cpu_max
                .filter(|c| s.cpu_max.is_none_or(|(max, _)| *c >= max))
            {
                s.cpu_max = Some((c, Duration::from_secs(now.saturating_sub(m.index * 60))));
            }
            s.gpu_max = s.gpu_max.max(m.gpu_max);
            s.rpm_max = s.rpm_max.max(m.rpm_max);
            sum += m.sum;
            count += m.count;
            for (total, n) in s.ranges.iter_mut().zip(m.ranges) {
                *total += n * EACH;
            }
        }
        s.cpu_average = (sum + count / 2).checked_div(count).map(|c| c as u8);
        s
    }

    /// Highest temperature of each group of `step` minutes: position from 0 to 1, value and group.
    fn groups(&self, span: Duration, step: u64) -> Vec<(f32, u8, u64)> {
        let now = self.now() as f32;
        let mut list: Vec<(f32, u8, u64)> = Vec::new();
        for m in &self.minutes {
            let Some(c) = m.cpu_max else { continue };
            let group = m.index / step;
            match list.last_mut() {
                Some(g) if g.2 == group => g.1 = g.1.max(c),
                _ => {
                    let middle = (group * step * 60 + step * 30) as f32;
                    let x = 1.0 - (now - middle) / span.as_secs_f32();
                    list.push((x.min(1.0), c, group));
                }
            }
        }
        list.retain(|(x, ..)| *x >= 0.0);
        list
    }

    /// Drawing in 680 x 84, like the one of the last 10 minutes.
    pub fn line(&self, span: Duration, step: u64) -> String {
        let mut d = String::new();
        let mut previous = None;
        for (x, c, group) in self.groups(span, step) {
            let linked = previous == Some(group.wrapping_sub(1));
            let (x, y) = (x * 680.0, chart_y(c));
            if linked {
                let _ = write!(d, "L{x:.1} {y:.1}");
            } else {
                // The short stroke keeps a lonely point visible.
                let _ = write!(d, "M{:.1} {y:.1}L{x:.1} {y:.1}", (x - 1.5).max(0.0));
            }
            previous = Some(group);
        }
        d
    }

    /// Group closest to a position from 0 to 1: its place in pixels and its text.
    pub fn point(&self, at: f32, span: Duration, step: u64) -> Option<(f32, f32, String)> {
        let (x, c, _) = self
            .groups(span, step)
            .into_iter()
            .min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs()))?;
        if (x - at).abs() > 0.02 {
            return None;
        }
        let age = ((1.0 - x) * span.as_secs_f32()) as u64;
        Some((
            x * 680.0,
            chart_y(c),
            format!("{}, {}", temperature(c), ago(age)),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(c: u8) -> Reading {
        Reading {
            cpu_c: Some(c),
            gpu_c: Some(c - 10),
            cpu_rpm: Some(u16::from(c) * 40),
            ..Reading::default()
        }
    }

    #[test]
    fn summary_of_the_day() {
        let mut d = Day::new();
        assert_eq!(d.summary(), Summary::default());
        for (age, c) in [(7_200, 59), (7_198, 60), (3_600, 91), (2, 74), (0, 75)] {
            d.add(Duration::from_secs(age), &reading(c));
        }
        d.add(Duration::ZERO, &Reading::default());
        let s = d.summary();
        let (max, age) = s.cpu_max.unwrap();
        assert!(max == 91 && age.as_secs().abs_diff(3_600) <= 60);
        assert_eq!(s.cpu_average, Some(72));
        assert_eq!((s.gpu_max, s.rpm_max), (Some(81), Some(3_640)));
        assert_eq!(s.ranges, [2, 4, 2, 2]);
    }

    #[test]
    fn long_charts_break_where_nothing_was_recorded() {
        let mut d = Day::new();
        for age in (0..40 * 60).rev().step_by(20) {
            // Off between 30 and 20 minutes ago.
            if !(20 * 60..30 * 60).contains(&age) {
                d.add(Duration::from_secs(age), &reading(70));
            }
        }
        let hour = Duration::from_secs(3_600);
        assert_eq!(d.line(hour, 1).matches('M').count(), 2);
        assert_eq!(d.point(1.0, hour, 1).unwrap().1, 42.0);
        assert!(d.point(1.0 - 25.0 / 60.0, hour, 1).is_none());
        assert!(d.point(0.1, hour, 1).is_none());
    }

    #[test]
    fn keeps_only_one_day() {
        let mut d = Day::new();
        for minute in (0..3 * 1440u64).rev() {
            d.add(Duration::from_secs(minute * 60), &reading(50));
        }
        assert!(d.minutes.len() <= 1442, "{}", d.minutes.len());
    }
}
