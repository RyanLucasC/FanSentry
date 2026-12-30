//! Keyboard light and per-game profiles, on a thread of their own: a change of light takes
//! seconds and must never hold the readings or the stuck fan alert.

use fansentry_core::mode::Mode;
use fansentry_core::monitor::Snapshot;
use fansentry_games::{
    enter_power, foreground_program, is_running, leave_power, load_rules, Change, GameRule, Watcher,
};
use fansentry_lights::{LightError, Lights, OnBattery, Scene, SimulatedKeyboard};
use fansentry_ui::LightStatus;
use fansentry_wmi::{load_light, load_light_battery, load_light_control, model, save_light_status};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

const TICK: Duration = Duration::from_millis(500);
/// The game in front is checked once in this many ticks.
const GAME_TICKS: u32 = 4;
/// A gap this long between two ticks means the laptop slept, and may have lost the colors.
const SLEPT: Duration = Duration::from_secs(20);
/// After a failure, waits before trying again. After the last one, only a new choice tries again.
const RETRY: Duration = Duration::from_secs(30);
const ATTEMPTS: u32 = 3;

/// After waking up, the controller needs a moment before it gets the colors again.
const REST: Duration = Duration::from_secs(3);

pub enum Signal {
    /// The laptop woke up.
    Woke,
    Stop,
}

pub struct Extras {
    signals: Sender<Signal>,
    thread: JoinHandle<()>,
    simulated: bool,
}

impl Extras {
    /// `on_compact` says when a game wants the compact window, and when it no longer does. `on_fans` says
    /// the mode a game wants, and `None` when it no longer does.
    pub fn start(
        snapshot: Arc<Mutex<Snapshot>>,
        simulated: bool,
        on_compact: impl Fn(bool) + Send + 'static,
        on_fans: impl Fn(Option<Mode>) + Send + 'static,
    ) -> Extras {
        let (signals, received) = channel();
        let thread = thread::spawn(move || {
            let mut games = Games::new(simulated);
            let mut keyboard = Keyboard::new(if simulated {
                || Ok(Lights::with(Box::new(SimulatedKeyboard::new())))
            } else {
                || Lights::connect(model().as_deref())
            });
            let mut status = None;
            let (began, mut last, mut tick) = (Instant::now(), Instant::now(), 0u32);
            let mut woke = None;
            loop {
                let signal = received.recv_timeout(TICK);
                let now = Instant::now();
                match signal {
                    Ok(Signal::Woke) => woke = Some(now),
                    Err(RecvTimeoutError::Timeout) => {}
                    Ok(Signal::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                }
                if now - last > SLEPT {
                    woke = Some(now);
                }
                last = now;
                if tick % GAME_TICKS == 0 {
                    if let Some(open) = games.check(began.elapsed()) {
                        on_compact(open);
                    }
                    for fans in games.fans.drain(..) {
                        on_fans(fans);
                    }
                }
                tick = tick.wrapping_add(1);
                if let Some(at) = woke {
                    if now - at < REST {
                        continue;
                    }
                    woke = None;
                    keyboard.wake();
                }

                let wanted = load_light_control().then(|| {
                    let saved = load_light().and_then(|text| Scene::from_text(&text));
                    let choice = OnBattery::from_name(&load_light_battery());
                    choose(saved.unwrap_or_default(), games.scene(), choice, on_battery)
                });
                let cpu_c = snapshot
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .reading
                    .cpu_c;
                let new = keyboard.show(wanted, cpu_c, now);
                if status != Some(new) && !simulated {
                    save_light_status(new.name());
                    status = Some(new);
                }
            }
            games.end();
            // The light of a game, or the one for the battery, does not outlive FanSentry.
            if load_light_control() {
                if let Some(saved) = load_light().and_then(|text| Scene::from_text(&text)) {
                    keyboard.put_back(&saved);
                }
            }
        });
        Extras {
            signals,
            thread,
            simulated,
        }
    }

    pub fn signals(&self) -> Sender<Signal> {
        self.signals.clone()
    }

    /// Puts back what a game changed. Does not wait for a keyboard that stopped replying.
    pub fn finish(self) {
        let _ = self.signals.send(Signal::Stop);
        let limit = Instant::now() + Duration::from_secs(3);
        while !self.thread.is_finished() && Instant::now() < limit {
            thread::sleep(Duration::from_millis(20));
        }
        if !self.thread.is_finished() && !self.simulated {
            leave_power();
        }
    }
}

/// Light to show now. Lights the person turned off stay off, even in a game.
fn choose(
    saved: Scene,
    game: Option<Scene>,
    choice: OnBattery,
    on_battery: impl Fn() -> bool,
) -> Scene {
    if !saved.on {
        return saved;
    }
    let scene = game.unwrap_or(saved);
    if choice != OnBattery::Same && on_battery() {
        choice.adapt(scene)
    } else {
        scene
    }
}

fn on_battery() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: the pointer refers to a live local variable.
    let known = unsafe { GetSystemPowerStatus(&mut status) }.is_ok();
    // 1 is plugged in and 255 is unknown.
    known && status.ACLineStatus == 0
}

struct Games {
    watcher: Watcher,
    /// Made-up data must not change Windows.
    simulated: bool,
    /// A power mode is still to be put back, from now or from a run that ended badly.
    pending: bool,
    /// Changes of the fans still to be told.
    fans: Vec<Option<Mode>>,
}

impl Games {
    fn new(simulated: bool) -> Games {
        Games {
            watcher: Watcher::default(),
            simulated,
            pending: !simulated,
            fans: Vec::new(),
        }
    }

    /// Returns whether the compact window should open or close, when that changes.
    fn check(&mut self, now: Duration) -> Option<bool> {
        let rules = load_rules();
        let playing = self.watcher.current().map(|g| g.program.clone());
        let mut compact = None;
        if !rules.0.is_empty() || playing.is_some() {
            let front = foreground_program();
            let running = playing.is_some_and(|g| front.as_ref() != Some(&g) && is_running(&g));
            while let Some(change) = self.watcher.observe(now, front.as_deref(), running, &rules) {
                match change {
                    Change::Entered(game) => {
                        compact = Some(game.compact);
                        if game.fans.is_some() {
                            self.fans.push(game.fans);
                        }
                        if let (Some(mode), false) = (game.power, self.simulated) {
                            self.pending = true;
                            enter_power(mode);
                        }
                    }
                    Change::Left => {
                        compact = Some(false);
                        self.fans.push(None);
                        self.end();
                    }
                }
            }
        }
        if self.pending && self.watcher.current().is_none() {
            self.end();
        }
        compact
    }

    /// Light saved for the game being played.
    fn scene(&self) -> Option<Scene> {
        let game: &GameRule = self.watcher.current()?;
        Scene::from_text(game.scene.as_deref()?)
    }

    fn end(&mut self) {
        if self.pending {
            self.pending = !leave_power();
        }
    }
}

struct Keyboard {
    connect: fn() -> Result<Lights, LightError>,
    lights: Option<Lights>,
    wanted: Option<Scene>,
    failures: u32,
    failed_at: Option<Instant>,
    status: LightStatus,
}

impl Keyboard {
    fn new(connect: fn() -> Result<Lights, LightError>) -> Keyboard {
        Keyboard {
            connect,
            lights: None,
            wanted: None,
            failures: 0,
            failed_at: None,
            status: LightStatus::Unknown,
        }
    }

    /// Connects again after a sleep: the controller may have left and come back.
    fn wake(&mut self) {
        (self.lights, self.failures, self.failed_at) = (None, 0, None);
    }

    /// Before leaving: shows the light the person saved, if a working keyboard shows another.
    fn put_back(&mut self, saved: &Scene) {
        if self.wanted.as_ref().is_some_and(|wanted| wanted != saved) {
            if let Some(lights) = &mut self.lights {
                let _ = lights.apply(saved, None);
            }
        }
    }

    /// With `None`, lets go of the keyboard and sends nothing.
    fn show(&mut self, wanted: Option<Scene>, cpu_c: Option<u8>, now: Instant) -> LightStatus {
        if wanted != self.wanted {
            // Only sends once the choice stops changing: someone may be dragging a color, and too
            // many commands in a row can hang the controller.
            let connect = self.connect;
            let lights = self.lights.take().filter(|_| wanted.is_some());
            *self = Keyboard {
                lights,
                status: if wanted.is_some() {
                    self.status
                } else {
                    LightStatus::Unknown
                },
                // A keyboard in trouble gets its rest, even if turned off and on again meanwhile.
                failed_at: self.failed_at,
                wanted,
                ..Keyboard::new(connect)
            };
            return self.status;
        }
        let Some(scene) = &self.wanted else {
            return self.status;
        };
        let waiting = self.failed_at.is_some_and(|at| now - at < RETRY);
        if self.failures >= ATTEMPTS || waiting {
            return self.status;
        }
        let lights = match self.lights.take() {
            Some(lights) => Ok(lights),
            None => (self.connect)(),
        };
        let result = lights.and_then(|mut lights| {
            lights.apply(scene, cpu_c)?;
            self.lights = Some(lights);
            Ok(())
        });
        self.status = match result {
            Ok(()) => {
                (self.failures, self.failed_at) = (0, None);
                LightStatus::Working
            }
            Err(e) => {
                (self.failures, self.failed_at) = (self.failures + 1, Some(now));
                match e {
                    LightError::NotFound => LightStatus::NotFound,
                    _ => LightStatus::Failed,
                }
            }
        };
        self.status
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fansentry_lights::{Color, ZONES};
    use std::cell::{Cell, RefCell};

    thread_local! {
        static KEYBOARD: RefCell<SimulatedKeyboard> = RefCell::new(SimulatedKeyboard::new());
        static CONNECTIONS: Cell<u32> = const { Cell::new(0) };
    }

    fn connect() -> Result<Lights, LightError> {
        CONNECTIONS.set(CONNECTIONS.get() + 1);
        Ok(Lights::with(Box::new(KEYBOARD.with_borrow(Clone::clone))))
    }

    fn scene(r: u8) -> Option<Scene> {
        Some(Scene {
            colors: [Color::new(r, 0, 0); ZONES],
            ..Scene::default()
        })
    }

    #[test]
    fn sends_nothing_until_the_person_turns_it_on_and_stops_choosing() {
        let simulated = KEYBOARD.with_borrow(Clone::clone);
        let (mut keyboard, now) = (Keyboard::new(connect), Instant::now());
        assert_eq!(keyboard.show(None, Some(50), now), LightStatus::Unknown);
        for r in 1..20 {
            keyboard.show(scene(r), Some(50), now);
        }
        assert_eq!((CONNECTIONS.get(), simulated.accepted()), (0, 0));
        assert_eq!(
            keyboard.show(scene(19), Some(50), now),
            LightStatus::Working
        );
        assert_eq!(simulated.zones(), [Color::new(19, 0, 0); ZONES]);
        let sent = simulated.accepted();
        keyboard.show(scene(19), Some(80), now);
        assert_eq!(simulated.accepted(), sent);
        keyboard.show(None, None, now);
        assert!(keyboard.lights.is_none() && simulated.accepted() == sent);
    }

    #[test]
    fn leaving_puts_the_saved_light_back() {
        let simulated = KEYBOARD.with_borrow(Clone::clone);
        let (mut keyboard, now) = (Keyboard::new(connect), Instant::now());
        let saved = scene(3).unwrap();
        keyboard.put_back(&saved);
        assert_eq!(simulated.accepted(), 0);
        for _ in 0..2 {
            keyboard.show(scene(7), Some(50), now);
        }
        keyboard.put_back(&saved);
        assert_eq!(simulated.zones(), saved.colors);
        let sent = simulated.accepted();
        for _ in 0..2 {
            keyboard.show(scene(3), Some(50), now);
        }
        keyboard.put_back(&saved);
        assert_eq!(simulated.accepted(), sent);
    }

    #[test]
    fn battery_and_off_come_before_the_game() {
        let (saved, game) = (Scene::default(), scene(5));
        let pick = |saved: &Scene, choice, battery| {
            choose(saved.clone(), game.clone(), choice, || battery)
        };
        assert_eq!(Some(pick(&saved, OnBattery::Off, false)), game);
        assert_eq!(pick(&saved, OnBattery::Dim, true).brightness, 40);
        assert!(!pick(&saved, OnBattery::Off, true).on);
        let off = Scene { on: false, ..saved };
        assert_eq!(pick(&off, OnBattery::Same, false), off);
    }

    #[test]
    fn a_keyboard_that_fails_is_left_alone() {
        let simulated = KEYBOARD.with_borrow(Clone::clone);
        simulated.set_failure(Some(LightError::NoReply));
        let (mut keyboard, start) = (Keyboard::new(connect), Instant::now());
        for second in 0..600 {
            keyboard.show(scene(9), Some(50), start + Duration::from_secs(second));
        }
        assert_eq!(
            (CONNECTIONS.get(), keyboard.status),
            (ATTEMPTS, LightStatus::Failed)
        );
        // Another color starts the count again, but not before the rest.
        let later = start + Duration::from_secs(600);
        simulated.set_failure(None);
        let resting = Keyboard {
            failed_at: Some(later),
            ..Keyboard::new(connect)
        };
        let mut resting = Keyboard {
            wanted: scene(9),
            ..resting
        };
        for _ in 0..3 {
            resting.show(scene(8), Some(50), later);
        }
        assert_eq!(CONNECTIONS.get(), ATTEMPTS);
        resting.show(scene(8), Some(50), later + RETRY);
        assert_eq!(resting.status, LightStatus::Working);
        // Turning it off and on again is a new chance, after the rest.
        simulated.set_failure(None);
        for wanted in [None, scene(9), scene(9)] {
            keyboard.show(wanted, Some(50), later);
        }
        assert_eq!(keyboard.status, LightStatus::Working);
        // Waking up connects again at once.
        let before = CONNECTIONS.get();
        keyboard.wake();
        keyboard.show(scene(9), Some(50), later);
        assert_eq!(CONNECTIONS.get(), before + 1);
    }
}
