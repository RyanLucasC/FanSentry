//! The temperature chart and the speed bars.

use crate::day::{Day, DAY};
use crate::text::ago;
use fansentry_core::{temperature, Reading};
use std::collections::VecDeque;
use std::fmt::Write;
use std::time::{Duration, Instant};

pub const PERIOD: Duration = Duration::from_secs(600);
/// A longer gap breaks the chart line instead of joining the points.
pub const GAP: Duration = Duration::from_secs(15);
pub const BARS: usize = 20;
/// Full height of the bars: a little above G-Mode.
pub const SPEED_TOP: f32 = 5_200.0;

/// From 0 to 1. Zero is only for no reading, which hides the bar.
pub fn bar_height(rpm: u16, top: f32) -> f32 {
    (f32::from(rpm) / top).clamp(0.02, 1.0)
}

/// Everything the charts and the summary need.
pub struct Charts {
    pub recent: Series,
    pub day: Day,
    pub timestamp: fn() -> String,
}

impl Charts {
    /// Span and minutes per point of the longer periods the person can choose.
    fn long(period: i32) -> Option<(Duration, u64)> {
        match period {
            1 => Some((Duration::from_secs(3_600), 1)),
            2 => Some((DAY, 5)),
            _ => None,
        }
    }

    pub fn push(&mut self, l: &Reading) {
        self.recent.push(l);
        self.day.add(Duration::ZERO, l);
    }

    pub fn line(&self, period: i32) -> String {
        match Charts::long(period) {
            Some((span, step)) => self.day.line(span, step),
            None => self.recent.line(),
        }
    }

    pub fn point(&self, at: f32, period: i32) -> Option<(f32, f32, String)> {
        match Charts::long(period) {
            Some((span, step)) => self.day.point(at, span, step),
            None => self.recent.point(at),
        }
    }
}

/// Last 10 minutes of CPU temperature and fan speed.
pub struct Series {
    began: Instant,
    /// Moment, counted from `began - PERIOD`, temperature and speed.
    items: VecDeque<(Duration, Option<u8>, Option<u16>)>,
}

impl Series {
    pub fn new(past: &[(Duration, Reading)]) -> Series {
        Series {
            began: Instant::now(),
            items: past
                .iter()
                .map(|(age, l)| (PERIOD.saturating_sub(*age), l.cpu_c, l.cpu_rpm))
                .collect(),
        }
    }

    fn now(&self) -> Duration {
        PERIOD + self.began.elapsed()
    }

    pub fn push(&mut self, l: &Reading) {
        let now = self.now();
        self.items.push_back((now, l.cpu_c, l.cpu_rpm));
        while self.items.front().is_some_and(|(t, ..)| *t + PERIOD < now) {
            self.items.pop_front();
        }
    }

    /// Position from 0 (ten minutes ago) to 1 (now).
    fn position(&self, t: Duration, now: Duration) -> f32 {
        1.0 - now.saturating_sub(t).as_secs_f32() / PERIOD.as_secs_f32()
    }

    /// Drawing in 680 x 84, from 40 to 100 degrees. Without a reading, the line breaks.
    pub fn line(&self) -> String {
        let now = self.now();
        let mut d = String::new();
        let mut previous: Option<Duration> = None;
        for (t, c, _) in &self.items {
            let Some(c) = c else {
                previous = None;
                continue;
            };
            let linked = previous.is_some_and(|a| t.saturating_sub(a) <= GAP);
            let x = self.position(*t, now).max(0.0) * 680.0;
            let y = chart_y(*c);
            let _ = write!(d, "{}{x:.1} {y:.1}", if linked { 'L' } else { 'M' });
            previous = Some(*t);
        }
        d
    }

    /// Reading closest to a position of the chart, from 0 to 1: its place in pixels and its text.
    pub fn point(&self, at: f32) -> Option<(f32, f32, String)> {
        let now = self.now();
        let distance = |t: Duration| (self.position(t, now) - at).abs();
        let (t, c) = self
            .items
            .iter()
            .filter_map(|(t, c, _)| Some((*t, (*c)?)))
            .min_by(|a, b| distance(a.0).total_cmp(&distance(b.0)))?;
        // Far from any reading there is nothing to say.
        if distance(t) > GAP.as_secs_f32() / PERIOD.as_secs_f32() {
            return None;
        }
        let x = self.position(t, now).max(0.0) * 680.0;
        let note = format!(
            "{}, {}",
            temperature(c),
            ago(now.saturating_sub(t).as_secs())
        );
        Some((x, chart_y(c), note))
    }

    /// Last speed of each 30-second slice. A change of mode hides a few readings, not the slice.
    pub fn bars(&self) -> Vec<Option<u16>> {
        let now = self.now();
        let mut c = vec![None; BARS];
        for (t, _, rpm) in &self.items {
            let i = (self.position(*t, now).max(0.0) * BARS as f32) as usize;
            let bar = &mut c[i.min(BARS - 1)];
            *bar = rpm.or(*bar);
        }
        c
    }
}

/// Height in the drawing, which goes from 40 to 100 degrees in 84 pixels.
pub fn chart_y(celsius: u8) -> f32 {
    (100.0 - f32::from(celsius)).clamp(0.0, 60.0) / 60.0 * 84.0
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

    #[test]
    fn chart_breaks_where_readings_are_missing() {
        let s = |t| Duration::from_secs(t);
        let series = Series::new(&[
            (s(600), reading(100, 5_200)),
            (s(598), reading(40, 5_200)),
            (s(300), reading(70, 2_600)),
            (s(298), Reading::default()),
            (s(296), reading(70, 2_600)),
            (s(200), reading(70, 2_600)),
            (s(199), Reading::default()),
        ]);
        assert_eq!(series.line().matches('M').count(), 4);
        assert_eq!(series.line().matches('L').count(), 1);
        let c = series.bars();
        assert_eq!((c[0], c[5]), (Some(5_200), None));
        assert_eq!(c[13], Some(2_600));
        assert_eq!(
            (bar_height(5_200, SPEED_TOP), bar_height(0, SPEED_TOP)),
            (1.0, 0.02)
        );
    }

    #[test]
    fn the_chart_tells_the_reading_under_the_mouse() {
        let s = |t| Duration::from_secs(t);
        let series = Series::new(&[(s(300), reading(70, 2_600)), (s(0), reading(100, 5_200))]);
        let (x, y, note) = series.point(0.5).expect("there is a reading in the middle");
        assert_eq!((x.round(), y), (340.0, 42.0));
        assert!(note.starts_with("70") && note.contains('5'), "{note}");
        assert_eq!(series.point(0.2), None);
    }
}
