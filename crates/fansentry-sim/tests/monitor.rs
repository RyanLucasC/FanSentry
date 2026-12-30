use fansentry_core::mode::{Levels, Mode, SwitchError, QUIET_BOOST, WARM_BOOST};
use fansentry_core::monitor::{run, Connect, Control, Rules, Snapshot, Watchdog};
use fansentry_core::{Profile, ReadError, Reading, State};
use std::sync::mpsc::Receiver;
use std::time::Duration;

const INTERVAL: Duration = Duration::from_secs(2);
use fansentry_sim::{Fault, Scenario, Simulator};
use std::sync::mpsc;
use std::thread;

const NO_RULES: Rules = Rules {
    conflict: || false,
    rescue: || false,
    restart: || false,
    cool: || false,
    keep: || true,
    levels: Levels::default,
    start: || false,
    hibernate: || false,
};

fn start(
    connect: Connect,
    past: Vec<(Duration, Reading)>,
) -> (
    mpsc::Sender<Control>,
    Receiver<Snapshot>,
    thread::JoinHandle<()>,
) {
    start_with(connect, past, NO_RULES)
}

fn start_with(
    connect: Connect,
    past: Vec<(Duration, Reading)>,
    rules: Rules,
) -> (
    mpsc::Sender<Control>,
    Receiver<Snapshot>,
    thread::JoinHandle<()>,
) {
    let (controls, queue) = mpsc::channel();
    let (output, snapshots) = mpsc::channel();
    let t = thread::spawn(move || {
        run(connect, None, String::new, &past, rules, queue, move |r| {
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

fn load() -> Connect {
    Box::new(|| Ok(Box::new(Simulator::new(Scenario::Load))))
}

/// First snapshot that satisfies the condition.
fn wait_for(snapshots: &Receiver<Snapshot>, found: impl Fn(&Snapshot) -> bool) -> Snapshot {
    for _ in 0..90 {
        let r = snapshots.recv_timeout(DEADLINE).unwrap();
        if found(&r) {
            return r;
        }
    }
    panic!("never happened");
}

#[test]
fn a_chosen_mode_is_announced_and_then_confirmed() {
    let (controls, snapshots, t) = start(load(), Vec::new());
    assert!(snapshots.recv_timeout(DEADLINE).unwrap().modes.available);
    controls.send(Control::Switch(Mode::GMode)).unwrap();
    let r = snapshots.recv_timeout(DEADLINE).unwrap();
    assert_eq!(r.modes.switching, Some(Mode::GMode));
    let r = snapshots.recv_timeout(DEADLINE).unwrap();
    assert_eq!((r.modes.switching, r.modes.problem), (None, None));
    assert_eq!(r.reading.profile, Some(Profile::GMode));
    assert!(!r.modes.rescued);
    drop(controls);
    t.join().unwrap();
}

/// Seen on the G15 5515: 0 RPM for about 6 s, with the fans running.
#[test]
fn false_zeros_after_a_switch_are_neither_shown_nor_an_alert() {
    let (controls, snapshots, t) = start(load(), Vec::new());
    controls.send(Control::Switch(Mode::GMode)).unwrap();
    let first = wait_for(&snapshots, |r| r.settling);
    assert_eq!((first.reading.cpu_rpm, first.reading.gpu_rpm), (None, None));
    assert_eq!((first.state, first.problem), (State::Normal, None));
    let after = wait_for(&snapshots, |r| {
        assert_eq!(r.state, State::Normal);
        !r.settling
    });
    assert_eq!(after.reading.cpu_rpm, Some(5_000));
    drop(controls);
    t.join().unwrap();
}

/// A fan that really stopped must not hide behind a change of mode.
#[test]
fn zeros_that_stay_are_shown() {
    let connect: Connect = Box::new(|| {
        let mut s = Simulator::new(Scenario::GMode);
        s.fault = Some(Fault::FansStop);
        Ok(Box::new(s))
    });
    // Back to Balanced, with the CPU at 88 degrees.
    let (controls, snapshots, t) = start(connect, Vec::new());
    controls.send(Control::Switch(Mode::Balanced)).unwrap();
    wait_for(&snapshots, |r| r.settling);
    let r = wait_for(&snapshots, |r| !r.settling);
    assert_eq!((r.reading.cpu_rpm, r.state), (Some(0), State::Suspected));
    drop(controls);
    t.join().unwrap();
}

#[test]
fn no_command_while_alienware_command_center_runs() {
    let rules = Rules {
        conflict: || true,
        ..NO_RULES
    };
    let (controls, snapshots, t) = start_with(load(), Vec::new(), rules);
    controls.send(Control::Switch(Mode::GMode)).unwrap();
    let r = wait_for(&snapshots, |r| r.modes.problem.is_some());
    assert_eq!(r.modes.problem, Some(SwitchError::Conflict));
    assert_eq!(r.reading.profile, Some(Profile::Balanced));
    drop(controls);
    t.join().unwrap();
}

#[test]
fn an_untested_model_does_not_change_mode() {
    let other: Connect = Box::new(|| Ok(Box::new(Simulator::new(Scenario::OtherModel))));
    let (controls, snapshots, t) = start(other, Vec::new());
    assert!(!snapshots.recv_timeout(DEADLINE).unwrap().modes.available);
    controls.send(Control::Switch(Mode::GMode)).unwrap();
    let r = wait_for(&snapshots, |r| r.modes.problem.is_some());
    assert_eq!(r.modes.problem, Some(SwitchError::NotAvailable));
    drop(controls);
    t.join().unwrap();
}

#[test]
fn nothing_is_sent_while_asleep() {
    let (controls, snapshots, t) = start(load(), Vec::new());
    snapshots.recv_timeout(DEADLINE).unwrap();
    // The laptop starts to sleep right after the click.
    controls.send(Control::Switch(Mode::GMode)).unwrap();
    controls.send(Control::Suspend).unwrap();
    wait_for(&snapshots, |r| r.modes.switching == Some(Mode::GMode));
    let r = snapshots.recv_timeout(DEADLINE).unwrap();
    assert_eq!(r.reading.profile, Some(Profile::Balanced));
    assert_eq!(r.modes.problem, Some(SwitchError::NotConfirmed));
    controls.send(Control::Switch(Mode::Balanced)).unwrap();
    wait_for(&snapshots, |r| r.modes.switching == Some(Mode::Balanced));
    assert!(snapshots.recv_timeout(INTERVAL * 2).is_err());
    drop(controls);
    t.join().unwrap();
}

fn stuck_past() -> Vec<(Duration, Reading)> {
    let stuck = Reading {
        cpu_c: Some(91),
        cpu_rpm: Some(2_800),
        ..Reading::default()
    };
    (1..=15)
        .rev()
        .map(|i| (INTERVAL * i, stuck.clone()))
        .collect()
}

#[test]
fn a_stuck_fan_turns_g_mode_on_only_with_permission() {
    let stuck = || -> Connect { Box::new(|| Ok(Box::new(Simulator::new(Scenario::Stuck)))) };
    let (controls, snapshots, t) = start(stuck(), stuck_past());
    for _ in 0..3 {
        let r = snapshots.recv_timeout(DEADLINE).unwrap();
        assert_eq!((r.state, r.modes.switching), (State::Stuck, None));
    }
    drop(controls);
    t.join().unwrap();

    let rules = Rules {
        rescue: || true,
        ..NO_RULES
    };
    let (controls, snapshots, t) = start_with(stuck(), stuck_past(), rules);
    // The alert comes first, and does not wait for the command.
    let r = snapshots.recv_timeout(DEADLINE).unwrap();
    assert_eq!(
        (r.state, r.modes.switching),
        (State::Stuck, Some(Mode::GMode))
    );
    let r = snapshots.recv_timeout(DEADLINE).unwrap();
    assert!(r.modes.cooling && r.reading.profile == Some(Profile::GMode));
    drop(controls);
    t.join().unwrap();
}

#[test]
fn a_failed_rescue_is_not_repeated() {
    let refuses: Connect = Box::new(|| {
        let mut s = Simulator::new(Scenario::Stuck);
        s.fault = Some(Fault::Refuses);
        Ok(Box::new(s))
    });
    let rules = Rules {
        rescue: || true,
        ..NO_RULES
    };
    let (controls, snapshots, t) = start_with(refuses, stuck_past(), rules);
    snapshots.recv_timeout(DEADLINE).unwrap();
    for _ in 0..3 {
        let r = snapshots.recv_timeout(DEADLINE).unwrap();
        assert_eq!(r.modes.problem, Some(SwitchError::Refused));
        assert_eq!((r.modes.switching, r.modes.rescued), (None, false));
    }
    drop(controls);
    t.join().unwrap();
}

#[test]
fn a_hot_cpu_is_cooled_with_g_mode() {
    let rules = Rules {
        cool: || true,
        ..NO_RULES
    };
    let hot: Connect = Box::new(|| Ok(Box::new(Simulator::new(Scenario::Hot))));
    let (controls, snapshots, t) = start_with(hot, Vec::new(), rules);
    let (sent, r) = sent_until(&snapshots, |r| r.modes.cooling);
    assert_eq!(sent, [Mode::GMode]);
    assert!(!r.modes.rescued && r.modes.problem.is_none());
    let (sent, r) = sent_until(&snapshots, |r| {
        r.reading.profile == Some(Profile::Balanced) && r.modes.switching.is_none()
    });
    assert_eq!(sent, [Mode::Balanced]);
    assert!(!r.modes.cooling);
    drop(controls);
    t.join().unwrap();
}

#[test]
fn nothing_is_sent_right_after_waking_up() {
    let (controls, snapshots, t) = start_with(stopped(None), Vec::new(), RESTART);
    let (sent, _) = sent_until(&snapshots, |r| r.state == State::Suspected);
    assert_eq!(sent, []);
    controls.send(Control::Suspend).unwrap();
    controls.send(Control::Resume).unwrap();
    let woke = std::time::Instant::now();
    let first = snapshots.recv_timeout(Duration::from_secs(15)).unwrap();
    assert_eq!(first.modes.switching, None);
    let (sent, _) = sent_until(&snapshots, |r| r.modes.restarted);
    assert_eq!(sent, [Mode::Custom]);
    // The firmware rests for 10 s, and only then the 6 s at 0 RPM start to count.
    assert!(woke.elapsed() >= Duration::from_secs(16));
    drop(controls);
    t.join().unwrap();
}

fn stopped(fault: Option<Fault>) -> Connect {
    Box::new(move || {
        let mut s = Simulator::new(Scenario::Stopped);
        s.fault = fault;
        Ok(Box::new(s))
    })
}

const RESTART: Rules = Rules {
    restart: || true,
    ..NO_RULES
};

/// The modes FanSentry sent by itself, until the snapshot that satisfies the condition.
fn sent_until(
    snapshots: &Receiver<Snapshot>,
    found: impl Fn(&Snapshot) -> bool,
) -> (Vec<Mode>, Snapshot) {
    let sent = std::cell::RefCell::new(Vec::new());
    let last = wait_for(snapshots, |r| {
        sent.borrow_mut().extend(r.modes.switching);
        found(r)
    });
    (sent.into_inner(), last)
}

#[test]
fn a_stopped_fan_gets_custom() {
    let (controls, snapshots, t) = start_with(stopped(None), Vec::new(), RESTART);
    let (sent, r) = sent_until(&snapshots, |r| r.reading.cpu_rpm > Some(0));
    assert_eq!(sent, [Mode::Custom]);
    assert!(r.modes.restarted && !r.modes.rescued);
    assert_eq!(Mode::shown_by(&r.reading), Some(Mode::Custom));
    assert_eq!((r.state, r.modes.problem), (State::Normal, None));
    drop(controls);
    t.join().unwrap();
}

#[test]
fn g_mode_comes_only_after_custom_did_not_help() {
    // Even with the other option on, Custom goes first.
    let rules = Rules {
        rescue: || true,
        ..RESTART
    };
    let fault = Some(Fault::OnlyGModeTurns);
    let (controls, snapshots, t) = start_with(stopped(fault), Vec::new(), rules);
    let (sent, r) = sent_until(&snapshots, |r| r.reading.cpu_rpm > Some(0));
    assert_eq!(sent, [Mode::Custom, Mode::GMode]);
    assert!(r.modes.rescued && !r.modes.restarted);
    assert_eq!(r.reading.profile, Some(Profile::GMode));
    drop(controls);
    t.join().unwrap();
}

#[test]
fn a_stopped_graphics_card_fan_gets_custom() {
    let connect: Connect = Box::new(|| Ok(Box::new(Simulator::new(Scenario::GpuFanStopped))));
    let (controls, snapshots, t) = start_with(connect, Vec::new(), RESTART);
    let (sent, r) = sent_until(&snapshots, |r| r.reading.gpu_rpm > Some(0));
    assert_eq!(sent, [Mode::Custom]);
    assert_eq!(r.state, State::Normal);
    drop(controls);
    t.join().unwrap();
}

/// Two monitors at the same time: the wait is long.
#[test]
fn fans_that_never_come_back_hibernate_the_laptop_unless_the_person_cancels() {
    let rules = Rules {
        hibernate: || true,
        ..RESTART
    };
    let connect = || -> Connect { Box::new(|| Ok(Box::new(Simulator::new(Scenario::Emergency)))) };
    let (controls, snapshots, t) = start_with(connect(), Vec::new(), rules);
    let (other, canceled, u) = start_with(connect(), Vec::new(), rules);
    let (sent, r) = sent_until(&snapshots, |r| r.modes.hibernating.is_some());
    assert_eq!(sent[..2], [Mode::Custom, Mode::GMode]);
    assert!(r.modes.hibernating >= Some(50));
    wait_for(&canceled, |r| r.modes.hibernating.is_some());
    other.send(Control::Stay).unwrap();
    wait_for(&canceled, |r| r.modes.hibernating.is_none());
    wait_for(&snapshots, |r| r.modes.hibernating == Some(0));
    // Said only once.
    let next = snapshots.recv_timeout(DEADLINE * 8).unwrap();
    assert_eq!(next.modes.hibernating, None);
    while let Ok(r) = canceled.try_recv() {
        assert_eq!(r.modes.hibernating, None);
    }
    drop((controls, other));
    t.join().unwrap();
    u.join().unwrap();
}

/// The case that led to Custom: G-Mode off on a cold laptop, without and with the help.
#[test]
fn leaving_g_mode_cold_ends_in_custom_with_the_fans_turning() {
    let cool: Connect = Box::new(|| Ok(Box::new(Simulator::new(Scenario::Cool))));
    let (controls, snapshots, t) = start_with(cool, Vec::new(), RESTART);
    controls.send(Control::Switch(Mode::Balanced)).unwrap();
    wait_for(&snapshots, |r| r.reading.cpu_rpm == Some(0));
    let (sent, r) = sent_until(&snapshots, |r| {
        r.modes.restarted && r.reading.cpu_rpm > Some(0)
    });
    assert_eq!(sent, [Mode::Custom]);
    assert_eq!((r.reading.cpu_rpm, r.state), (Some(3_485), State::Normal));
    // Chosen by the person, it never stops at all.
    controls.send(Control::Switch(Mode::GMode)).unwrap();
    wait_for(&snapshots, |r| r.reading.cpu_rpm == Some(5_000));
    controls.send(Control::Switch(Mode::Custom)).unwrap();
    let r = wait_for(&snapshots, |r| {
        r.modes.switching.is_none() && Mode::shown_by(&r.reading) == Some(Mode::Custom)
    });
    assert_ne!(r.reading.cpu_rpm, Some(0));
    drop(controls);
    t.join().unwrap();
}

/// Fans already at 0 RPM get time to answer to the boost before G-Mode comes on.
#[test]
fn custom_gets_time_to_start_a_stopped_fan() {
    let (controls, snapshots, t) = start_with(stopped(Some(Fault::FansStay)), Vec::new(), RESTART);
    controls.send(Control::Switch(Mode::Custom)).unwrap();
    wait_for(&snapshots, |r| r.reading.boost == Some([QUIET_BOOST; 2]));
    let began = std::time::Instant::now();
    wait_for(&snapshots, |r| r.modes.switching == Some(Mode::GMode));
    assert!(began.elapsed() >= Duration::from_secs(10));
    drop(controls);
    t.join().unwrap();
}

/// What happened on the laptop on 2026-12-28: both fans at 0 RPM right after it was turned on.
#[test]
fn a_laptop_just_turned_on_goes_to_custom_at_the_first_reading() {
    let rules = Rules {
        start: || true,
        ..RESTART
    };
    let (controls, snapshots, t) = start_with(stopped(None), Vec::new(), rules);
    let first = snapshots.recv_timeout(DEADLINE).unwrap();
    assert_eq!(first.modes.switching, Some(Mode::Custom));
    let (sent, r) = sent_until(&snapshots, |r| r.reading.cpu_rpm > Some(0));
    assert_eq!(Mode::shown_by(&r.reading), Some(Mode::Custom));
    assert!(sent.len() <= 1, "{sent:?}");
    // The person has the last word.
    controls.send(Control::Switch(Mode::GMode)).unwrap();
    let r = wait_for(&snapshots, |r| r.reading.cpu_rpm >= Some(5_000));
    assert_eq!(r.modes.switching, None);
    drop(controls);
    t.join().unwrap();
}

#[test]
fn a_game_changes_the_fans_only_while_it_runs() {
    let cool: Connect = Box::new(|| Ok(Box::new(Simulator::new(Scenario::Cool))));
    let (controls, snapshots, t) = start_with(cool, Vec::new(), RESTART);
    controls.send(Control::Switch(Mode::Custom)).unwrap();
    let shows = |mode| {
        wait_for(&snapshots, |r| {
            r.modes.switching.is_none() && Mode::shown_by(&r.reading) == Some(mode)
        })
    };
    shows(Mode::Custom);
    controls.send(Control::Game(Some(Mode::GMode))).unwrap();
    assert_eq!(shows(Mode::GMode).modes.problem, None);
    controls.send(Control::Game(None)).unwrap();
    assert_eq!(shows(Mode::Custom).reading.boost, Some([QUIET_BOOST; 2]));
    // Straight from one game to another, as the tray says it, and then out.
    controls.send(Control::Game(Some(Mode::Balanced))).unwrap();
    shows(Mode::Balanced);
    controls.send(Control::Game(None)).unwrap();
    controls.send(Control::Game(Some(Mode::GMode))).unwrap();
    shows(Mode::GMode);
    controls.send(Control::Game(None)).unwrap();
    shows(Mode::Custom);
    drop(controls);
    t.join().unwrap();
}

#[test]
fn custom_speeds_up_on_a_warm_laptop() {
    let warm: Connect = Box::new(|| {
        let mut s = Simulator::new(Scenario::Cool);
        s.fault = Some(Fault::Heats(84));
        Ok(Box::new(s))
    });
    let (controls, snapshots, t) = start_with(warm, Vec::new(), NO_RULES);
    controls.send(Control::Switch(Mode::Custom)).unwrap();
    wait_for(&snapshots, |r| r.reading.boost == Some([QUIET_BOOST; 2]));
    let r = wait_for(&snapshots, |r| r.reading.boost == Some([WARM_BOOST; 2]));
    assert_eq!((r.modes.switching, r.modes.problem), (None, None));
    assert_eq!(r.reading.cpu_rpm, Some(4_182));
    drop(controls);
    t.join().unwrap();
}

/// A low choice may not be enough for a fan at 0 RPM, so it only counts once the fans turn.
#[test]
fn a_low_choice_starts_a_stopped_fan_with_the_default() {
    let rules = Rules {
        levels: || Levels::from_steps([3, 4]),
        ..RESTART
    };
    let cool: Connect = Box::new(|| Ok(Box::new(Simulator::new(Scenario::Cool))));
    let (controls, snapshots, t) = start_with(cool, Vec::new(), rules);
    controls.send(Control::Switch(Mode::Custom)).unwrap();
    let r = wait_for(&snapshots, |r| r.reading.boost > Some([0; 2]));
    assert_eq!(r.reading.boost, Some([51, 68]));
    controls.send(Control::Switch(Mode::Balanced)).unwrap();
    wait_for(&snapshots, |r| r.reading.cpu_rpm == Some(0));
    let r = wait_for(&snapshots, |r| r.modes.restarted);
    assert_eq!(r.reading.boost, Some([QUIET_BOOST; 2]));
    let r = wait_for(&snapshots, |r| r.reading.boost != Some([QUIET_BOOST; 2]));
    assert_eq!(r.reading.boost, Some([51, 68]));
    assert_eq!((r.modes.switching, r.modes.problem), (None, None));
    drop(controls);
    t.join().unwrap();
}

#[test]
fn a_refused_command_does_not_stop_the_tries() {
    let refuses = stopped(Some(Fault::Refuses));
    let (controls, snapshots, t) = start_with(refuses, Vec::new(), RESTART);
    let (sent, r) = sent_until(&snapshots, |r| r.modes.switching == Some(Mode::GMode));
    assert_eq!(sent, [Mode::Custom, Mode::GMode]);
    assert!(!r.modes.restarted && r.modes.problem == Some(SwitchError::Refused));
    drop(controls);
    t.join().unwrap();
}

#[test]
fn a_stopped_fan_is_left_alone_without_permission_or_with_the_other_program_open() {
    let conflict = Rules {
        conflict: || true,
        ..RESTART
    };
    for rules in [NO_RULES, conflict] {
        let (controls, snapshots, t) = start_with(stopped(None), Vec::new(), rules);
        wait_for(&snapshots, |r| r.state == State::Stuck);
        for _ in 0..3 {
            let r = snapshots.recv_timeout(DEADLINE).unwrap();
            assert_eq!((r.state, r.modes.switching), (State::Stuck, None));
        }
        drop(controls);
        t.join().unwrap();
    }
}

#[test]
fn a_fan_that_does_not_follow_g_mode_is_reported() {
    let stays: Connect = Box::new(|| {
        let mut s = Simulator::new(Scenario::Load);
        s.fault = Some(Fault::FansStay);
        Ok(Box::new(s))
    });
    let (controls, snapshots, t) = start(stays, Vec::new());
    controls.send(Control::Switch(Mode::GMode)).unwrap();
    let r = wait_for(&snapshots, |r| r.modes.problem.is_some());
    assert_eq!(r.modes.problem, Some(SwitchError::FanDidNotFollow));
    assert_eq!(r.reading.profile, Some(Profile::GMode));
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
