//! One week of use in seconds: gaming, rest, sleep, lost readings and stuck fans.

use fansentry_core::{Detector, History, ReadError, Reading, State};
use std::time::Duration;

#[test]
fn one_week_without_false_alarms_or_missed_stuck_fans() {
    let folder = std::env::temp_dir().join(format!("fansentry-week-{}", std::process::id()));
    let path = folder.join("history.csv");
    let mut history = History::open(&path).unwrap();
    let mut detector = Detector::default();
    // Simple random numbers, always the same, so the result never changes.
    let mut seed = 0x2545_F491u32;
    let mut random = move |until: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed % until
    };
    let (mut t, mut slept) = (0u64, 0u64);
    let (mut episodes, mut alerted, mut since) = (0, 0, None);
    for round in 0..302_400u64 {
        t += 2;
        if round % 20_000 == 19_999 {
            t += 8 * 3_600; // one night
            slept += 1;
        }
        // Gets stuck for 2 minutes every 3 hours of use.
        let stuck = round % 5_400 >= 5_340;
        let gaming = round / 900 % 2 == 1;
        let noise = random(5) as u8;
        let mut l = Reading {
            cpu_c: Some(if stuck {
                86
            } else if gaming {
                86 + noise
            } else {
                60 + noise
            }),
            cpu_rpm: Some(if stuck {
                2_800
            } else if gaming {
                3_800
            } else {
                2_300
            }),
            ..Reading::default()
        };
        // A reading lost now and then must not become an alert.
        if random(200) == 0 {
            l = Reading {
                failures: vec![("CPU", ReadError::Firmware)],
                ..Reading::default()
            };
        }
        let state = detector.observe(Duration::from_secs(t), &l);
        history.record("2026-12-24 07:30:00", &l, state).unwrap();

        if stuck && since.is_none() {
            episodes += 1;
            since = Some((t, false));
        } else if !stuck && l.cpu_c.is_some() {
            since = None;
        }
        if state == State::Stuck {
            let (began, already) = since.expect("false alarm");
            if !already {
                assert!(t - began <= 30, "took {} s", t - began);
                alerted += 1;
                since = Some((began, true));
            }
        }
    }
    assert_eq!((episodes, alerted, slept), (56, 56, 15));
    drop(history);
    let files: Vec<_> = std::fs::read_dir(&folder).unwrap().flatten().collect();
    assert_eq!(files.len(), 2);
    for a in files {
        assert!(a.metadata().unwrap().len() <= 2 * 1024 * 1024);
    }
    std::fs::remove_dir_all(&folder).unwrap();
}
