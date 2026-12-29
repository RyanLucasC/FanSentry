//! Balanced, Custom or G-Mode, on the home page. The window never commands the laptop:
//! it asks the tray, and goes on showing what the readings say. A simulation asks its own monitor.

use crate::ui::MainWindow;
use fansentry_core::mode::{Levels, Mode, ModeStatus, SwitchError};
use fansentry_core::monitor::Control;
use fansentry_core::{tr, trf, Profile, Reading};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How the window reaches the tray, the only one that changes the mode.
#[derive(Clone, Copy)]
pub struct ModeLink {
    /// Returns whether the tray received it.
    pub request: fn(Mode) -> bool,
    /// `None` when the tray did not answer in time.
    pub status: fn() -> Option<ModeStatus>,
    /// The laptop must not hibernate.
    pub stay: fn(),
}

/// How often the tray is asked, unless a change is under way.
const ASK: Duration = Duration::from_secs(1);
/// Times in a row without an answer until the buttons go away.
const MISSES: u32 = 3;

/// After a choice, how long the answer to an older one is ignored.
const ANSWER: Duration = Duration::from_secs(1);
/// The window reads by itself every 2 s, so it sees the new profile after the tray does.
const CATCH_UP: Duration = Duration::from_secs(6);
/// How long the window says that the tray is out of reach.
const SHOW_REFUSAL: Duration = Duration::from_secs(60);

/// What the person chose for Custom, for the monitor of a simulation. The tray reads the settings.
static LEVELS: Mutex<Option<Levels>> = Mutex::new(None);

pub fn levels() -> Levels {
    let chosen = LEVELS.lock().unwrap_or_else(PoisonError::into_inner);
    chosen.unwrap_or_default()
}

pub fn connect_levels(window: &MainWindow, saved: Levels, save: fn(Levels)) {
    fn show(window: &MainWindow, levels: Levels) {
        *LEVELS.lock().unwrap_or_else(PoisonError::into_inner) = Some(levels);
        let [cpu, gpu] = levels.steps();
        window.set_cpu_step(cpu.into());
        window.set_gpu_step(gpu.into());
    }
    show(window, saved);
    let weak = window.as_weak();
    window.on_steps_chosen(move |cpu, gpu| {
        let steps = [cpu, gpu].map(|s| u8::try_from(s).unwrap_or_default());
        let levels = Levels::from_steps(steps);
        // Dragging says the same step many times.
        if let Some(window) = weak.upgrade().filter(|_| levels != self::levels()) {
            save(levels);
            show(&window, levels);
        }
    });
}

#[derive(Default)]
struct State {
    status: ModeStatus,
    profile: Option<Profile>,
    /// The mode the readings show.
    current: Option<Mode>,
    /// Mode on its way, and when it was last heard of.
    asked: Option<(Mode, Instant)>,
    /// The tray did not receive the choice.
    refused: Option<Instant>,
    checked: Option<Instant>,
    misses: u32,
}

impl State {
    /// Is it time to ask the tray again?
    fn is_due(&self, now: Instant) -> bool {
        self.asked.is_some()
            || self.status.switching.is_some()
            || self
                .checked
                .is_none_or(|at| now.saturating_duration_since(at) >= ASK)
    }

    /// The last answer goes on counting while the tray is only busy for a moment.
    fn answered(&mut self, status: Option<ModeStatus>, now: Instant) -> ModeStatus {
        self.checked = Some(now);
        self.misses = if status.is_some() { 0 } else { self.misses + 1 };
        match status {
            Some(status) => status,
            None if self.misses < MISSES => self.status,
            None => ModeStatus::default(),
        }
    }

    fn update(&mut self, status: ModeStatus, reading: &Reading, now: Instant) {
        self.status = status;
        let current = Mode::shown_by(reading);
        if status.switching.is_some() || current != self.current {
            // Chosen in another way since then.
            self.refused = None;
        }
        (self.profile, self.current) = (reading.profile, current);
        if let Some(mode) = status.switching {
            self.asked = Some((mode, now));
        } else if let Some((mode, at)) = self.asked {
            let age = now.saturating_duration_since(at);
            let over = self.current == Some(mode) || status.problem.is_some();
            if age >= CATCH_UP || (age >= ANSWER && over) {
                self.asked = None;
            }
        }
        let expired = |at: Instant| now.saturating_duration_since(at) >= SHOW_REFUSAL;
        if self.refused.is_some_and(expired) {
            self.refused = None;
        }
    }

    /// Should this choice be sent? Not twice, and not while another one is on its way.
    fn accepts(&self, mode: Mode, now: Instant) -> bool {
        let waiting = self
            .asked
            .is_some_and(|(_, at)| now.saturating_duration_since(at) < ANSWER);
        self.status.available
            && self.status.switching.is_none()
            && !waiting
            && self.current != Some(mode)
    }

    fn highlighted(&self) -> Option<Mode> {
        self.asked.map(|(mode, _)| mode).or(self.current)
    }

    fn note(&self) -> String {
        if let Some((mode, _)) = self.asked {
            return trf!(
                "Changing to {}...",
                "Mudando para {}...",
                "Cambiando a {}...",
                mode.name()
            );
        }
        if self.refused.is_some() {
            return SwitchError::NotAvailable.to_string();
        }
        if let Some(problem) = self.status.problem {
            return problem.to_string();
        }
        if self.status.rescued {
            return tr(
                "A fan had stopped. FanSentry keeps G-Mode on.",
                "Uma ventoinha parou. O FanSentry mantém o G-Mode.",
                "Un ventilador se detuvo. FanSentry mantiene G-Mode.",
            )
            .into();
        }
        if self.status.cooling {
            return tr(
                "G-Mode is cooling the CPU. Then your mode comes back.",
                "O G-Mode está esfriando a CPU. Depois, seu modo volta.",
                "G-Mode enfría la CPU. Después vuelve tu modo.",
            )
            .into();
        }
        if self.status.restarted {
            return tr(
                "A fan had stopped. FanSentry turned Custom on.",
                "Uma ventoinha parou. O FanSentry ligou o Personalizado.",
                "Un ventilador se detuvo. FanSentry activó Personalizado.",
            )
            .into();
        }
        match self.profile {
            // No button is lit: say what is on.
            Some(profile) if self.status.available && self.current.is_none() => {
                trf!(
                    "Profile: {profile}",
                    "Perfil: {profile}",
                    "Perfil: {profile}"
                )
            }
            _ => String::new(),
        }
    }
}

pub struct Modes {
    link: Option<ModeLink>,
    state: RefCell<State>,
}

/// `controls` belongs to the window's own monitor, and only a simulation gets commands there.
pub fn connect(
    window: &MainWindow,
    link: Option<ModeLink>,
    controls: Sender<Control>,
) -> Rc<Modes> {
    let modes = Rc::new(Modes {
        link,
        state: RefCell::default(),
    });
    window.on_stay_clicked({
        let (modes, weak, controls) = (Rc::clone(&modes), window.as_weak(), controls.clone());
        move || {
            match modes.link {
                Some(link) => (link.stay)(),
                None => drop(controls.send(Control::Stay)),
            }
            modes.state.borrow_mut().status.hibernating = None;
            if let Some(window) = weak.upgrade() {
                window.set_hibernating(-1);
            }
        }
    });
    window.on_mode_clicked({
        let (modes, weak) = (Rc::clone(&modes), window.as_weak());
        move |id| {
            let (Some(&mode), Some(window)) = (Mode::ALL.get(id as usize), weak.upgrade()) else {
                return;
            };
            let now = Instant::now();
            if !modes.state.borrow().accepts(mode, now) {
                return;
            }
            let sent = match modes.link {
                Some(link) => (link.request)(mode),
                None => controls.send(Control::Switch(mode)).is_ok(),
            };
            let mut state = modes.state.borrow_mut();
            (state.asked, state.refused) = if sent {
                (Some((mode, now)), None)
            } else {
                (None, Some(now))
            };
            show(&window, &state);
        }
    });
    modes
}

impl Modes {
    /// `own` is the status of the window's own monitor, used only in a simulation.
    pub fn tick(&self, window: &MainWindow, own: ModeStatus, reading: &Reading) {
        let now = Instant::now();
        let mut state = self.state.borrow_mut();
        let status = match self.link {
            None => own,
            Some(link) if state.is_due(now) => state.answered((link.status)(), now),
            Some(_) => state.status,
        };
        state.update(status, reading, now);
        show(window, &state);
    }
}

fn show(window: &MainWindow, state: &State) {
    let highlighted = state.highlighted();
    let place = Mode::ALL.iter().position(|m| Some(*m) == highlighted);
    window.set_hibernating(state.status.hibernating.map_or(-1, i32::from));
    window.set_modes_available(state.status.available);
    window.set_mode(place.map_or(-1, |i| i as i32));
    window.set_mode_note(state.note().into());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(profile: Profile, g_mode: bool) -> Reading {
        Reading {
            profile: Some(profile),
            g_mode: Some(g_mode),
            ..Reading::default()
        }
    }

    const READY: ModeStatus = ModeStatus {
        available: true,
        switching: None,
        problem: None,
        rescued: false,
        restarted: false,
        cooling: false,
        hibernating: None,
    };

    #[test]
    fn a_choice_is_sent_once_and_stays_lit_until_the_reading_agrees() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let (balanced, g_mode) = (
            reading(Profile::Balanced, false),
            reading(Profile::GMode, true),
        );
        let mut s = State::default();
        assert!(
            !s.accepts(Mode::GMode, start),
            "nothing before the tray says it can"
        );
        s.update(READY, &balanced, start);
        assert!(!s.accepts(Mode::Balanced, start) && s.accepts(Mode::GMode, start));
        assert!(s.note().is_empty());

        s.asked = Some((Mode::GMode, start));
        assert!(!s.accepts(Mode::GMode, at(100)) && !s.accepts(Mode::Balanced, at(100)));
        let busy = ModeStatus {
            switching: Some(Mode::GMode),
            ..READY
        };
        s.update(busy, &balanced, at(2_000));
        assert!(!s.accepts(Mode::Balanced, at(9_000)));
        assert!(s.note().contains("G-Mode"));
        // The tray finished, but the window still has the old reading.
        s.update(READY, &balanced, at(3_500));
        assert_eq!(s.highlighted(), Some(Mode::GMode));
        s.update(READY, &g_mode, at(4_000));
        assert_eq!((s.asked, s.highlighted()), (None, Some(Mode::GMode)));
        // A choice that never shows up goes back to the truth.
        s.asked = Some((Mode::Balanced, at(5_000)));
        s.update(READY, &g_mode, at(11_000));
        assert_eq!(s.highlighted(), Some(Mode::GMode));
    }

    #[test]
    fn balanced_with_a_boost_lights_custom() {
        let start = Instant::now();
        let boosted = Reading {
            boost: Some([85; 2]),
            ..reading(Profile::Balanced, false)
        };
        let mut s = State::default();
        s.update(READY, &boosted, start);
        assert_eq!(s.highlighted(), Some(Mode::Custom));
        assert!(!s.accepts(Mode::Custom, start));
        assert!(s.accepts(Mode::Balanced, start) && s.accepts(Mode::GMode, start));
    }

    #[test]
    fn a_tray_busy_for_a_moment_does_not_hide_the_buttons() {
        let start = Instant::now();
        let mut s = State {
            status: READY,
            ..State::default()
        };
        assert!(s.is_due(start));
        for miss in 1..=MISSES {
            let status = s.answered(None, start);
            assert_eq!(status.available, miss < MISSES);
        }
        assert!(s.answered(Some(READY), start).available);
        assert!(!s.is_due(start + ASK / 2) && s.is_due(start + ASK));
    }

    #[test]
    fn failures_and_other_profiles_are_said() {
        let _turn = crate::text::language_turn();
        let start = Instant::now();
        let later = start + ANSWER;
        let mut s = State {
            asked: Some((Mode::GMode, start)),
            ..State::default()
        };
        let failed = ModeStatus {
            problem: Some(SwitchError::NotConfirmed),
            ..READY
        };
        s.update(failed, &reading(Profile::Balanced, false), later);
        assert_eq!(s.highlighted(), Some(Mode::Balanced));
        assert_eq!(s.note(), SwitchError::NotConfirmed.to_string());

        s.update(ModeStatus::default(), &Reading::default(), later);
        s.refused = Some(later);
        s.update(ModeStatus::default(), &Reading::default(), later);
        assert_eq!(s.note(), SwitchError::NotAvailable.to_string());
        // Then the person used the tray menu, and it worked.
        let busy = ModeStatus {
            switching: Some(Mode::GMode),
            ..READY
        };
        s.update(busy, &reading(Profile::Balanced, false), later);
        assert_eq!(s.refused, None);
        s.asked = None;
        s.update(
            READY,
            &reading(Profile::Custom, false),
            later + SHOW_REFUSAL,
        );
        assert_eq!(s.highlighted(), None);
        assert!(s.note().contains(&Profile::Custom.to_string()));
        assert!(s.accepts(Mode::Balanced, later + SHOW_REFUSAL));
        // The G key changed only half of it: every choice is open.
        s.update(
            READY,
            &reading(Profile::Balanced, true),
            later + SHOW_REFUSAL,
        );
        assert!(s.accepts(Mode::Balanced, later + SHOW_REFUSAL));

        let rescued = ModeStatus {
            rescued: true,
            ..READY
        };
        s.update(
            rescued,
            &reading(Profile::GMode, true),
            later + SHOW_REFUSAL,
        );
        assert!(s.note().contains("FanSentry"));
    }
}
