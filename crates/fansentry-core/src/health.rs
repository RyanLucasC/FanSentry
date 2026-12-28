//! Is the laptop getting hotter than it used to, for the same work? Dust and old thermal paste show
//! up over weeks, so this keeps a small file with minutes added up, and compares.

use crate::history::{open_folder, seconds, start};
use crate::mode::Mode;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

const HEADER: &str = "day;mode;cpu_use;minutes;sum_cpu_c\n";
/// About eight years of use. Past this, nothing else is recorded.
const MAX_SIZE: u64 = 8 * 1024 * 1024;
/// Days of use that say how the laptop was at first, and the last days compared with them.
pub const FIRST_DAYS: usize = 14;
const LAST_DAYS: u64 = 14;
const ENOUGH_DAYS: usize = 5;
/// Minutes of the same kind needed on each side, and in total.
const SAME_WORK: u32 = 20;
const IN_TOTAL: u32 = 60;
/// Hotter by this much is worth a cleaning. The weather alone may change a few degrees.
const HOTTER: i32 = 7;
/// Days until the same notice may come again.
const AGAIN: u64 = 30;

/// One minute of use, always plugged in and with the graphics card idle.
#[derive(Debug, Clone, Copy)]
pub struct Minute {
    pub mode: Mode,
    /// CPU use, in percent.
    pub cpu_use: u8,
    pub cpu_c: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    /// Still learning how this laptop is, with this many days so far.
    Learning(usize),
    /// Knows how it was, and waits for enough recent use of the same kind.
    Waiting,
    /// Difference in degrees Celsius for the same work.
    Changed(i32),
}

impl Health {
    pub fn is_hotter(self) -> bool {
        matches!(self, Health::Changed(c) if c >= HOTTER)
    }
}

/// Mode and tens of CPU use: only minutes with the same kind of work are compared.
type Work = (char, u8);

/// Minutes not saved yet.
#[derive(Default)]
pub struct HealthLog {
    totals: BTreeMap<(String, Work), (u32, u32)>,
}

impl HealthLog {
    /// `timestamp` as in the history.
    pub fn add(&mut self, timestamp: &str, m: Minute) {
        let Some(day) = timestamp.get(..10) else {
            return;
        };
        let mode = match m.mode {
            Mode::Balanced => 'B',
            Mode::Custom => 'C',
            Mode::GMode => 'G',
        };
        let key = (day.to_string(), (mode, m.cpu_use.min(99) / 10));
        let total = self.totals.entry(key).or_default();
        *total = (total.0 + 1, total.1 + u32::from(m.cpu_c));
    }

    /// What could not be written stays for the next time.
    pub fn save(&mut self, path: &Path) -> io::Result<()> {
        if self.totals.is_empty() {
            return Ok(());
        }
        let mut text = String::new();
        for ((day, (mode, tens)), (minutes, sum)) in &self.totals {
            let _ = writeln!(text, "{day};{mode};{};{minutes};{sum}", tens * 10);
        }
        append(path, &text)?;
        self.totals.clear();
        Ok(())
    }
}

/// The laptop was cleaned: the comparison starts over from this day.
pub fn mark_cleaned(path: &Path, timestamp: &str) -> io::Result<()> {
    mark(path, timestamp, "cleaned")
}

/// The person was told that the laptop runs hotter.
pub fn mark_told(path: &Path, timestamp: &str) -> io::Result<()> {
    mark(path, timestamp, "told")
}

fn mark(path: &Path, timestamp: &str, what: &str) -> io::Result<()> {
    let day = timestamp.get(..10).unwrap_or_default();
    append(path, &format!("{day};{what}\n"))
}

/// Same care with links as the history: this also runs as administrator in a folder of the user.
fn append(path: &Path, text: &str) -> io::Result<()> {
    let folder = match path.parent().filter(|p| !p.as_os_str().is_empty()) {
        Some(p) => {
            std::fs::create_dir_all(p)?;
            Some(open_folder(p)?)
        }
        None => None,
    };
    let (mut file, size) = start(path, folder.as_ref(), HEADER)?;
    if size > MAX_SIZE {
        return Err(io::Error::other("health.csv is full"));
    }
    file.write_all(text.as_bytes())
}

/// How the laptop is now, and whether it is time to tell the person.
pub fn health(path: &Path, timestamp: &str) -> (Health, bool) {
    let mut bytes = Vec::new();
    if let Ok(file) = File::open(path) {
        // A damaged end still leaves the rows before it.
        let _ = file.take(2 * MAX_SIZE).read_to_end(&mut bytes);
    }
    compare(&String::from_utf8_lossy(&bytes), timestamp)
}

fn day(date: &str) -> Option<u64> {
    Some(seconds(&format!("{} 00:00:00", date.get(..10)?))? / 86_400)
}

fn compare(text: &str, timestamp: &str) -> (Health, bool) {
    let mut rows: Vec<(u64, Work, u32, u32)> = Vec::new();
    let mut told = None;
    let Some(today) = day(timestamp) else {
        return (Health::Learning(0), false);
    };
    for line in text.lines() {
        let fields: Vec<&str> = line.split(';').collect();
        let Some(day) = fields.first().and_then(|d| day(d)).filter(|d| *d <= today) else {
            continue;
        };
        match fields[1..] {
            ["cleaned"] => (rows, told) = (Vec::new(), None),
            ["told"] => told = Some(day),
            [mode, cpu_use, minutes, sum] => {
                let (Some(mode), Ok(cpu_use), Ok(minutes), Ok(sum)) = (
                    mode.chars().next(),
                    cpu_use.parse::<u8>(),
                    minutes.parse::<u32>(),
                    sum.parse::<u32>(),
                ) else {
                    continue;
                };
                // A day has 1,440 minutes, and no reading passes 115 degrees.
                if (1..=1_440).contains(&minutes) && sum <= minutes * 115 {
                    rows.push((day, (mode, cpu_use / 10), minutes, sum));
                }
            }
            _ => {}
        }
    }
    let days: BTreeSet<u64> = rows.iter().map(|r| r.0).collect();
    let Some(last_first) = days.iter().nth(FIRST_DAYS - 1).copied() else {
        return (Health::Learning(days.len()), false);
    };
    let recent = |d: u64| d > last_first && d + LAST_DAYS > today;
    if days.iter().filter(|d| recent(**d)).count() < ENOUGH_DAYS {
        return (Health::Waiting, false);
    }
    let mut work: BTreeMap<Work, [(u64, u64); 2]> = BTreeMap::new();
    for (day, kind, minutes, sum) in rows {
        let side = match day {
            d if d <= last_first => 0,
            d if recent(d) => 1,
            _ => continue,
        };
        let total = &mut work.entry(kind).or_default()[side];
        *total = (total.0 + u64::from(minutes), total.1 + u64::from(sum));
    }
    let (mut weight, mut change) = (0.0, 0.0);
    for [(before, was), (after, is)] in work.into_values() {
        let shared = before.min(after);
        if shared >= u64::from(SAME_WORK) {
            let average = |sum: u64, minutes: u64| sum as f64 / minutes as f64;
            weight += shared as f64;
            change += shared as f64 * (average(is, after) - average(was, before));
        }
    }
    if weight < f64::from(IN_TOTAL) {
        return (Health::Waiting, false);
    }
    let health = Health::Changed((change / weight).round() as i32);
    let tell = health.is_hotter() && told.is_none_or(|d| today.saturating_sub(d) >= AGAIN);
    (health, tell)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Days of 2026 from January, each with 30 minutes at 20% and 30 at 50% in Balanced.
    fn days(range: std::ops::Range<u32>, hotter: u32) -> String {
        range
            .map(|n| {
                let date = format!("2026-{:02}-{:02}", n / 28 + 1, n % 28 + 1);
                let (a, b) = (30 * (60 + hotter), 30 * (75 + hotter));
                format!("{date};B;20;30;{a}\n{date};B;50;30;{b}\n")
            })
            .collect()
    }

    #[test]
    fn it_learns_first_and_then_compares_the_same_work() {
        let c = |text: &str| compare(text, "2026-02-28 12:00:00").0;
        assert_eq!(c(""), Health::Learning(0));
        assert_eq!(c(&days(0..13, 0)), Health::Learning(13));
        assert_eq!(c(&days(0..40, 0)), Health::Waiting);
        let first = days(0..20, 0);
        assert_eq!(c(&(first.clone() + &days(46..56, 0))), Health::Changed(0));
        assert_eq!(c(&(first.clone() + &days(46..56, 8))), Health::Changed(8));
        // Heavier work than at first says nothing about dust.
        let heavy = days(46..56, 20)
            .replace(";20;30;", ";90;30;")
            .replace(";50;30;", ";80;30;");
        assert_eq!(c(&(first + &heavy)), Health::Waiting);
    }

    #[test]
    fn it_tells_once_a_month_and_starts_over_after_a_cleaning() {
        let text = days(0..20, 0) + &days(46..56, 9);
        let tell = |more: &str| compare(&(text.clone() + more), "2026-02-28 12:00:00");
        assert_eq!(tell(""), (Health::Changed(9), true));
        assert_eq!(tell("2026-02-20;told\n"), (Health::Changed(9), false));
        assert_eq!(tell("2026-01-20;told\n"), (Health::Changed(9), true));
        assert_eq!(tell("2026-02-28;cleaned\n"), (Health::Learning(0), false));
        // Damaged rows, impossible numbers and the future are left out.
        let bad = "x\n;;;;\n2026-02-28;B;20;0;0\n2026-02-28;B;20;9;9999\n2027-01-01;cleaned\n";
        assert_eq!(tell(bad), (Health::Changed(9), true));
    }

    #[test]
    fn minutes_are_added_up_in_the_file() {
        let folder = std::env::temp_dir().join(format!("fansentry-h-{}", std::process::id()));
        let path = folder.join("health.csv");
        let mut log = HealthLog::default();
        for (cpu_use, cpu_c) in [(21, 60), (29, 62), (100, 90)] {
            let mode = Mode::Balanced;
            log.add(
                "2026-01-02 10:00:00",
                Minute {
                    mode,
                    cpu_use,
                    cpu_c,
                },
            );
        }
        log.save(&path).unwrap();
        // Nothing new: nothing written.
        log.save(&path).unwrap();
        mark_cleaned(&path, "2026-01-03 10:00:00").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let rows = "2026-01-02;B;20;2;122\n2026-01-02;B;90;1;90\n2026-01-03;cleaned\n";
        assert_eq!(text, format!("{HEADER}{rows}"));
        assert_eq!(
            health(&path, "2026-01-03 11:00:00"),
            (Health::Learning(0), false)
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
