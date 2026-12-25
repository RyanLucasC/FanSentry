//! Background reading for the tray and the window. It only delivers snapshots.

use crate::mode::{refresh, switch, Mode, ModeStatus, SwitchError, G_MODE_RPM};
use crate::{
    tr, trf, Detector, Emergency, History, Inventory, Profile, ReadError, Reading, Source, State,
};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

const INTERVAL: Duration = Duration::from_secs(2);
/// After waking up, the firmware needs a moment before it answers properly.
const SETTLE: Duration = Duration::from_secs(10);

/// While not connected, how often the failure is reported again.
const NOT_CONNECTED: Duration = Duration::from_secs(10);
/// If Windows gives up on sleeping, reading resumes by itself after this.
const MAX_SLEEP: Duration = Duration::from_secs(30);
/// A longer silence means the monitor stopped. Whoever shows the data must say so.
pub const SILENCE: Duration = Duration::from_secs(60);

/// How long the fan has to follow G-Mode. It was measured at 10 s.
const FOLLOW: Duration = Duration::from_secs(20);
/// After a change of mode the firmware reports 0 RPM for about 6 s, with the fans still running.
const SETTLING: Duration = Duration::from_secs(10);
/// After G-Mode was tried on a stopped fan and failed, the pause before the next try.
const RETRY: Duration = Duration::from_secs(30);
/// Balanced once, then G-Mode three times. After that, one try for each `RELAPSE`.
const QUICK_RESTARTS: u32 = 4;
/// A fan that stops again within this time goes straight to G-Mode: Balanced did not hold.
const RELAPSE: Duration = Duration::from_secs(600);
/// At 0 RPM for this long a fan has stopped, a known fault of the G15 5515: only G-Mode got it going.
/// It counts at any temperature: a cool CPU went from 56 to 78 degrees in 4 s with the fans stopped.
const HALTED_FOR: Duration = Duration::from_secs(6);
/// Above this for `HOT_FOR`, G-Mode comes on to cool the CPU. In a day of use, half of the times
/// the G15 5515 went over 90 degrees it was a peak shorter than this.
const HOT_C: u8 = 90;
const HOT_FOR: Duration = Duration::from_secs(10);
/// Down to this for `COOL_FOR`, Balanced comes back.
const COOL_C: u8 = 70;
const COOL_FOR: Duration = Duration::from_secs(30);
/// After the person left G-Mode, only cooling down to this lets the heat turn it on again.
const REARM_C: u8 = 80;
/// Pause after a switch for the heat failed.
const HEAT_RETRY: Duration = Duration::from_secs(60);
/// On a tested laptop whose modes could not be read, how often they are looked for again.
const REDISCOVER: Duration = Duration::from_secs(60);
/// How long a failed switch stays on screen.
const SHOW_PROBLEM: Duration = Duration::from_secs(60);

pub enum Control {
    /// The person chose a mode.
    Switch(Mode),
    /// The person does not want the laptop to hibernate.
    Stay,
    Suspend,
    Resume,
    Stop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub reading: Reading,
    pub state: State,
    pub problem: Option<String>,
    pub modes: ModeStatus,
    /// The mode has just changed and the speeds are not known yet. Not a failure.
    pub settling: bool,
}

impl Snapshot {
    pub fn initial() -> Snapshot {
        Snapshot {
            reading: Reading::default(),
            state: State::Normal,
            problem: Some(tr("Connecting...", "Conectando...", "Conectando...").into()),
            modes: ModeStatus::default(),
            settling: false,
        }
    }
}

/// Watches the monitor itself: if it stops, the last numbers must not stay on screen as current.
pub struct Watchdog {
    last: Instant,
    beat: Instant,
}

impl Default for Watchdog {
    fn default() -> Watchdog {
        Watchdog {
            last: Instant::now(),
            beat: Instant::now(),
        }
    }
}

impl Watchdog {
    pub fn heard(&mut self, now: Instant) {
        self.last = now;
    }

    /// Call every few seconds. Returns the alert when the monitor has gone silent.
    pub fn check(&mut self, now: Instant) -> Option<Snapshot> {
        // If this very check was late, the laptop was asleep, not the monitor.
        if now.saturating_duration_since(self.beat) > MAX_SLEEP {
            self.last = now;
        }
        self.beat = now;
        (now.saturating_duration_since(self.last) > SILENCE).then(|| Snapshot {
            reading: Reading::default(),
            state: State::NoReading,
            problem: Some(
                tr(
                    "the monitor stopped; close FanSentry and open it again",
                    "o monitor parou; feche e abra o FanSentry",
                    "el monitor se detuvo; cierra FanSentry y ábrelo de nuevo",
                )
                .into(),
            ),
            modes: ModeStatus::default(),
            settling: false,
        })
    }
}

/// Finds the false zeros after a change of mode, whoever made it.
#[derive(Default)]
struct Settling {
    profile: Option<Profile>,
    g_mode: Option<bool>,
    changed: Option<Duration>,
}

impl Settling {
    /// Takes the false zeros out of the reading. Returns whether the CPU fan and the graphics card
    /// fan had one.
    fn clean(&mut self, now: Duration, reading: &mut Reading) -> (bool, bool) {
        // A failed reading of the mode is not a change of mode.
        let profile = reading.profile.or(self.profile);
        let g_mode = reading.g_mode.or(self.g_mode);
        if (self.profile.is_some() && self.profile != profile)
            || (self.g_mode.is_some() && self.g_mode != g_mode)
        {
            self.changed = Some(now);
        }
        (self.profile, self.g_mode) = (profile, g_mode);
        let recent = |at| now.saturating_sub(at) < SETTLING;
        if !self.changed.is_some_and(recent) {
            return (false, false);
        }
        let clean = |rpm: &mut Option<u16>| rpm.take_if(|v| *v == 0).is_some();
        (clean(&mut reading.cpu_rpm), clean(&mut reading.gpu_rpm))
    }
}

/// What the monitor asks before it changes the mode.
#[derive(Clone, Copy)]
pub struct Rules {
    /// Is Alienware Command Center running? Two programs must not command the same fans.
    pub conflict: fn() -> bool,
    /// Did the person allow turning G-Mode on by itself when a fan gets stuck?
    pub rescue: fn() -> bool,
    /// Get a stopped fan going again? Sends Balanced once more and, if the fan stays at 0 RPM,
    /// turns G-Mode on.
    pub restart: fn() -> bool,
    /// Turn G-Mode on while the CPU is too hot, and Balanced again once it cools down?
    pub cool: fn() -> bool,
    /// Hibernate if nothing else works? The monitor only counts: whoever gets the snapshot acts.
    pub hibernate: fn() -> bool,
}

/// Why the mode is about to change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reason {
    Person,
    /// A stuck or stopped fan.
    Fan,
    /// The CPU got too hot, or cooled down after that.
    Heat,
}

/// The switches of this run and what is still to be checked about them.
#[derive(Default)]
struct Switcher {
    status: ModeStatus,
    /// When G-Mode was confirmed, until the fan follows it.
    following: Option<Duration>,
    problem_since: Duration,
    /// Already tried for the current stuck fan: a second try would not help.
    rescue_tried: bool,
    /// Tries to get a stopped fan going, and when the last one was.
    restarts: u32,
    restarted_at: Duration,
    /// The CPU fan, or the one of the graphics card, is at 0 RPM.
    zero_since: [Option<Duration>; 2],
    hot_since: Option<Duration>,
    cool_since: Option<Duration>,
    /// G-Mode already came on for this heat.
    heat_tried: bool,
    /// No switch for the heat before this.
    heat_from: Duration,
}

impl Switcher {
    fn fail(&mut self, now: Duration, e: SwitchError) {
        (self.status.problem, self.problem_since) = (Some(e), now);
    }

    /// Looks at a new reading. Returns the mode to send, if the fan or the heat needs it.
    fn observe(
        &mut self,
        now: Duration,
        reading: &Reading,
        state: State,
        rules: Rules,
    ) -> Option<(Mode, Reason)> {
        let in_g_mode = reading.profile == Some(Profile::GMode);
        if now.saturating_sub(self.problem_since) >= SHOW_PROBLEM {
            self.status.problem = None;
        }
        if let (Some(since), Some(rpm)) = (self.following, reading.cpu_rpm) {
            if rpm >= G_MODE_RPM || (reading.profile.is_some() && !in_g_mode) {
                self.following = None;
            } else if now.saturating_sub(since) >= FOLLOW {
                self.following = None;
                self.fail(now, SwitchError::FanDidNotFollow);
            }
        }
        if reading.profile.is_some() && !in_g_mode {
            (self.status.rescued, self.status.cooling) = (false, false);
        }
        if in_g_mode {
            self.status.restarted = false;
        }
        for (since, rpm) in self.zero_since.iter_mut().zip(reading.fans()) {
            match rpm {
                Some(0) => {
                    since.get_or_insert(now);
                }
                // Without a speed, nothing is known yet.
                None => {}
                Some(_) => *since = None,
            }
        }
        let zeros = self.zero_since.into_iter().flatten();
        let halted = zeros
            .clone()
            .any(|since| now.saturating_sub(since) >= HALTED_FOR);
        if state == State::Normal {
            self.rescue_tried = false;
        }
        if state == State::Normal
            && reading.cpu_rpm.is_some_and(|rpm| rpm > 0)
            && zeros.count() == 0
        {
            if now.saturating_sub(self.restarted_at) >= RELAPSE {
                (self.restarts, self.status.restarted) = (0, false);
            }
            // It turned for a while: stopping again is a new problem, without the long pause.
            self.restarts = self.restarts.min(1);
        }
        if let Some(change) = self.heat(now, reading, rules) {
            return Some(change);
        }
        if (state.is_alert() || halted)
            && self.status.available
            && reading.fan_stopped()
            && (rules.restart)()
        {
            match reading.profile {
                // Only Game Shift may be on, from a change that stopped halfway: still to be helped.
                Some(Profile::Balanced) => {
                    let pause = match self.restarts {
                        0 => Duration::ZERO,
                        1 => SETTLING,
                        2..QUICK_RESTARTS => RETRY,
                        _ => RELAPSE,
                    };
                    let due = now.saturating_sub(self.restarted_at) >= pause;
                    if due && !(rules.conflict)() {
                        (self.restarts, self.restarted_at) = (self.restarts + 1, now);
                        let mode = if self.restarts == 1 {
                            Mode::Balanced
                        } else {
                            Mode::GMode
                        };
                        return Some((mode, Reason::Fan));
                    }
                    if self.restarts < QUICK_RESTARTS {
                        return None;
                    }
                }
                // The next reading tells which mode it is in.
                None => return None,
                Some(_) => {}
            }
        }
        let rescue = state == State::Stuck
            && self.status.available
            && !in_g_mode
            // Without a speed, the fan may be coming back from a change of mode.
            && reading.cpu_rpm.is_some()
            && !self.rescue_tried
            // The person went back to Balanced with the CPU still hot.
            && !self.heat_tried
            && (rules.rescue)()
            // Tried again as soon as the other program closes.
            && !(rules.conflict)();
        if !rescue {
            return None;
        }
        self.rescue_tried = true;
        if reading.fan_stopped() {
            return Some((Mode::GMode, Reason::Fan));
        }
        // A slow fan: Balanced comes back once the CPU cools down.
        self.heat_tried = true;
        Some((Mode::GMode, Reason::Heat))
    }

    /// Cools a hot CPU with G-Mode, and goes back to Balanced after that.
    fn heat(&mut self, now: Duration, reading: &Reading, rules: Rules) -> Option<(Mode, Reason)> {
        let since = |began: &mut Option<Duration>, holds: bool| {
            if !holds {
                *began = None;
                return Duration::ZERO;
            }
            now.saturating_sub(*began.get_or_insert(now))
        };
        let hot = since(
            &mut self.hot_since,
            reading.cpu_c.is_some_and(|c| c > HOT_C),
        );
        let cool = since(
            &mut self.cool_since,
            // Only counts once the fan really follows G-Mode.
            reading.profile == Some(Profile::GMode)
                && reading.cpu_rpm.is_some_and(|rpm| rpm >= G_MODE_RPM)
                && reading.gpu_rpm != Some(0)
                && reading.cpu_c.is_some_and(|c| c <= COOL_C),
        );
        if reading.cpu_c.is_some_and(|c| c <= REARM_C) {
            self.heat_tried = false;
        }
        if !self.status.available || now < self.heat_from {
            return None;
        }
        match reading.profile {
            // Only the G-Mode that came on for the heat. The one of the person stays, and so does the
            // one that got a stopped fan going: Balanced stopped it again 24 s after coming back.
            Some(Profile::GMode) => {
                (self.status.cooling && cool >= COOL_FOR && !(rules.conflict)())
                    .then_some((Mode::Balanced, Reason::Heat))
            }
            Some(Profile::Balanced)
                if hot >= HOT_FOR && !self.heat_tried && (rules.cool)() && !(rules.conflict)() =>
            {
                self.heat_tried = true;
                // With a stopped fan, going back to Balanced could stop it again.
                let stopped = reading.fan_stopped();
                Some((
                    Mode::GMode,
                    if stopped { Reason::Fan } else { Reason::Heat },
                ))
            }
            _ => None,
        }
    }

    fn switch(
        &mut self,
        opened: Option<&mut (Box<dyn Source>, Inventory)>,
        (mode, why): (Mode, Reason),
        began: Instant,
        rules: Rules,
        pause: &mut dyn FnMut(Duration) -> bool,
    ) {
        (self.following, self.status.problem) = (None, None);
        let result = match opened {
            Some((source, inventory)) => match inventory.balanced {
                Some(_) if (rules.conflict)() => Err(SwitchError::Conflict),
                // Already in Balanced, where a plain switch would send nothing.
                Some(b) if (mode, why) == (Mode::Balanced, Reason::Fan) => {
                    refresh(source.as_mut(), b, pause)
                }
                Some(b) => switch(source.as_mut(), b, mode, pause),
                None => Err(SwitchError::NotAvailable),
            },
            None => Err(SwitchError::NotAvailable),
        };
        let now = began.elapsed();
        let acted = |reason, to| result.is_ok() && (why, mode) == (reason, to);
        self.status.rescued = acted(Reason::Fan, Mode::GMode);
        self.status.restarted = acted(Reason::Fan, Mode::Balanced);
        // If going back failed, the G-Mode that is still on is the one for the heat.
        let going_back = why == Reason::Heat && mode == Mode::Balanced;
        self.status.cooling = acted(Reason::Heat, Mode::GMode) || (going_back && result.is_err());
        if why == Reason::Heat && result.is_err() {
            (self.heat_tried, self.heat_from) = (false, now + HEAT_RETRY);
        }
        match result {
            Ok(()) if mode == Mode::GMode => self.following = Some(now),
            Ok(()) => {}
            Err(e) => self.fail(now, e),
        }
    }

    /// The laptop woke up: what was being watched before the sleep is over.
    fn wake(&mut self, now: Duration) {
        (self.following, self.rescue_tried, self.restarts) = (None, false, 0);
        self.status.restarted = false;
        (self.hot_since, self.cool_since, self.zero_since) = (None, None, [None; 2]);
        // A failure from right before the sleep has not been seen yet.
        self.problem_since = now;
    }
}

pub type Connect = Box<dyn FnMut() -> Result<Box<dyn Source>, ReadError> + Send>;

/// `past` holds recent readings with the age of each one, oldest first.
/// Runs until it receives `Stop` or the owner of the controls goes away.
pub fn run(
    mut connect: Connect,
    path: Option<PathBuf>,
    timestamp: fn() -> String,
    past: &[(Duration, Reading)],
    rules: Rules,
    controls: Receiver<Control>,
    deliver: impl Fn(Snapshot),
) {
    let began = Instant::now();
    let mut detector = Detector::default();
    let base = past.first().map_or(Duration::ZERO, |(age, _)| *age);
    let mut laptop: Option<Inventory> = None;
    let mut opened: Option<(Box<dyn Source>, Inventory)> = None;
    let mut history = None;
    let mut switcher = Switcher::default();
    let mut emergency = Emergency::default();
    let (mut settling, mut state) = (Settling::default(), State::Normal);
    let mut wanted: Option<(Mode, Reason)> = None;
    // Controls that arrived during a switch, still to be handled.
    let mut pending = VecDeque::new();
    // Each attempt may leave a thread stuck inside Windows: the pause doubles, up to half an hour.
    let (mut attempts, mut next_try, mut reason) = (0u32, Duration::ZERO, ReadError::NoReply);
    let mut next_look = REDISCOVER;
    loop {
        if opened.is_none() && began.elapsed() >= next_try {
            let new = connect().and_then(|mut f| {
                let i = Inventory::discover(f.as_mut())?;
                Ok((f, i))
            });
            match new {
                Ok(c) => {
                    // The limit depends on the model, so the past is only judged after connecting.
                    if laptop.is_none() {
                        detector = Detector::for_laptop(&c.1);
                        for (age, reading) in past {
                            detector.observe(base.saturating_sub(*age), reading);
                        }
                    }
                    laptop = Some(c.1.clone());
                    opened = Some(c);
                    attempts = 0;
                }
                Err(e) => {
                    let pause = NOT_CONNECTED * 2u32.pow(attempts.min(8));
                    next_try = began.elapsed() + pause.min(Duration::from_secs(1_800));
                    attempts += 1;
                    reason = e;
                }
            }
        }
        if let Some((source, inventory)) = &mut opened {
            // A bad reply while the laptop was starting must not take the modes away for good.
            if inventory.measured && inventory.balanced.is_none() && began.elapsed() >= next_look {
                next_look = began.elapsed() + REDISCOVER;
                if let Ok(new) = Inventory::discover(source.as_mut()) {
                    if new.balanced.is_some() {
                        laptop = Some(new.clone());
                        *inventory = new;
                    }
                }
            }
        }
        if let Some(change) = wanted.take() {
            let mut pause = |time| {
                std::thread::sleep(time);
                pending.extend(controls.try_iter());
                !pending
                    .iter()
                    .any(|c| matches!(c, Control::Suspend | Control::Resume))
            };
            switcher.switch(opened.as_mut(), change, began, rules, &mut pause);
            let problem = switcher.status.problem;
            if switcher.status.restarted
                || problem.is_some_and(|e| {
                    !matches!(e, SwitchError::Conflict | SwitchError::NotAvailable)
                })
            {
                // Balanced was sent again, or the mode changed and went back: the readings do not
                // show either.
                settling.changed = Some(began.elapsed());
            }
        }
        let (mut reading, mut wait) = match &mut opened {
            Some((source, inventory)) => (Reading::take(source.as_mut(), inventory), INTERVAL),
            None => (
                Reading {
                    failures: vec![(tr("connection", "conexão", "conexión"), reason.clone())],
                    ..Reading::default()
                },
                NOT_CONNECTED,
            ),
        };
        let failed = !reading.failures.is_empty();
        let (cpu_settles, gpu_settles) = settling.clean(began.elapsed(), &mut reading);
        if !cpu_settles {
            state = detector.observe(base + began.elapsed(), &reading);
        }
        let recorded = record(&mut history, path.as_ref(), &timestamp(), &reading, state);
        let problem = match (reading.failures.first(), recorded) {
            (Some((name, e)), _) => Some(format!("{name}: {e}")),
            (None, Err(e)) => Some(trf!(
                "history not recorded: {e}",
                "histórico não gravado: {e}",
                "historial no guardado: {e}"
            )),
            (None, Ok(())) => None,
        };
        switcher.status.available = opened.as_ref().is_some_and(|(_, i)| i.balanced.is_some());
        let measured = laptop.as_ref().is_some_and(|i| i.measured);
        let allowed = measured && (rules.hibernate)();
        let left = emergency.observe(began.elapsed(), &reading, allowed);
        switcher.status.hibernating = left;
        let change = switcher.observe(began.elapsed(), &reading, state, rules);
        let seen = state;
        let snapshot = |modes| Snapshot {
            reading: reading.clone(),
            state: seen,
            problem: problem.clone(),
            modes,
            settling: cpu_settles || gpu_settles,
        };
        deliver(snapshot(ModeStatus {
            switching: change.map(|(mode, _)| mode),
            ..switcher.status
        }));
        // Said once, or it would hibernate twice.
        switcher.status.hibernating = left.filter(|s| *s > 0);
        if change.is_some() {
            (wanted, wait) = (change, Duration::ZERO);
        }
        // While the laptop sleeps or has just woken up, no command is sent to it.
        let mut quiet = false;
        loop {
            match pending
                .pop_front()
                .map_or_else(|| controls.recv_timeout(wait), Ok)
            {
                Err(RecvTimeoutError::Timeout) => break,
                Ok(Control::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Control::Switch(mode)) => {
                    deliver(snapshot(ModeStatus {
                        switching: Some(mode),
                        problem: None,
                        ..switcher.status
                    }));
                    wanted = Some((mode, Reason::Person));
                    if !quiet {
                        break;
                    }
                }
                Ok(Control::Stay) => {
                    emergency.cancel(began.elapsed());
                    switcher.status.hibernating = None;
                    deliver(snapshot(switcher.status));
                }
                Ok(Control::Suspend) => (wanted, quiet, wait) = (None, true, MAX_SLEEP),
                // Time asleep does not count as a stuck fan.
                Ok(Control::Resume) => {
                    detector = laptop
                        .as_ref()
                        .map_or_else(Detector::default, Detector::for_laptop);
                    if let Some((source, _)) = opened.as_mut().filter(|_| failed) {
                        // Starts over instead of waiting for the pause from before the sleep.
                        source.reconnect();
                    }
                    state = State::Normal;
                    switcher.wake(began.elapsed());
                    emergency = Emergency::default();
                    switcher.status.hibernating = None;
                    (attempts, next_try) = (0, Duration::ZERO);
                    (wanted, quiet, wait) = (None, true, SETTLE);
                }
            }
        }
    }
}

/// A failure to record does not stop monitoring; the next round tries to open the file again.
fn record(
    history: &mut Option<History>,
    path: Option<&PathBuf>,
    timestamp: &str,
    reading: &Reading,
    state: State,
) -> std::io::Result<()> {
    let Some(path) = path else {
        return Ok(());
    };
    let mut h = match history.take() {
        Some(h) => h,
        None => History::open(path)?,
    };
    h.record(timestamp, reading, state)?;
    *history = Some(h);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: Rules = Rules {
        conflict: || false,
        rescue: || false,
        restart: || true,
        cool: || false,
        hibernate: || false,
    };
    const COOL: Rules = Rules {
        restart: || false,
        cool: || true,
        ..RULES
    };

    fn at(cpu_c: u8, rpm: u16, profile: Profile) -> Reading {
        Reading {
            cpu_c: Some(cpu_c),
            ..reading(rpm, Some(profile))
        }
    }

    /// What is asked in each second of the range, always with the same reading.
    fn asked(
        s: &mut Switcher,
        seconds: std::ops::Range<u64>,
        reading: &Reading,
        rules: Rules,
    ) -> Vec<(u64, Mode, Reason)> {
        seconds
            .filter_map(|n| {
                let now = Duration::from_secs(n);
                let (mode, why) = s.observe(now, reading, State::Normal, rules)?;
                Some((n, mode, why))
            })
            .collect()
    }

    fn reading(rpm: u16, profile: Option<Profile>) -> Reading {
        Reading {
            cpu_c: Some(80),
            cpu_rpm: Some(rpm),
            g_mode: profile.map(|p| p == Profile::GMode),
            profile,
            ..Reading::default()
        }
    }

    fn switcher() -> Switcher {
        Switcher {
            status: ModeStatus {
                available: true,
                ..ModeStatus::default()
            },
            ..Switcher::default()
        }
    }

    /// What is sent in each second, with the fan at 0 RPM in Balanced and every try failing.
    fn sent(s: &mut Switcher, seconds: std::ops::Range<u64>, rules: Rules) -> Vec<(u64, Mode)> {
        let stopped = reading(0, Some(Profile::Balanced));
        seconds
            .filter_map(|n| {
                let now = Duration::from_secs(n);
                let (mode, _) = s.observe(now, &stopped, State::Stuck, rules)?;
                Some((n, mode))
            })
            .collect()
    }

    #[test]
    fn tries_are_spaced_and_never_stop() {
        let expected = [
            (0, Mode::Balanced),
            (10, Mode::GMode),
            (40, Mode::GMode),
            (70, Mode::GMode),
            (670, Mode::GMode),
        ];
        assert_eq!(sent(&mut switcher(), 0..1_000, RULES), expected);
    }

    #[test]
    fn stopping_again_soon_skips_balanced() {
        let spins = reading(2_500, Some(Profile::Balanced));
        for (again, mode) in [(300, Mode::GMode), (700, Mode::Balanced)] {
            let mut s = switcher();
            assert_eq!(sent(&mut s, 0..5, RULES), [(0, Mode::Balanced)]);
            for n in 5..again {
                let now = Duration::from_secs(n);
                assert_eq!(s.observe(now, &spins, State::Normal, RULES), None);
            }
            assert_eq!(sent(&mut s, again..again + 5, RULES), [(again, mode)]);
        }
    }

    #[test]
    fn a_fan_that_came_back_by_itself_is_helped_at_once_next_time() {
        let mut s = switcher();
        assert_eq!(sent(&mut s, 0..80, RULES).len(), 4);
        let spins = reading(2_500, Some(Profile::Balanced));
        s.observe(Duration::from_secs(100), &spins, State::Normal, RULES);
        assert_eq!(sent(&mut s, 200..205, RULES), [(200, Mode::GMode)]);
    }

    #[test]
    fn heat_turns_g_mode_on_and_cooling_down_turns_it_off() {
        let mut s = switcher();
        let hot = at(91, 2_800, Profile::Balanced);
        // A short peak, or exactly 90, is nothing.
        assert_eq!(asked(&mut s, 0..10, &hot, COOL), []);
        assert_eq!(
            asked(&mut s, 10..60, &at(90, 2_800, Profile::Balanced), COOL),
            []
        );
        // Once only, even if the person goes back to Balanced meanwhile.
        let on = (70, Mode::GMode, Reason::Heat);
        assert_eq!(asked(&mut s, 60..200, &hot, COOL), [on]);
        s.status.cooling = true;
        let g_mode = |c| at(c, 5_000, Profile::GMode);
        assert_eq!(asked(&mut s, 200..300, &g_mode(71), COOL), []);
        assert_eq!(asked(&mut s, 300..329, &g_mode(70), COOL), []);
        assert_eq!(asked(&mut s, 329..330, &g_mode(71), COOL), []);
        let off = (360, Mode::Balanced, Reason::Heat);
        assert_eq!(asked(&mut s, 330..361, &g_mode(70), COOL), [off]);
        // It cooled down, so the next heat counts again.
        let on = (380, Mode::GMode, Reason::Heat);
        assert_eq!(asked(&mut s, 370..381, &hot, COOL), [on]);
    }

    #[test]
    fn a_fan_that_stops_is_helped_before_the_cpu_gets_hot() {
        let mut s = switcher();
        let stopped = |c| at(c, 0, Profile::Balanced);
        // The first readings after the laptop is turned on may be a passing zero.
        assert_eq!(asked(&mut s, 60..66, &stopped(50), RULES), []);
        s.observe(
            Duration::from_secs(66),
            &at(65, 2_000, Profile::Balanced),
            State::Normal,
            RULES,
        );
        let tries = [
            (76, Mode::Balanced, Reason::Fan),
            (86, Mode::GMode, Reason::Fan),
        ];
        assert_eq!(asked(&mut s, 70..87, &stopped(50), RULES), tries);
        // It turns in G-Mode and cools down: G-Mode stays.
        s.status.rescued = true;
        let g_mode = at(50, 5_000, Profile::GMode);
        assert_eq!(asked(&mut s, 100..130, &g_mode, RULES), []);
        // The person chose Balanced and it stopped again: straight to G-Mode.
        let again = asked(&mut s, 140..147, &stopped(65), RULES);
        assert_eq!(again, [(146, Mode::GMode, Reason::Fan)]);
        s.status.rescued = true;
        assert_eq!(asked(&mut s, 160..600, &g_mode, RULES), []);
    }

    #[test]
    fn a_stopped_graphics_card_fan_is_helped_too() {
        let l = |gpu_rpm| Reading {
            gpu_rpm,
            ..at(65, 2_500, Profile::Balanced)
        };
        let mut s = switcher();
        let first = asked(&mut s, 60..67, &l(Some(0)), RULES);
        assert_eq!(first, [(66, Mode::Balanced, Reason::Fan)]);
        // No speed right after the change: not a fan that turns.
        assert_eq!(asked(&mut s, 67..75, &l(None), RULES), []);
        let second = asked(&mut s, 75..80, &l(Some(0)), RULES);
        assert_eq!(second, [(76, Mode::GMode, Reason::Fan)]);
        assert_eq!(asked(&mut s, 80..200, &l(Some(2_000)), RULES), []);
    }

    #[test]
    fn heat_leaves_other_choices_alone() {
        let hot = |profile| at(95, 2_800, profile);
        let quiet = asked(&mut switcher(), 0..60, &hot(Profile::Quiet), COOL);
        let off = asked(&mut switcher(), 0..60, &hot(Profile::Balanced), RULES);
        let busy = Rules {
            conflict: || true,
            ..COOL
        };
        let conflict = asked(&mut switcher(), 0..60, &hot(Profile::Balanced), busy);
        // G-Mode chosen by the person.
        let chosen = asked(&mut switcher(), 0..60, &at(60, 5_000, Profile::GMode), COOL);
        assert_eq!([quiet, off, conflict, chosen], [const { Vec::new() }; 4]);
        // A stopped fan stays in G-Mode.
        let stopped = asked(&mut switcher(), 0..60, &at(95, 0, Profile::Balanced), COOL);
        assert_eq!(stopped, [(10, Mode::GMode, Reason::Fan)]);
    }

    #[test]
    fn the_other_option_still_acts_after_the_quick_tries() {
        let both = Rules {
            rescue: || true,
            ..RULES
        };
        let mut s = switcher();
        assert_eq!(sent(&mut s, 0..71, both).len(), 4);
        assert_eq!(sent(&mut s, 71..200, both), [(71, Mode::GMode)]);
    }

    #[test]
    fn a_half_changed_mode_is_helped_and_an_unknown_one_waits() {
        let now = Duration::ZERO;
        let both = Rules {
            rescue: || true,
            ..RULES
        };
        let half = Reading {
            g_mode: Some(true),
            ..reading(0, Some(Profile::Balanced))
        };
        let help = switcher().observe(now, &half, State::Stuck, both);
        assert_eq!(help, Some((Mode::Balanced, Reason::Fan)));
        let unknown = reading(0, None);
        assert_eq!(switcher().observe(now, &unknown, State::Stuck, both), None);
    }

    #[test]
    fn sleep_and_g_mode_end_what_was_said_about_the_fan() {
        let mut s = switcher();
        sent(&mut s, 0..5, RULES);
        s.status.restarted = true;
        s.wake(Duration::from_secs(5));
        assert!(!s.status.restarted);
        assert_eq!(sent(&mut s, 5..6, RULES), [(5, Mode::Balanced)]);
        s.status.restarted = true;
        let g_mode = reading(5_000, Some(Profile::GMode));
        s.observe(Duration::from_secs(9), &g_mode, State::Normal, RULES);
        assert!(!s.status.restarted);
    }
}
