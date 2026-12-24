//! Background reading for the tray and the window. It only delivers snapshots.

use crate::mode::{switch, Mode, ModeStatus, SwitchError, G_MODE_RPM};
use crate::{tr, trf, Detector, History, Inventory, Profile, ReadError, Reading, Source, State};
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
/// How long a failed switch stays on screen.
const SHOW_PROBLEM: Duration = Duration::from_secs(60);

pub enum Control {
    /// The person chose a mode.
    Switch(Mode),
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
}

impl Switcher {
    fn fail(&mut self, now: Duration, e: SwitchError) {
        (self.status.problem, self.problem_since) = (Some(e), now);
    }

    /// Looks at a new reading. Returns the mode to turn on, if the fan is stuck.
    fn observe(
        &mut self,
        now: Duration,
        reading: &Reading,
        state: State,
        rules: Rules,
    ) -> Option<Mode> {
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
            self.status.rescued = false;
        }
        if state == State::Normal {
            self.rescue_tried = false;
        }
        let rescue = state == State::Stuck
            && self.status.available
            && !in_g_mode
            && !self.rescue_tried
            && (rules.rescue)()
            // Tried again as soon as the other program closes.
            && !(rules.conflict)();
        self.rescue_tried |= rescue;
        rescue.then_some(Mode::GMode)
    }

    fn switch(
        &mut self,
        opened: Option<&mut (Box<dyn Source>, Inventory)>,
        mode: Mode,
        began: Instant,
        rules: Rules,
        pause: &mut dyn FnMut(Duration) -> bool,
    ) {
        (self.following, self.status.problem) = (None, None);
        let result = match opened {
            Some((source, inventory)) => match inventory.balanced {
                Some(_) if (rules.conflict)() => Err(SwitchError::Conflict),
                Some(b) => switch(source.as_mut(), b, mode, pause),
                None => Err(SwitchError::NotAvailable),
            },
            None => Err(SwitchError::NotAvailable),
        };
        let now = began.elapsed();
        match result {
            Ok(()) if mode == Mode::GMode => self.following = Some(now),
            Ok(()) => {}
            Err(e) => self.fail(now, e),
        }
    }

    /// The laptop woke up: what was being watched before the sleep is over.
    fn wake(&mut self, now: Duration) {
        (self.following, self.rescue_tried) = (None, false);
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
    let (mut settling, mut state) = (Settling::default(), State::Normal);
    // The mode to change to, and whether it is because of a stuck fan.
    let mut wanted: Option<(Mode, bool)> = None;
    // Controls that arrived during a switch, still to be handled.
    let mut pending = VecDeque::new();
    // Each attempt may leave a thread stuck inside Windows: the pause doubles, up to half an hour.
    let (mut attempts, mut next_try, mut reason) = (0u32, Duration::ZERO, ReadError::NoReply);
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
        if let Some((mode, rescue)) = wanted.take() {
            let mut pause = |time| {
                std::thread::sleep(time);
                pending.extend(controls.try_iter());
                !pending
                    .iter()
                    .any(|c| matches!(c, Control::Suspend | Control::Resume))
            };
            switcher.switch(opened.as_mut(), mode, began, rules, &mut pause);
            let problem = switcher.status.problem;
            switcher.status.rescued = rescue && problem.is_none();
            if problem
                .is_some_and(|e| !matches!(e, SwitchError::Conflict | SwitchError::NotAvailable))
            {
                // It may have changed and gone back, which the readings do not show.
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
        let rescue = switcher.observe(began.elapsed(), &reading, state, rules);
        let seen = state;
        let snapshot = |modes| Snapshot {
            reading: reading.clone(),
            state: seen,
            problem: problem.clone(),
            modes,
            settling: cpu_settles || gpu_settles,
        };
        deliver(snapshot(ModeStatus {
            switching: rescue,
            ..switcher.status
        }));
        if let Some(mode) = rescue {
            (wanted, wait) = (Some((mode, true)), Duration::ZERO);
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
                    wanted = Some((mode, false));
                    if !quiet {
                        break;
                    }
                }
                Ok(Control::Suspend) => (wanted, quiet, wait) = (None, true, MAX_SLEEP),
                // Time asleep does not count as a stuck fan.
                Ok(Control::Resume) => {
                    detector = laptop
                        .as_ref()
                        .map_or_else(Detector::default, Detector::for_laptop);
                    if failed {
                        // Starts over instead of waiting for the pause from before the sleep.
                        opened = None;
                    }
                    state = State::Normal;
                    switcher.wake(began.elapsed());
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
