use fansentry_core::monitor::{run, Connect, Control, Snapshot, Watchdog};
use fansentry_core::{ReadError, Reading, State};
use std::sync::mpsc::Receiver;
use std::time::Duration;

const INTERVAL: Duration = Duration::from_secs(2);
use fansentry_sim::{Scenario, Simulator};
use std::sync::mpsc;
use std::thread;

fn start(
    connect: Connect,
    past: Vec<(Duration, Reading)>,
) -> (
    mpsc::Sender<Control>,
    Receiver<Snapshot>,
    thread::JoinHandle<()>,
) {
    let (controls, queue) = mpsc::channel();
    let (output, snapshots) = mpsc::channel();
    let t = thread::spawn(move || {
        run(connect, None, String::new, &past, queue, move |r| {
            let _ = output.send(r);
        })
    });
    (controls, snapshots, t)
}
const DEADLINE: Duration = Duration::from_secs(4);

#[test]
fn delivers_readings_and_stops() {
    let (controls, snapshots, t) = start(
        Box::new(|| Ok(Box::new(Simulator::new(Scenario::Load)))),
        Vec::new(),
    );
    let r = snapshots.recv_timeout(DEADLINE).unwrap();
    assert_eq!((r.reading.cpu_c, r.problem), (Some(90), None));
    controls.send(Control::Stop).unwrap();
    t.join().unwrap();
}

#[test]
fn does_not_read_while_suspended() {
    let (controls, snapshots, t) = start(
        Box::new(|| Ok(Box::new(Simulator::new(Scenario::Load)))),
        Vec::new(),
    );
    snapshots.recv_timeout(DEADLINE).unwrap();
    controls.send(Control::Suspend).unwrap();
    assert!(snapshots.recv_timeout(INTERVAL * 2).is_err());
    drop(controls);
    t.join().unwrap();
}

#[test]
fn connection_failure_is_reported() {
    let (controls, snapshots, t) = start(Box::new(|| Err(ReadError::NoInterface)), Vec::new());
    let r = snapshots.recv_timeout(DEADLINE).unwrap();
    assert!(r.problem.is_some());
    drop(controls);
    t.join().unwrap();
}

#[test]
fn recent_past_counts_towards_a_stuck_fan() {
    let stuck = Reading {
        cpu_c: Some(91),
        cpu_rpm: Some(2_800),
        ..Reading::default()
    };
    let past = (1..=15)
        .rev()
        .map(|i| (INTERVAL * i, stuck.clone()))
        .collect();
    let (controls, snapshots, t) = start(
        Box::new(|| Ok(Box::new(Simulator::new(Scenario::Stuck)))),
        past,
    );
    assert_eq!(
        snapshots.recv_timeout(DEADLINE).unwrap().state,
        State::Stuck
    );
    drop(controls);
    t.join().unwrap();
}

#[test]
fn watchdog_notices_a_stopped_monitor_but_not_sleep() {
    let t = std::time::Instant::now();
    let s = |n| t + Duration::from_secs(n);
    let mut v = Watchdog::default();
    v.heard(t);
    for n in (10..=60).step_by(10) {
        assert!(v.check(s(n)).is_none(), "{n}");
    }
    assert_eq!(v.check(s(70)).unwrap().state, State::NoReading);
    v.heard(s(71));
    assert!(v.check(s(80)).is_none());
    assert!(v.check(s(9_000)).is_none(), "slept, did not stop");
}
