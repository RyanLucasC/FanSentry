//! Other Dell G and Alienware layouts, built from the public description of the interface in the
//! Linux documentation. They are not measurements: only the G15 5515 was tested for real.

use fansentry_core::{Detector, Inventory, Profile, Query, ReadError, Reading, Source, State};
use std::collections::HashMap;
use std::time::Duration;

const ERROR: u32 = u32::MAX;

struct Machine {
    model: Option<&'static str>,
    /// Code, speed and maximum speed of each fan.
    fans: Vec<(u8, u32, u32)>,
    /// Code and temperature of each sensor.
    sensors: Vec<(u8, u32)>,
    profile: u32,
    g_mode: Result<u32, ReadError>,
}

impl Source for Machine {
    fn model(&self) -> Option<String> {
        self.model.map(Into::into)
    }

    fn query(&mut self, query: Query, argument: u8) -> Result<u32, ReadError> {
        let fans: HashMap<u8, (u32, u32)> = self.fans.iter().map(|f| (f.0, (f.1, f.2))).collect();
        let list: Vec<u32> = (self.fans.iter().map(|f| u32::from(f.0)))
            .chain(self.sensors.iter().map(|s| 0x100 | u32::from(s.0)))
            .collect();
        Ok(match query {
            Query::Description => {
                0x05_01_00_00 | (self.sensors.len() as u32) << 8 | self.fans.len() as u32
            }
            Query::Identifier => *list.get(argument as usize).unwrap_or(&ERROR),
            Query::Temperature => self
                .sensors
                .iter()
                .find(|s| s.0 == argument)
                .map_or(ERROR, |s| s.1),
            Query::Speed => fans.get(&argument).map_or(ERROR, |f| f.0),
            Query::MaxSpeed => fans.get(&argument).map_or(ERROR, |f| f.1),
            Query::CurrentProfile => self.profile,
            Query::Boost => 0,
            Query::GMode => return self.g_mode.clone(),
        })
    }
}

fn two_fans() -> Machine {
    Machine {
        model: Some("Dell G16 7630"),
        fans: vec![(0x32, 2_600, 5_000), (0x33, 2_400, 4_800)],
        sensors: vec![(0x01, 88), (0x06, 70)],
        profile: 0xA0,
        g_mode: Ok(0),
    }
}

fn four_fans() -> Machine {
    Machine {
        model: Some("Alienware m18 R1"),
        fans: vec![
            (0x32, 3_600, 5_000),
            (0x33, 3_300, 5_000),
            (0x3B, 1_200, 5_000),
            (0x3C, 3_100, 5_000),
        ],
        sensors: vec![(0x01, 90), (0x03, 41), (0x06, 72)],
        profile: 0xA4,
        g_mode: Ok(ERROR),
    }
}

fn read(m: &mut Machine) -> (Inventory, Reading) {
    let i = Inventory::discover(m).unwrap();
    let r = Reading::take(m, &i);
    (i, r)
}

fn state_after_a_minute(i: &Inventory, r: &Reading) -> State {
    let mut d = Detector::for_laptop(i);
    d.observe(Duration::ZERO, r);
    d.observe(Duration::from_secs(60), r)
}

#[test]
fn normal_speed_of_another_model_is_not_an_alert() {
    // 2,600 RPM would be a stuck fan on the G15 5515, but not necessarily here.
    let (i, r) = read(&mut two_fans());
    assert_eq!(i.slow_cpu_rpm, 2_000);
    assert_eq!(r.profile, Some(Profile::Balanced));
    assert!(r.failures.is_empty());
    assert_eq!(state_after_a_minute(&i, &r), State::Normal);
}

#[test]
fn stopped_fan_is_an_alert_on_any_model() {
    let mut m = two_fans();
    m.fans[0].1 = 0;
    let (i, r) = read(&mut m);
    assert_eq!(state_after_a_minute(&i, &r), State::Stuck);
}

#[test]
fn measured_model_keeps_its_own_limit() {
    let mut m = two_fans();
    m.model = Some("Dell G15 5515");
    let (i, r) = read(&mut m);
    assert_eq!(i.slow_cpu_rpm, 3_000);
    assert_eq!(state_after_a_minute(&i, &r), State::Stuck);
}

#[test]
fn slowest_of_two_cpu_fans_counts() {
    let (i, r) = read(&mut four_fans());
    assert_eq!((r.cpu_rpm, r.gpu_rpm), (Some(1_200), Some(3_100)));
    assert_eq!((r.cpu_c, r.gpu_c), (Some(90), Some(72)));
    assert_eq!(state_after_a_minute(&i, &r), State::Stuck);
}

#[test]
fn failure_in_one_of_two_fans_is_no_reading() {
    let mut m = four_fans();
    m.fans[2].1 = ERROR;
    let (_, r) = read(&mut m);
    assert_eq!(r.cpu_rpm, None);
    assert_eq!(r.failures.len(), 1);
}

#[test]
fn missing_g_mode_is_not_a_failure() {
    for reply in [Ok(ERROR), Err(ReadError::NoInterface)] {
        let mut m = four_fans();
        m.g_mode = reply;
        let (i, r) = read(&mut m);
        assert!(!i.has_g_mode);
        assert_eq!(r.g_mode, None);
        assert!(r.failures.is_empty());
    }
}

#[test]
fn no_reply_is_not_mistaken_for_missing_g_mode() {
    let mut m = four_fans();
    m.g_mode = Err(ReadError::NoReply);
    assert_eq!(Inventory::discover(&mut m), Err(ReadError::NoReply));
}

#[test]
fn laptop_without_gpu_items_still_works() {
    let mut m = two_fans();
    m.fans.truncate(1);
    m.sensors.truncate(1);
    let (_, r) = read(&mut m);
    assert_eq!((r.cpu_c, r.gpu_c), (Some(88), None));
    assert_eq!((r.cpu_rpm, r.gpu_rpm), (Some(2_600), None));
    assert!(r.no_gpu_sensor && r.no_gpu_fan && !r.cpu_not_reported());
    assert!(r.failures.is_empty());
}

#[test]
fn missing_cpu_items_are_reported() {
    let mut m = two_fans();
    m.fans.remove(0);
    m.sensors.remove(0);
    let (_, r) = read(&mut m);
    assert_eq!((r.cpu_c, r.cpu_rpm), (None, None));
    assert_eq!(r.failures.len(), 2);
    assert!(r.cpu_not_reported());
    assert!(r.failures.iter().all(|f| f.1 == ReadError::NotPresent));
}

#[test]
fn unknown_maximum_and_model_use_a_cautious_limit() {
    let mut m = two_fans();
    m.model = None;
    m.fans[0].2 = ERROR;
    assert_eq!(Inventory::discover(&mut m).unwrap().slow_cpu_rpm, 1_000);
}

#[test]
fn slow_fan_in_a_quiet_profile_is_not_an_alert() {
    for (profile, state) in [(0xA3, State::Normal), (0xA0, State::Stuck)] {
        let mut m = two_fans();
        (m.fans[0].1, m.profile) = (1_700, profile);
        let (i, r) = read(&mut m);
        assert_eq!(state_after_a_minute(&i, &r), state);
    }
    // A stopped fan is still an alert, and the measured model keeps its limit.
    let mut m = two_fans();
    (m.fans[0].1, m.profile) = (0, 0xA3);
    let (i, r) = read(&mut m);
    assert_eq!(state_after_a_minute(&i, &r), State::Stuck);
    m = two_fans();
    (m.model, m.profile) = (Some("Dell G15 5515"), 0x96);
    let (i, r) = read(&mut m);
    assert_eq!(state_after_a_minute(&i, &r), State::Stuck);
}

#[test]
fn smaller_second_fan_has_its_own_maximum() {
    let mut m = four_fans();
    m.fans[2] = (0x3B, 1_500, 3_000);
    let (i, r) = read(&mut m);
    assert_eq!(i.slow_cpu_rpm, 1_200);
    assert_eq!(state_after_a_minute(&i, &r), State::Normal);
}

#[test]
fn both_error_codes_of_the_firmware_count() {
    let mut m = four_fans();
    m.g_mode = Ok(0xFFFF_FFFE);
    let (i, r) = read(&mut m);
    assert!(!i.has_g_mode && r.failures.is_empty());
}

#[test]
fn known_profile_codes_have_names() {
    for (code, name) in [
        (0x96, "Quiet"),
        (0x97, "Balanced"),
        (0x98, "Balanced performance"),
        (0x99, "Performance"),
        (0xA0, "Balanced"),
        (0xA1, "Balanced performance"),
        (0xA2, "Cool"),
        (0xA3, "Quiet"),
        (0xA4, "Performance"),
        (0xA5, "Low power"),
        (0xAB, "G-Mode"),
        (0xB7, "0xB7"),
    ] {
        let mut m = two_fans();
        m.profile = code;
        assert_eq!(read(&mut m).1.profile.unwrap().id(), name);
    }
}
