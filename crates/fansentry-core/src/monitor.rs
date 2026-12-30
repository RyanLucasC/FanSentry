//! Background reading for the tray and the window. It only delivers snapshots.

use crate::mode::{set_boost, switch, Levels, Mode, ModeStatus, SwitchError, G_MODE_RPM};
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
/// Custom once, then G-Mode three times. After that, one try for each `RELAPSE`.
const QUICK_RESTARTS: u32 = 4;
/// A fan that stops again within this time goes straight to G-Mode: Custom did not hold.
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
/// In Custom, FanSentry itself speeds the fans up: whether the firmware does it on top of a boost was
/// not measured. Any of these for `WARM_FOR` asks for `Levels::warm`.
const WARM_CPU_C: u8 = 80;
const WARM_GPU_C: u8 = 68;
const WARM_FOR: Duration = Duration::from_secs(10);
/// Both down to these for `CALM_FOR` bring the chosen boost back.
const CALM_CPU_C: u8 = 70;
const CALM_GPU_C: u8 = 65;
const CALM_FOR: Duration = Duration::from_secs(30);
/// Pause after changing the boost, or setting Custom again, failed.
const BOOST_RETRY: Duration = Duration::from_secs(60);
/// Pause after a switch for the heat failed.
const HEAT_RETRY: Duration = Duration::from_secs(60);
/// On a tested laptop whose modes could not be read, how often they are looked for again.
const REDISCOVER: Duration = Duration::from_secs(60);
/// How long a failed switch stays on screen.
const SHOW_PROBLEM: Duration = Duration::from_secs(60);

pub enum Control {
    /// The person chose a mode.
    Switch(Mode),
    /// A game started, with the mode chosen for it, or ended.
    Game(Option<Mode>),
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
    /// Get a stopped fan going again? Turns Custom on and, if the fan stays at 0 RPM, G-Mode.
    pub restart: fn() -> bool,
    /// Turn G-Mode on while the CPU is too hot, and the mode of before once it cools down?
    pub cool: fn() -> bool,
    /// Keep the boost of Custom right, by itself? Only for the one program that sends commands: the
    /// window of a real laptop also reads it, and must never send anything.
    pub keep: fn() -> bool,
    /// The boost the person chose for Custom.
    pub levels: fn() -> Levels,
    /// Was the laptop just turned on, by a person who wants it to start in Custom?
    pub start: fn() -> bool,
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
    /// The boost of Custom went away by itself, as sleeping may do.
    Lost,
    /// The laptop was just turned on.
    Start,
    /// A game started or ended.
    Game,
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
    /// The mode for a laptop just turned on was already decided.
    started: bool,
    /// Custom is the mode to go back to, until someone chooses another one.
    custom: bool,
    /// In Custom: since when the laptop is warm, or is not any more.
    warm_since: Option<Duration>,
    calm_since: Option<Duration>,
    /// No change of the boost before this.
    boost_from: Duration,
    /// The choice of the person, when last looked at, and the boost it still has to become.
    levels: Option<Levels>,
    target: Option<[u8; 2]>,
    /// The mode a game still has to get, or `None` when it still has to give the old one back.
    asked: Option<Option<Mode>>,
    /// The mode a game got, and the one of before it.
    game: Option<(Mode, Mode)>,
    /// The mode a change for a game starts from.
    from: Option<Mode>,
    /// The mode that was on when the game asked for another one.
    asked_over: Option<Mode>,
    /// The last boost known to be from FanSentry.
    known: Option<[u8; 2]>,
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
            // Chosen by someone, here or with the G key, or needed by a stopped fan.
            self.custom &= self.status.cooling;
        } else if reading.profile.is_some_and(|p| p != Profile::Balanced) {
            // Another program chose a mode after that.
            self.custom = false;
        }
        // It was already on when FanSentry opened. Another boost belongs to another program.
        self.custom |= Mode::shown_by(reading) == Some(Mode::Custom)
            && reading
                .boost
                .is_some_and(|b| self.is_ours(b, (rules.levels)()));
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
        if let Some(change) = self.for_game(reading, state, rules) {
            return Some(change);
        }
        if self.starts_in_custom(reading, rules) {
            return Some((Mode::Custom, Reason::Start));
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
                        let boosted = self.custom || reading.boost.is_some_and(|b| b != [0; 2]);
                        let mode = if self.restarts == 1 && !boosted {
                            Mode::Custom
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
        let lost = self.custom
            && self.status.available
            && Mode::shown_by(reading) == Some(Mode::Balanced)
            && reading.boost.is_some()
            && now >= self.boost_from
            && (rules.keep)()
            && !(rules.conflict)();
        if lost {
            return Some((Mode::Custom, Reason::Lost));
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
        // A slow fan: the mode of before comes back once the CPU cools down.
        self.heat_tried = true;
        Some((Mode::GMode, Reason::Heat))
    }

    /// A game started, with the mode chosen for it, or ended.
    fn ask(&mut self, mode: Option<Mode>) {
        (self.asked, self.asked_over) = (Some(mode), None);
    }

    /// The mode of a game when it starts, and the one of before when it ends. What a fan or the heat
    /// needs comes first, and so does what the person chose meanwhile.
    fn for_game(
        &mut self,
        reading: &Reading,
        state: State,
        rules: Rules,
    ) -> Option<(Mode, Reason)> {
        let Some(shown) = Mode::shown_by(reading) else {
            let other = |p| !matches!(p, Profile::Balanced | Profile::GMode);
            let ended = self.asked == Some(None);
            if reading.profile.is_some_and(|p| other(p) || ended) {
                // Someone chose a mode of another program: nothing to give back later.
                (self.asked, self.game) = (None, None);
            }
            return None;
        };
        let mode = match (self.status.cooling, self.custom) {
            // While G-Mode cools the CPU, the mode is the one that comes back after it.
            (true, true) => Mode::Custom,
            (true, false) => Mode::Balanced,
            // The boost was lost, by sleeping for example, and is about to come back.
            (false, true) if shown == Mode::Balanced => Mode::Custom,
            _ => shown,
        };
        // Turned on by FanSentry for a stopped fan: it stays until the person chooses another one.
        let helped = self.status.rescued || self.status.restarted;
        // Someone changed it during the game.
        self.game = self.game.filter(|(got, _)| *got == mode && !helped);
        let asked = self.asked?;
        let over = *self.asked_over.get_or_insert(mode);
        if !self.status.available || (rules.conflict)() {
            return None;
        }
        if over != mode && !helped {
            // Someone chose another one while the game waited.
            (self.asked, self.game) = (None, None);
            return None;
        }
        let wanted = match asked {
            Some(wanted) => wanted,
            None => self.game.map_or(mode, |(_, before)| before),
        };
        let less = helped && wanted != Mode::GMode;
        let on = wanted == mode && (asked.is_none() || self.status.cooling || shown == mode);
        if on || less {
            // Another rule for the same game may ask for what is already on.
            if asked.is_none() || less {
                self.game = None;
            }
            self.asked = None;
            return None;
        }
        if self.status.cooling && wanted != Mode::GMode {
            // The heat still needs G-Mode: only what comes after it changes.
            self.custom = wanted == Mode::Custom;
            self.settle_game(mode, wanted);
            return None;
        }
        let in_need = state.is_alert()
            || self.hot_since.is_some()
            || self.zero_since.iter().any(Option::is_some)
            // Without a temperature or a speed, nothing says the fans may slow down.
            || reading.cpu_c.is_none()
            || reading.cpu_rpm.is_none();
        if in_need && (wanted < shown || wanted < mode) {
            // Never less air for a stopped fan or a hot CPU: it waits.
            return None;
        }
        self.from = Some(mode);
        Some((wanted, Reason::Game))
    }

    /// The game got its mode, or the one of before came back.
    fn settle_game(&mut self, from: Mode, to: Mode) {
        if let Some(asked) = self.asked.take() {
            let before = self.game.map_or(from, |(_, before)| before);
            self.game = asked.map(|_| (to, before));
        }
    }

    /// The change for a game failed. The mode of before is kept: the laptop may be halfway there.
    fn game_failed(&mut self, from: Mode, to: Mode, slept: bool) {
        if slept && self.asked == Some(None) {
            return;
        }
        if let Some(asked) = self.asked {
            self.settle_game(from, to);
            // The sleep got in the way: it is decided again after waking up.
            self.asked = slept.then_some(asked);
        }
    }

    /// Only once, and only over a mode that nobody chose in this run.
    fn starts_in_custom(&mut self, reading: &Reading, rules: Rules) -> bool {
        if self.started || !self.status.available || reading.profile.is_none() {
            return false;
        }
        let from = Mode::shown_by(reading);
        // G-Mode that came on for a stopped fan or for the heat is still needed.
        let helping = self.status.rescued || self.status.cooling;
        if from.is_none() || from == Some(Mode::Custom) || helping || !(rules.start)() {
            self.started = true;
            return false;
        }
        // Still waits for the other program to close, until `start` says it is too late.
        self.started = !(rules.conflict)();
        self.started
    }

    /// Did FanSentry set it? Each fan by itself, as a change may have stopped after the first one. Any
    /// other boost belongs to another program.
    fn is_ours(&self, boost: [u8; 2], levels: Levels) -> bool {
        let own = [
            Some(levels.quiet()),
            Some(levels.warm()),
            Some(levels.starting()),
        ];
        let all = own.into_iter().chain([self.target, self.known]).flatten();
        let all: Vec<[u8; 2]> = all.collect();
        (0..2).all(|fan| all.iter().any(|b| b[fan] == boost[fan]))
    }

    /// The boost Custom needs now, when the laptop has another one.
    fn trim(&mut self, now: Duration, reading: &Reading, rules: Rules) -> Option<[u8; 2]> {
        // A failed reading says nothing about the boost.
        let boost = reading.profile.and(reading.boost)?;
        let levels = (rules.levels)();
        let before = self.levels.replace(levels);
        let ours = self.is_ours(boost, levels);
        if Mode::shown_by(reading) != Some(Mode::Custom) || !ours || !self.custom {
            (self.warm_since, self.calm_since, self.target) = (None, None, None);
            return None;
        }
        self.known = Some(boost);
        if let Some(before) = before.filter(|b| *b != levels) {
            // A new choice counts at once, without slowing a warm laptop down.
            let quiet = self.target.unwrap_or(boost) == before.quiet();
            self.target = Some(if quiet { levels.quiet() } else { levels.warm() });
        }
        let warm = reading.cpu_c.is_some_and(|c| c >= WARM_CPU_C)
            || reading.gpu_c.is_some_and(|c| c >= WARM_GPU_C);
        // Without a temperature, nothing says that the fans may slow down.
        let calm = reading.cpu_c.is_some_and(|c| c <= CALM_CPU_C)
            && reading.gpu_c.is_some_and(|c| c <= CALM_GPU_C);
        for (since, holds) in [(&mut self.warm_since, warm), (&mut self.calm_since, calm)] {
            *since = if holds { since.or(Some(now)) } else { None };
        }
        let lasts = |since: Option<Duration>, time| {
            since.is_some_and(|since| now.saturating_sub(since) >= time)
        };
        // In between, the boost stays as it is, even one from before FanSentry was opened again.
        if lasts(self.warm_since, WARM_FOR) {
            self.target = Some(levels.warm());
        } else if lasts(self.calm_since, CALM_FOR) {
            self.target = Some(levels.quiet());
        }
        self.target = self.target.filter(|t| *t != boost);
        let target = self.target?;
        let due = self.status.available && now >= self.boost_from && (rules.keep)();
        (due && !(rules.conflict)()).then_some(target)
    }

    /// Cools a hot CPU with G-Mode, and goes back to the mode of before after that.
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
                let before = if self.custom {
                    Mode::Custom
                } else {
                    Mode::Balanced
                };
                (self.status.cooling && cool >= COOL_FOR && !(rules.conflict)())
                    .then_some((before, Reason::Heat))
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
        let levels = (rules.levels)();
        let boost = if self.zero_since.iter().any(Option::is_some) {
            levels.starting()
        } else {
            levels.quiet()
        };
        let mut slept = false;
        let pause = &mut |time| {
            let go = pause(time);
            slept |= !go;
            go
        };
        // What was still to be sent belongs to the mode of before.
        (self.levels, self.target) = (Some(levels), None);
        let result = match opened {
            Some((source, inventory)) => match inventory.balanced {
                Some(_) if (rules.conflict)() => Err(SwitchError::Conflict),
                Some(b) => switch(source.as_mut(), b, mode, boost, pause),
                None => Err(SwitchError::NotAvailable),
            },
            None => Err(SwitchError::NotAvailable),
        };
        let now = began.elapsed();
        let acted = |reason, to| result.is_ok() && (why, mode) == (reason, to);
        self.status.rescued = acted(Reason::Fan, Mode::GMode);
        self.status.restarted = acted(Reason::Fan, Mode::Custom);
        // If going back failed, the G-Mode that is still on is the one for the heat.
        let going_back = why == Reason::Heat && mode != Mode::GMode;
        self.status.cooling = acted(Reason::Heat, Mode::GMode) || (going_back && result.is_err());
        if why == Reason::Heat && result.is_err() {
            (self.heat_tried, self.heat_from) = (false, now + HEAT_RETRY);
        }
        let commanded = !matches!(
            result,
            Err(SwitchError::Conflict | SwitchError::NotAvailable)
        );
        if why == Reason::Person && commanded {
            // From now on the game has nothing to give back.
            (self.asked, self.game) = (None, None);
        }
        self.asked_over = None;
        // Another failure would only repeat at each reading.
        if why == Reason::Game && result != Err(SwitchError::Conflict) {
            let from = self.from.take().unwrap_or(mode);
            if result.is_ok() {
                self.settle_game(from, mode);
                // The heat has to be looked at again in this mode.
                self.heat_tried = false;
            } else {
                self.game_failed(from, mode, slept);
            }
        }
        if matches!(why, Reason::Person | Reason::Game) {
            self.started = true;
            // A new choice: a fan that stops again gets all the help from the start.
            (self.restarts, self.zero_since) = (0, [None; 2]);
        }
        // Half of a choice of the person, stopped by a failure or by the sleep, is finished later.
        if mode == Mode::Custom
            && (result.is_ok()
                || (matches!(why, Reason::Person | Reason::Start | Reason::Game) && commanded))
        {
            (self.custom, self.known) = (true, Some(boost));
        } else if matches!(why, Reason::Person | Reason::Game) && mode == Mode::Balanced {
            self.custom = false;
        }
        if why == Reason::Lost || (mode == Mode::Custom && result.is_err()) {
            self.boost_from = now + BOOST_RETRY;
        }
        match result {
            Ok(()) if mode == Mode::GMode => self.following = Some(now),
            Ok(()) => {}
            // Tried again every minute: an alert each time would only bother.
            Err(_) if why == Reason::Lost => {}
            Err(e) => self.fail(now, e),
        }
    }

    /// The laptop woke up: what was being watched before the sleep is over.
    fn wake(&mut self, now: Duration) {
        (self.following, self.rescue_tried, self.restarts) = (None, false, 0);
        self.status.restarted = false;
        (self.hot_since, self.cool_since, self.zero_since) = (None, None, [None; 2]);
        (self.warm_since, self.calm_since) = (None, None);
        // A failure from right before the sleep has not been seen yet.
        self.problem_since = now;
    }
}

/// Waits, keeps the controls that arrive and answers whether commands may still be sent.
fn go_ahead<'a>(
    pending: &'a mut VecDeque<Control>,
    controls: &'a Receiver<Control>,
) -> impl FnMut(Duration) -> bool + 'a {
    |time| {
        std::thread::sleep(time);
        pending.extend(controls.try_iter());
        !pending
            .iter()
            .any(|c| matches!(c, Control::Suspend | Control::Resume))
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
    let mut last_boost = None;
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
            let mut pause = go_ahead(&mut pending, &controls);
            switcher.switch(opened.as_mut(), change, began, rules, &mut pause);
            let problem = switcher.status.problem;
            last_boost = None;
            if (change.0 == Mode::Custom && problem.is_none())
                || problem.is_some_and(|e| {
                    !matches!(e, SwitchError::Conflict | SwitchError::NotAvailable)
                })
            {
                // A boost needs time to get a stopped fan going, or the mode changed and went back:
                // the profile in the readings does not show either.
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
        // One failed reading of the boost is not a change of mode.
        let kept = std::mem::replace(&mut last_boost, reading.boost);
        reading.boost = reading.boost.or(kept);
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
        let level = switcher.trim(began.elapsed(), &reading, rules);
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
        } else if let (Some(level), Some((source, _))) = (level, &mut opened) {
            let mut pause = go_ahead(&mut pending, &controls);
            last_boost = None;
            if set_boost(source.as_mut(), level, &mut pause).is_err() {
                // Not shown: the fans go on as they were, and a hot CPU still gets G-Mode.
                switcher.boost_from = began.elapsed() + BOOST_RETRY;
            }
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
                Ok(Control::Game(mode)) => {
                    switcher.ask(mode);
                    // Decided for the game of before, and not sent yet.
                    wanted = wanted.filter(|(_, why)| *why != Reason::Game);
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
    use crate::mode::{QUIET_BOOST, WARM_BOOST};

    const RULES: Rules = Rules {
        conflict: || false,
        rescue: || false,
        restart: || true,
        cool: || false,
        keep: || true,
        levels: Levels::default,
        start: || false,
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
            (0, Mode::Custom),
            (10, Mode::GMode),
            (40, Mode::GMode),
            (70, Mode::GMode),
            (670, Mode::GMode),
        ];
        assert_eq!(sent(&mut switcher(), 0..1_000, RULES), expected);
    }

    #[test]
    fn stopping_again_soon_skips_custom() {
        let spins = reading(2_500, Some(Profile::Balanced));
        for (again, mode) in [(300, Mode::GMode), (700, Mode::Custom)] {
            let mut s = switcher();
            assert_eq!(sent(&mut s, 0..5, RULES), [(0, Mode::Custom)]);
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
            (76, Mode::Custom, Reason::Fan),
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
        assert_eq!(first, [(66, Mode::Custom, Reason::Fan)]);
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
        assert_eq!(help, Some((Mode::Custom, Reason::Fan)));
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
        assert_eq!(sent(&mut s, 5..6, RULES), [(5, Mode::Custom)]);
        s.status.restarted = true;
        let g_mode = reading(5_000, Some(Profile::GMode));
        s.observe(Duration::from_secs(9), &g_mode, State::Normal, RULES);
        assert!(!s.status.restarted);
    }

    fn boosted(cpu_c: u8, gpu_c: Option<u8>, boost: u8) -> Reading {
        Reading {
            gpu_c,
            boost: Some([boost; 2]),
            ..at(cpu_c, 3_500, Profile::Balanced)
        }
    }

    /// The levels asked for in each second, as if each one worked.
    fn levels(
        s: &mut Switcher,
        seconds: std::ops::Range<u64>,
        (cpu_c, gpu_c): (u8, Option<u8>),
        boost: &mut u8,
        rules: Rules,
    ) -> Vec<(u64, u8)> {
        seconds
            .filter_map(|n| {
                let (now, l) = (Duration::from_secs(n), boosted(cpu_c, gpu_c, *boost));
                assert_eq!(s.observe(now, &l, State::Normal, rules), None);
                let [cpu, gpu] = s.trim(now, &l, rules)?;
                assert_eq!(cpu, gpu);
                *boost = cpu;
                Some((n, *boost))
            })
            .collect()
    }

    #[test]
    fn custom_speeds_up_with_the_heat_and_slows_down_after_it() {
        let (mut s, mut boost) = (switcher(), QUIET_BOOST);
        let mut run = |seconds, heat| levels(&mut s, seconds, heat, &mut boost, RULES);
        assert_eq!(run(0..60, (79, Some(60))), []);
        // A short peak is nothing.
        assert_eq!(run(60..69, (95, Some(60))), []);
        assert_eq!(run(69..80, (75, Some(60))), []);
        assert_eq!(run(80..200, (80, Some(60))), [(90, WARM_BOOST)]);
        // Cool enough, but not for long, or only one of the two.
        assert_eq!(run(200..229, (70, Some(65))), []);
        assert_eq!(run(229..300, (60, Some(66))), []);
        assert_eq!(run(300..350, (60, None)), []);
        assert_eq!(run(350..400, (70, Some(65))), [(380, QUIET_BOOST)]);
        // The graphics card counts too.
        assert_eq!(run(400..420, (60, Some(68))), [(410, WARM_BOOST)]);
    }

    /// The person moves the two fans apart, on a cool laptop and on a warm one.
    #[test]
    fn a_new_choice_counts_at_once_and_never_slows_a_warm_laptop_down() {
        let new = Rules {
            levels: || Levels::from_steps([3, 8]),
            ..RULES
        };
        let at = |s: &mut Switcher, n, cpu_c, boost, rules| {
            let l = Reading {
                boost: Some(boost),
                ..boosted(cpu_c, Some(60), 0)
            };
            s.observe(Duration::from_secs(n), &l, State::Normal, rules);
            s.trim(Duration::from_secs(n), &l, rules)
        };
        let mut s = switcher();
        assert_eq!(at(&mut s, 0, 75, [85; 2], RULES), None);
        assert_eq!(at(&mut s, 2, 75, [85; 2], new), Some([51, 136]));
        // It failed, and the choice goes back before it works.
        assert_eq!(at(&mut s, 4, 75, [85; 2], new), Some([51, 136]));
        assert_eq!(at(&mut s, 6, 75, [51, 85], RULES), Some([85; 2]));
        assert_eq!(at(&mut s, 8, 75, [85; 2], RULES), None);

        let mut s = switcher();
        assert_eq!(at(&mut s, 0, 75, [102; 2], RULES), None);
        assert_eq!(at(&mut s, 2, 75, [102; 2], new), Some([102, 153]));
        assert_eq!(at(&mut s, 4, 60, [102, 153], new), None);
        assert_eq!(at(&mut s, 34, 60, [102, 153], new), Some([51, 136]));
        // Chosen in Balanced: nothing to send.
        let mut s = switcher();
        assert_eq!(at(&mut s, 0, 60, [0; 2], RULES), None);
        assert_eq!(at(&mut s, 2, 60, [0; 2], new), None);
    }

    /// The window of a real laptop reads the same numbers, with no permission at all.
    #[test]
    fn only_the_program_in_charge_touches_the_boost() {
        let reads = Rules {
            keep: || false,
            ..RULES
        };
        let busy = Rules {
            conflict: || true,
            ..RULES
        };
        for rules in [reads, busy] {
            let (mut s, mut boost) = (switcher(), QUIET_BOOST);
            assert_eq!(levels(&mut s, 0..60, (88, Some(80)), &mut boost, rules), []);
            let lost = asked(&mut s, 60..200, &boosted(60, Some(50), 0), rules);
            assert_eq!(lost, []);
        }
    }

    #[test]
    fn a_lost_boost_comes_back_but_the_one_of_another_program_is_left_alone() {
        let lost = boosted(60, Some(50), 0);
        let mut s = switcher();
        // Balanced that nobody took out of Balanced.
        assert_eq!(asked(&mut s, 0..60, &lost, RULES), []);
        s.observe(
            Duration::from_secs(60),
            &boosted(60, Some(50), QUIET_BOOST),
            State::Normal,
            RULES,
        );
        let back = s.observe(Duration::from_secs(62), &lost, State::Normal, RULES);
        assert_eq!(back, Some((Mode::Custom, Reason::Lost)));
        // G-Mode with the G key ends it.
        s.observe(
            Duration::from_secs(70),
            &at(60, 5_000, Profile::GMode),
            State::Normal,
            RULES,
        );
        assert_eq!(asked(&mut s, 80..200, &lost, RULES), []);

        // 255 is on offer too, but nobody chose it here.
        for other in [200, 255] {
            let (mut s, mut boost) = (switcher(), other);
            for heat in [(88, Some(80)), (50, Some(45))] {
                assert_eq!(levels(&mut s, 0..60, heat, &mut boost, RULES), []);
            }
            assert_eq!(asked(&mut s, 60..200, &lost, RULES), []);
        }
    }

    /// FanSentry opened again on a warm laptop, and a reading that failed.
    #[test]
    fn a_warm_boost_only_leaves_after_the_calm() {
        let (mut s, mut boost) = (switcher(), WARM_BOOST);
        let mut run = |seconds, heat| levels(&mut s, seconds, heat, &mut boost, RULES);
        assert_eq!(run(0..5, (85, Some(60))), []);
        assert_eq!(run(5..60, (75, Some(60))), []);
        for failed in [
            Reading {
                boost: None,
                ..boosted(85, Some(60), 0)
            },
            Reading {
                profile: None,
                ..boosted(85, Some(60), WARM_BOOST)
            },
        ] {
            assert_eq!(s.trim(Duration::from_secs(60), &failed, RULES), None);
        }
        let mut run = |seconds, heat| levels(&mut s, seconds, heat, &mut boost, RULES);
        assert_eq!(run(61..90, (75, Some(60))), []);
        assert_eq!(run(90..130, (65, Some(60))), [(120, QUIET_BOOST)]);
    }

    #[test]
    fn a_mode_chosen_in_another_program_ends_custom() {
        let mut s = switcher();
        s.custom = true;
        let other = at(60, 2_500, Profile::Quiet);
        assert_eq!(asked(&mut s, 0..5, &other, RULES), []);
        let plain = boosted(60, Some(50), 0);
        assert_eq!(asked(&mut s, 5..100, &plain, RULES), []);
    }

    #[test]
    fn after_the_heat_the_mode_of_before_comes_back() {
        let mut s = switcher();
        let hot = Reading {
            cpu_c: Some(92),
            ..boosted(92, Some(70), WARM_BOOST)
        };
        let on = (10, Mode::GMode, Reason::Heat);
        assert_eq!(asked(&mut s, 0..20, &hot, COOL), [on]);
        s.status.cooling = true;
        let cool = at(65, 5_000, Profile::GMode);
        let off = (50, Mode::Custom, Reason::Heat);
        assert_eq!(asked(&mut s, 20..51, &cool, COOL), [off]);
    }

    #[test]
    fn a_laptop_just_turned_on_starts_in_custom_once() {
        let start = Rules {
            start: || true,
            ..RULES
        };
        let custom = [(0, Mode::Custom, Reason::Start)];
        let balanced = boosted(60, Some(50), 0);
        let g_mode = at(60, 5_000, Profile::GMode);
        for reading in [&balanced, &g_mode] {
            assert_eq!(asked(&mut switcher(), 0..60, reading, start), custom);
            assert_eq!(asked(&mut switcher(), 0..60, reading, RULES), []);
        }
        // Another profile was chosen in another program, and Custom needs nothing.
        for reading in [
            &at(60, 2_500, Profile::Quiet),
            &boosted(60, Some(50), QUIET_BOOST),
        ] {
            assert_eq!(asked(&mut switcher(), 0..60, reading, start), []);
        }
        // Not with Command Center open, and not on a laptop that was never tested.
        let busy = Rules {
            conflict: || true,
            ..start
        };
        let mut s = switcher();
        assert_eq!(asked(&mut s, 0..60, &balanced, busy), []);
        let closed = asked(&mut s, 60..90, &balanced, start);
        assert_eq!(closed, [(60, Mode::Custom, Reason::Start)]);
        let mut other = Switcher::default();
        assert_eq!(asked(&mut other, 0..60, &balanced, start), []);
        // A failed reading decides nothing.
        let mut s = switcher();
        assert_eq!(asked(&mut s, 0..5, &Reading::default(), start), []);
        assert_eq!(asked(&mut s, 5..6, &balanced, start).len(), 1);
    }

    /// Looks once at a reading, and does what it asks for. Returns the mode shown after that.
    fn step(s: &mut Switcher, n: &mut u64, l: &mut Reading) -> Option<Mode> {
        *n += 2;
        // The profile alone says the mode here.
        l.g_mode = None;
        let now = Duration::from_secs(*n);
        if let Some((mode, why)) = s.observe(now, l, State::Normal, RULES) {
            assert_eq!(why, Reason::Game);
            let (profile, boost) = match mode {
                Mode::GMode => (Profile::GMode, 0),
                Mode::Custom => (Profile::Balanced, QUIET_BOOST),
                Mode::Balanced => (Profile::Balanced, 0),
            };
            (l.profile, l.boost) = (Some(profile), Some([boost; 2]));
            let from = s.from.take().unwrap();
            s.settle_game(from, mode);
            s.custom = mode == Mode::Custom;
        }
        Mode::shown_by(l)
    }

    #[test]
    fn a_game_gets_its_mode_and_gives_the_old_one_back() {
        for before in Mode::ALL {
            for wanted in Mode::ALL {
                let (mut s, mut n) = (switcher(), 0);
                let mut l = boosted(60, Some(50), 0);
                match before {
                    Mode::Balanced => {}
                    Mode::Custom => l.boost = Some([QUIET_BOOST; 2]),
                    Mode::GMode => l.profile = Some(Profile::GMode),
                }
                assert_eq!(step(&mut s, &mut n, &mut l), Some(before));
                s.ask(Some(wanted));
                for _ in 0..3 {
                    assert_eq!(step(&mut s, &mut n, &mut l), Some(wanted));
                }
                s.ask(None);
                for _ in 0..3 {
                    assert_eq!(step(&mut s, &mut n, &mut l), Some(before));
                }
                assert!(s.asked.is_none() && s.game.is_none());
            }
        }
    }

    #[test]
    fn a_mode_chosen_during_the_game_or_needed_by_a_fan_stays() {
        let start = || {
            let (mut s, mut n, mut l) = (switcher(), 0, boosted(60, Some(50), 0));
            s.ask(Some(Mode::GMode));
            assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::GMode));
            s.asked = None;
            (s, n, l)
        };
        // The G key.
        let (mut s, mut n, mut l) = start();
        l.profile = Some(Profile::Balanced);
        l.boost = Some([QUIET_BOOST; 2]);
        s.ask(None);
        assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::Custom));
        // A stopped fan.
        let (mut s, mut n, mut l) = start();
        s.status.rescued = true;
        s.ask(None);
        assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::GMode));
        assert!(s.game.is_none());
        // It is not slowed down for a game either.
        s.ask(Some(Mode::Balanced));
        assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::GMode));
    }

    #[test]
    fn a_game_never_takes_air_from_a_stopped_fan_or_a_hot_cpu() {
        for (wanted, before) in [(None, Mode::Balanced), (Some(Mode::Custom), Mode::GMode)] {
            for hot in [true, false] {
                let (mut s, mut n) = (switcher(), 0);
                s.game = wanted.is_none().then_some((Mode::GMode, before));
                s.ask(wanted);
                let mut bad = if hot {
                    at(95, 5_000, Profile::GMode)
                } else {
                    at(60, 0, Profile::GMode)
                };
                bad.boost = Some([0; 2]);
                for _ in 0..5 {
                    assert_eq!(step(&mut s, &mut n, &mut bad), Some(Mode::GMode));
                }
                assert!(s.asked.is_some());
                let mut good = at(60, 5_000, Profile::GMode);
                good.boost = Some([0; 2]);
                let after = step(&mut s, &mut n, &mut good);
                assert_eq!(after, Some(wanted.unwrap_or(before)));
            }
        }
    }

    #[test]
    fn a_boost_lost_during_the_game_is_still_custom() {
        let (mut s, mut n, mut l) = (switcher(), 0, boosted(60, Some(50), 0));
        s.ask(Some(Mode::Custom));
        assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::Custom));
        l.boost = Some([0; 2]);
        s.ask(None);
        assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::Balanced));
        assert!(!s.custom && s.game.is_none());
        // Nothing brings Custom back afterwards.
        s.boost_from = Duration::ZERO;
        assert_eq!(asked(&mut s, 100..200, &l, RULES), []);
    }

    #[test]
    fn a_mode_chosen_elsewhere_ends_the_wait_and_the_way_back() {
        let busy = Rules {
            conflict: || true,
            ..RULES
        };
        // In Command Center, while the game waited for it.
        let (mut s, l) = (switcher(), boosted(60, Some(50), 0));
        s.ask(Some(Mode::Custom));
        assert_eq!(asked(&mut s, 0..5, &l, busy), []);
        let g = at(60, 5_000, Profile::GMode);
        assert_eq!(asked(&mut s, 5..10, &g, busy), []);
        assert_eq!(asked(&mut s, 10..20, &g, RULES), []);
        assert!(s.asked.is_none());
        // With the G key, twice.
        let (mut s, mut n, mut l) = (switcher(), 0, boosted(60, Some(50), 0));
        s.ask(Some(Mode::GMode));
        assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::GMode));
        for profile in [Profile::Balanced, Profile::GMode] {
            l.profile = Some(profile);
            step(&mut s, &mut n, &mut l);
        }
        s.ask(None);
        assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::GMode));
    }

    /// The boost failed, or the lid closed, with the change halfway.
    #[test]
    fn a_change_that_failed_does_not_forget_the_mode_of_before() {
        for slept in [true, false] {
            let (mut s, mut n) = (switcher(), 0);
            let mut l = at(60, 5_000, Profile::GMode);
            l.boost = Some([0; 2]);
            s.ask(Some(Mode::Custom));
            s.game_failed(Mode::GMode, Mode::Custom, slept);
            s.custom = true;
            l.profile = Some(Profile::Balanced);
            if slept {
                assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::Custom));
            }
            s.ask(None);
            assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::GMode));
        }
    }

    #[test]
    fn the_way_back_survives_the_sleep_but_not_another_program() {
        let start = || {
            let (mut s, mut n, mut l) = (switcher(), 0, boosted(60, Some(50), 0));
            s.ask(Some(Mode::GMode));
            assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::GMode));
            s.ask(None);
            (s, n, l)
        };
        let (mut s, mut n, mut l) = start();
        s.game_failed(Mode::GMode, Mode::Balanced, true);
        assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::Balanced));
        // The temperature or the speed is missing: the fans do not slow down yet.
        let (mut s, mut n, mut l) = start();
        let good = l.clone();
        for missing in 0..2 {
            l = good.clone();
            if missing == 0 {
                l.cpu_c = None;
            } else {
                l.cpu_rpm = None;
            }
            assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::GMode));
        }
        l = good;
        assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::Balanced));
        // Quiet, from Command Center, and later the G key.
        let (mut s, mut n, mut l) = start();
        l.profile = Some(Profile::Quiet);
        assert_eq!(step(&mut s, &mut n, &mut l), None);
        l.profile = Some(Profile::GMode);
        assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::GMode));
    }

    /// G-Mode is cooling the CPU when the game ends.
    #[test]
    fn the_heat_comes_before_the_end_of_the_game() {
        let (mut s, mut n, mut l) = (switcher(), 0, boosted(60, Some(50), 0));
        s.ask(Some(Mode::Custom));
        assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::Custom));
        s.status.cooling = true;
        l = at(85, 5_000, Profile::GMode);
        s.ask(None);
        assert_eq!(step(&mut s, &mut n, &mut l), Some(Mode::GMode));
        assert!(s.status.cooling && !s.custom && s.asked.is_none());
    }

    #[test]
    fn a_game_waits_for_command_center_and_for_a_good_reading() {
        let busy = Rules {
            conflict: || true,
            ..RULES
        };
        let (mut s, l) = (switcher(), boosted(60, Some(50), 0));
        s.ask(Some(Mode::GMode));
        assert_eq!(asked(&mut s, 0..10, &l, busy), []);
        assert_eq!(asked(&mut s, 10..12, &Reading::default(), RULES), []);
        let on = (12, Mode::GMode, Reason::Game);
        assert_eq!(asked(&mut s, 12..13, &l, RULES), [on]);
    }

    /// Custom already failed there, so it is not tried again.
    #[test]
    fn a_fan_that_stops_in_custom_gets_g_mode_at_once() {
        let mut s = switcher();
        let stopped = Reading {
            cpu_rpm: Some(0),
            ..boosted(55, Some(45), QUIET_BOOST)
        };
        let help = asked(&mut s, 0..8, &stopped, RULES);
        assert_eq!(help, [(6, Mode::GMode, Reason::Fan)]);
    }
}
