//! Switching modes, with everything that can go wrong. No hardware is involved.

use fansentry_core::mode::{switch, Command, Mode, SwitchError};
use fansentry_core::{Inventory, Profile, Reading, Source};
use fansentry_sim::{Fault, Scenario, Simulator};
use std::time::Duration;

fn change(s: &mut Simulator, mode: Mode) -> Result<(), SwitchError> {
    let balanced = Inventory::discover(&mut Simulator::new(Scenario::Idle))
        .unwrap()
        .balanced
        .unwrap();
    let mut waited = Duration::ZERO;
    let result = switch(s, balanced, mode, BOOST, &mut |time| {
        waited += time;
        true
    });
    assert!(waited < Duration::from_secs(10), "waited {waited:?}");
    result
}

fn state(s: &mut Simulator) -> (Option<Profile>, Option<bool>) {
    let i = Inventory::discover(&mut Simulator::new(Scenario::Idle)).unwrap();
    let r = Reading::take(s, &i);
    (r.profile, r.g_mode)
}

const BOOST: [u8; 2] = [85; 2];
const BALANCED: (Option<Profile>, Option<bool>) = (Some(Profile::Balanced), Some(false));
const G_MODE: (Option<Profile>, Option<bool>) = (Some(Profile::GMode), Some(true));

fn toggles(s: &Simulator) -> usize {
    let toggle = |c: &&Command| **c == Command::ToggleGameShift;
    s.commands.iter().filter(toggle).count()
}

#[test]
fn goes_to_g_mode_and_back() {
    let mut s = Simulator::new(Scenario::Load);
    assert_eq!(change(&mut s, Mode::GMode), Ok(()));
    assert_eq!((state(&mut s), s.commands.len()), (G_MODE, 2));
    // Asking again sends nothing: a toggle here would turn it off.
    assert_eq!(change(&mut s, Mode::GMode), Ok(()));
    assert_eq!((state(&mut s), s.commands.len()), (G_MODE, 2));
    assert_eq!(change(&mut s, Mode::Balanced), Ok(()));
    assert_eq!((state(&mut s), s.commands.len()), (BALANCED, 4));
}

fn sent(s: &Simulator) -> Vec<(&'static str, u32)> {
    s.commands.iter().map(|c| c.call()).collect()
}

const THERMAL: &str = "Thermal_Control";
const SHIFT: (&str, u32) = ("GameShiftStatus", 1);

/// The boost comes after the profile on the way in, and leaves after the next mode is on.
#[test]
fn custom_is_balanced_with_a_boost() {
    let mut s = Simulator::new(Scenario::Cool);
    assert_eq!(change(&mut s, Mode::Custom), Ok(()));
    let on = [(THERMAL, 0x0055_3202), (THERMAL, 0x0055_3302)];
    assert_eq!(sent(&s), [SHIFT, (THERMAL, 0x9701), on[0], on[1]]);
    assert_eq!((state(&mut s), s.boost), (BALANCED, [85, 85]));
    // Again: nothing to do.
    s.commands.clear();
    assert_eq!(change(&mut s, Mode::Custom), Ok(()));
    assert!(s.commands.is_empty());

    let off = [(THERMAL, 0x3202), (THERMAL, 0x3302)];
    assert_eq!(change(&mut s, Mode::Balanced), Ok(()));
    assert_eq!((sent(&s), s.boost), (off.to_vec(), [0, 0]));
    change(&mut s, Mode::Custom).unwrap();
    s.commands.clear();
    assert_eq!(change(&mut s, Mode::GMode), Ok(()));
    assert_eq!(sent(&s), [SHIFT, (THERMAL, 0xAB01), off[0], off[1]]);
    assert_eq!((state(&mut s), s.boost), (G_MODE, [0, 0]));
}

#[test]
fn a_boost_that_fails_is_reported_and_never_blocks_g_mode() {
    let mut s = Simulator::new(Scenario::Cool);
    s.fault = Some(Fault::IgnoresBoost);
    let failed = Err(SwitchError::NotConfirmed);
    assert_eq!(change(&mut s, Mode::Custom), failed);
    assert_eq!(state(&mut s), BALANCED);
    s.boost = [85, 85];
    assert_eq!(change(&mut s, Mode::Balanced), failed);
    assert_eq!(change(&mut s, Mode::GMode), Ok(()));
    assert_eq!(state(&mut s), G_MODE);
}

/// The laptop goes to sleep between the profile and the boost.
#[test]
fn no_boost_goes_out_after_the_go_ahead_ends() {
    let balanced = Inventory::discover(&mut Simulator::new(Scenario::Idle)).unwrap();
    let mut s = Simulator::new(Scenario::Load);
    let result = switch(
        &mut s,
        balanced.balanced.unwrap(),
        Mode::Custom,
        BOOST,
        &mut |_| false,
    );
    assert_eq!(result, Err(SwitchError::NotConfirmed));
    assert!(s.commands.is_empty());
}

#[test]
fn the_g_key_does_not_confuse_the_switch() {
    let mut s = Simulator::new(Scenario::Load);
    s.press_g_key();
    assert_eq!(change(&mut s, Mode::GMode), Ok(()));
    assert_eq!((state(&mut s), toggles(&s)), (G_MODE, 0));
    s.press_g_key();
    assert_eq!(change(&mut s, Mode::Balanced), Ok(()));
    assert_eq!((state(&mut s), toggles(&s)), (BALANCED, 0));
}

#[test]
fn leaves_the_custom_profile_of_another_program() {
    let mut s = Simulator::new(Scenario::Load);
    s.set_profile(0x00);
    assert_eq!(change(&mut s, Mode::Balanced), Ok(()));
    assert_eq!((state(&mut s), toggles(&s)), (BALANCED, 0));
}

#[test]
fn every_failure_is_reported_and_ends_in_balanced() {
    for (fault, expected) in [
        (Fault::Refuses, SwitchError::Refused),
        (Fault::IgnoresToggle, SwitchError::NotConfirmed),
        (Fault::IgnoresProfile, SwitchError::NotConfirmed),
    ] {
        let mut s = Simulator::new(Scenario::Load);
        s.fault = Some(fault);
        assert_eq!(change(&mut s, Mode::GMode), Err(expected), "{fault:?}");
        assert_eq!(state(&mut s), BALANCED, "{fault:?}");
        assert!(s.commands.len() <= 3, "{fault:?}: {:?}", s.commands);
    }
}

#[test]
fn nothing_else_is_sent_to_an_interface_that_stopped_replying() {
    let mut s = Simulator::new(Scenario::Load);
    s.fault = Some(Fault::GoesSilent);
    assert_eq!(change(&mut s, Mode::GMode), Err(SwitchError::NoReply));
    assert_eq!(s.commands.len(), 1);
    let mut s = Simulator::new(Scenario::Silent);
    assert_eq!(change(&mut s, Mode::GMode), Err(SwitchError::NoReply));
    assert!(s.commands.is_empty());
}

/// The laptop goes to sleep between the two commands.
#[test]
fn nothing_goes_out_after_the_go_ahead_ends() {
    let mut s = Simulator::new(Scenario::Load);
    let balanced = Inventory::discover(&mut s).unwrap().balanced.unwrap();
    let mut left = 1;
    let result = switch(&mut s, balanced, Mode::GMode, BOOST, &mut |_| {
        left -= 1;
        left >= 0
    });
    assert_eq!(result, Err(SwitchError::NotConfirmed));
    assert_eq!(s.commands, [Command::ToggleGameShift]);
}

/// The first reading fails: the profile of another program stays as it was.
#[test]
fn a_mode_nobody_touched_is_left_alone() {
    let mut s = Simulator::new(Scenario::Load);
    let balanced = Inventory::discover(&mut s).unwrap().balanced.unwrap();
    s.set_profile(0);
    s.failing_reads = 1;
    let result = switch(&mut s, balanced, Mode::GMode, BOOST, &mut |_| true);
    assert!(result.is_err());
    assert!(s.commands.is_empty());
}

#[test]
fn an_unknown_state_is_never_toggled() {
    let mut s = Simulator::new(Scenario::Faulty);
    assert_eq!(change(&mut s, Mode::GMode), Err(SwitchError::Refused));
    assert!(s.commands.is_empty());
}

#[test]
fn other_models_stay_read_only() {
    let mut s = Simulator::new(Scenario::OtherModel);
    assert_eq!(Inventory::discover(&mut s).unwrap().balanced, None);
    struct ReadOnly;
    impl Source for ReadOnly {
        fn query(
            &mut self,
            _: fansentry_core::Query,
            _: u8,
        ) -> Result<u32, fansentry_core::ReadError> {
            Ok(0)
        }
    }
    assert!(ReadOnly.command(Command::ToggleGameShift).is_err());
}
