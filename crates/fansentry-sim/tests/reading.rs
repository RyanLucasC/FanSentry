use fansentry_core::{
    max_speed, Detector, Inventory, Profile, Query, ReadError, Reading, Source, State, CPU_FAN,
};
use fansentry_sim::{Scenario, Simulator};
use std::time::Duration;

fn read(scenario: Scenario) -> Reading {
    let mut s = Simulator::new(Scenario::Idle);
    let inventory = Inventory::discover(&mut s).unwrap();
    s.scenario = scenario;
    Reading::take(&mut s, &inventory)
}

#[test]
fn discovers_fans_and_sensors() {
    let i = Inventory::discover(&mut Simulator::new(Scenario::Idle)).unwrap();
    assert_eq!(i.fans, [0x32, 0x33]);
    assert_eq!(i.sensors, [0x01, 0x06]);
}

#[test]
fn reads_the_values() {
    let l = read(Scenario::Load);
    assert_eq!((l.cpu_c, l.gpu_c), (Some(90), Some(74)));
    assert_eq!((l.cpu_rpm, l.gpu_rpm), (Some(3_400), Some(3_100)));
    assert_eq!(
        (l.profile, l.g_mode),
        (Some(Profile::Balanced), Some(false))
    );
    assert!(l.failures.is_empty());
    assert_eq!(read(Scenario::GMode).profile, Some(Profile::GMode));
}

#[test]
fn impossible_value_becomes_no_reading() {
    let l = read(Scenario::Faulty);
    assert_eq!((l.cpu_c, l.gpu_c), (None, None));
    assert_eq!((l.cpu_rpm, l.gpu_rpm), (None, None));
    assert_eq!(l.g_mode, None);
    assert_eq!(l.failures.len(), 5);
    assert!(l.failures.contains(&("CPU fan", ReadError::Firmware)));
}

#[test]
fn reads_the_max_speed() {
    let mut s = Simulator::new(Scenario::Load);
    assert_eq!(max_speed(&mut s, CPU_FAN), Ok(5_000));
    assert_eq!(max_speed(&mut s, 0x99), Err(ReadError::Firmware));
}

#[test]
fn no_reply_is_not_retried() {
    let mut s = Simulator::new(Scenario::Idle);
    let i = Inventory::discover(&mut s).unwrap();
    s.scenario = Scenario::Silent;
    s.requests.clear();
    let l = Reading::take(&mut s, &i);
    assert_eq!(s.requests.len(), 1);
    assert_eq!(l.failures.len(), 6);
}

#[test]
fn absurd_description_is_refused() {
    struct Absurd(u32);
    impl Source for Absurd {
        fn query(&mut self, _: Query, _: u8) -> Result<u32, ReadError> {
            Ok(self.0)
        }
    }
    for value in [0, 0xFFFF, u32::MAX] {
        assert!(Inventory::discover(&mut Absurd(value)).is_err());
    }
}

#[test]
fn stuck_fan_measured_on_the_laptop_raises_an_alert() {
    let mut d = Detector::default();
    let em = |t| Duration::from_secs(t);
    assert_eq!(d.observe(em(0), &read(Scenario::Load)), State::Normal);
    assert_eq!(d.observe(em(2), &read(Scenario::Stuck)), State::Suspected);
    assert_eq!(d.observe(em(22), &read(Scenario::Stuck)), State::Stuck);
    assert_eq!(d.observe(em(24), &read(Scenario::GMode)), State::Normal);
}
