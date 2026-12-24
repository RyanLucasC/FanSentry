//! Keyboard light of the Dell G15 5515, in four zones.
//!
//! Only sends temporary animations, from a closed list of commands: nothing here can write the
//! controller's flash, its power animations or its firmware.

mod device;
mod protocol;
mod scene;
mod sim;

pub use scene::{temperature_color, Color, Effect, Scene, ZONES};
pub use sim::SimulatedKeyboard;

use protocol::{Action, Command, Mode};
use std::fmt;
use std::time::{Duration, Instant};

/// Controller id of each zone, in the order of [`Scene::colors`] (meant to be left to right).
///
/// Not confirmed on the 5515. If the order is wrong, or nothing lights up, correct it here with
/// what the `identify_zones` example shows.
pub const ZONE_IDS: [u8; ZONES] = ZONE_ID_SETS[0];

/// Ids used by the four-zone keyboards of this family. No other id is ever sent.
pub const ZONE_ID_SETS: [[u8; ZONES]; 2] = [[0x00, 0x01, 0x02, 0x03], [0x10, 0x11, 0x12, 0x13]];

/// Shortest time between two changes caused only by the temperature.
const TEMPERATURE_EVERY: Duration = Duration::from_secs(5);
/// Time of each step of an animation, in milliseconds.
const STEP_MS: u16 = 2_000;
const RAINBOW: [Color; 6] = [
    Color::new(255, 0, 0),
    Color::new(255, 255, 0),
    Color::new(0, 255, 0),
    Color::new(0, 255, 255),
    Color::new(0, 0, 255),
    Color::new(255, 0, 255),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LightError {
    /// The expected controller is not in this computer.
    NotFound,
    /// Another program holds the controller for itself.
    Busy,
    /// The controller took too long. Connect again before the next attempt.
    NoReply,
    /// The controller, or our own check, did not accept the command.
    Refused,
    System(String),
}

impl fmt::Display for LightError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            LightError::NotFound => f.write_str("keyboard light controller not found"),
            LightError::Busy => f.write_str("keyboard light in use by another program"),
            LightError::NoReply => f.write_str("the keyboard light did not reply"),
            LightError::Refused => f.write_str("the keyboard light refused the command"),
            LightError::System(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for LightError {}

/// Delivers one report, without the leading report number, and waits until it was accepted.
pub trait Transport: Send {
    fn send(&mut self, report: &[u8]) -> Result<(), LightError>;
}

/// Steps that a group of zones repeats.
type Program = Vec<(Vec<u8>, Vec<Action>)>;

pub struct Lights {
    transport: Box<dyn Transport>,
    /// What the keyboard shows, if known.
    shown: Option<(Scene, Program)>,
    sent_at: Option<Instant>,
}

impl Lights {
    /// Finds and opens the controller. Sends nothing to it.
    pub fn connect() -> Result<Lights, LightError> {
        Ok(Lights::with(Box::new(device::Controller::open()?)))
    }

    pub fn with(transport: Box<dyn Transport>) -> Lights {
        Lights {
            transport,
            shown: None,
            sent_at: None,
        }
    }

    /// Shows the scene, or does nothing if it is already there.
    ///
    /// The controller needs pauses: a change takes 1 to 2 seconds. Keep it off the window's thread.
    pub fn apply(&mut self, scene: &Scene, cpu_c: Option<u8>) -> Result<(), LightError> {
        self.apply_at(scene, cpu_c, Instant::now())
    }

    fn apply_at(
        &mut self,
        scene: &Scene,
        cpu_c: Option<u8>,
        now: Instant,
    ) -> Result<(), LightError> {
        let program = program(scene, cpu_c);
        if let Some((shown, playing)) = &self.shown {
            let recent = self
                .sent_at
                .is_some_and(|at| now.saturating_duration_since(at) < TEMPERATURE_EVERY);
            // With the same scene, only the temperature can have changed: the next reading retries.
            if *playing == program || (shown == scene && recent) {
                return Ok(());
            }
        }
        self.play(&program)?;
        self.shown = Some((scene.clone(), program));
        self.sent_at = Some(now);
        Ok(())
    }

    /// Makes the next `apply` send everything, for when something else may have changed the lights
    /// (the laptop woke up, or AWCC applied its own theme).
    pub fn forget(&mut self) {
        self.shown = None;
    }

    /// Lights a single zone in white, by its position in [`Scene::colors`].
    pub fn light_only(&mut self, zone: usize) -> Result<(), LightError> {
        self.light_id(*ZONE_IDS.get(zone).ok_or(LightError::Refused)?)
    }

    /// Lights a single controller id in white and turns off the others of its set.
    /// Only takes ids from [`ZONE_ID_SETS`].
    pub fn light_id(&mut self, id: u8) -> Result<(), LightError> {
        let set = ZONE_ID_SETS
            .iter()
            .find(|set| set.contains(&id))
            .ok_or(LightError::Refused)?;
        let others = set.iter().copied().filter(|other| *other != id).collect();
        self.play(&vec![
            (vec![id], vec![still(Color::new(255, 255, 255))]),
            (others, vec![still(Color::BLACK)]),
        ])
    }

    fn play(&mut self, program: &Program) -> Result<(), LightError> {
        // If it fails halfway, what the keyboard shows is unknown.
        self.shown = None;
        self.send(Command::Begin)?;
        for (zones, actions) in program {
            self.send(Command::Select(zones.clone()))?;
            for part in actions.chunks(protocol::MAX_ACTIONS) {
                self.send(Command::Add(part.to_vec()))?;
            }
        }
        self.send(Command::Play)
    }

    fn send(&mut self, command: Command) -> Result<(), LightError> {
        self.transport.send(&command.encode())
    }
}

fn still(color: Color) -> Action {
    Action {
        mode: Mode::Still,
        duration_ms: STEP_MS,
        color,
    }
}

fn morph(color: Color) -> Action {
    Action {
        mode: Mode::Morph,
        ..still(color)
    }
}

fn program(scene: &Scene, cpu_c: Option<u8>) -> Program {
    // Brightness goes in the colors: sources disagree on which way the controller's own dimmer works.
    let dim = |color: Color| color.dimmed(scene.brightness);
    let mut program = Program::new();
    for (id, color) in ZONE_IDS.into_iter().zip(scene.colors) {
        let actions = match scene.effect {
            _ if !scene.on => vec![still(Color::BLACK)],
            Effect::Static => vec![still(dim(color))],
            Effect::Breathing => vec![morph(dim(color)), morph(Color::BLACK)],
            Effect::ColorCycle => RAINBOW.map(|c| morph(dim(c))).to_vec(),
            Effect::Temperature => vec![still(dim(temperature_color(cpu_c)))],
        };
        // Zones that do the same share the commands: fewer reports, and they stay in step.
        match program.iter_mut().find(|(_, same)| *same == actions) {
            Some((ids, _)) => ids.push(id),
            None => program.push((vec![id], actions)),
        }
    }
    program
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color::new(255, 0, 0);
    const BLUE: Color = Color::new(0, 0, 255);

    fn setup() -> (Lights, SimulatedKeyboard) {
        let keyboard = SimulatedKeyboard::new();
        (Lights::with(Box::new(keyboard.clone())), keyboard)
    }

    #[test]
    fn each_zone_gets_its_color() {
        let (mut lights, keyboard) = setup();
        let scene = Scene {
            colors: [RED, BLUE, RED, Color::new(1, 2, 3)],
            ..Scene::default()
        };
        lights.apply(&scene, None).unwrap();
        assert_eq!(keyboard.zones(), scene.colors);
        // Begin, three groups of select + add, play.
        assert_eq!(keyboard.accepted(), 8);
    }

    #[test]
    fn unchanged_scene_sends_nothing() {
        let (mut lights, keyboard) = setup();
        let scene = Scene::default();
        lights.apply(&scene, Some(50)).unwrap();
        let sent = keyboard.accepted();
        lights.apply(&scene, Some(90)).unwrap();
        assert_eq!(keyboard.accepted(), sent);
        lights.forget();
        lights.apply(&scene, Some(90)).unwrap();
        assert_eq!(keyboard.accepted(), sent * 2);
    }

    #[test]
    fn brightness_and_off_reach_the_keyboard() {
        let (mut lights, keyboard) = setup();
        let mut scene = Scene {
            colors: [RED; ZONES],
            brightness: 50,
            ..Scene::default()
        };
        lights.apply(&scene, None).unwrap();
        assert_eq!(keyboard.zones(), [Color::new(128, 0, 0); ZONES]);
        for effect in Effect::ALL {
            (scene.on, scene.effect) = (false, effect);
            lights.apply(&scene, Some(90)).unwrap();
            assert_eq!(keyboard.zones(), [Color::BLACK; ZONES]);
        }
    }

    #[test]
    fn moving_effects_are_left_to_the_controller() {
        let (mut lights, keyboard) = setup();
        let mut scene = Scene {
            effect: Effect::Breathing,
            colors: [BLUE; ZONES],
            ..Scene::default()
        };
        lights.apply(&scene, None).unwrap();
        assert_eq!(keyboard.steps(0), [BLUE, Color::BLACK]);
        scene.effect = Effect::ColorCycle;
        lights.apply(&scene, None).unwrap();
        assert_eq!(keyboard.steps(3), RAINBOW);
    }

    #[test]
    fn temperature_changes_are_spaced_out() {
        let (mut lights, keyboard) = setup();
        let mut scene = Scene {
            effect: Effect::Temperature,
            ..Scene::default()
        };
        let start = Instant::now();
        lights.apply_at(&scene, Some(40), start).unwrap();
        let cold = keyboard.zones();
        let soon = start + Duration::from_secs(1);
        lights.apply_at(&scene, Some(90), soon).unwrap();
        assert_eq!(keyboard.zones(), cold);
        lights
            .apply_at(&scene, Some(90), start + TEMPERATURE_EVERY)
            .unwrap();
        assert_eq!(keyboard.zones(), [temperature_color(Some(90)); ZONES]);
        // The user's own changes do not wait.
        scene.on = false;
        lights
            .apply_at(&scene, Some(90), start + TEMPERATURE_EVERY)
            .unwrap();
        assert_eq!(keyboard.zones(), [Color::BLACK; ZONES]);
    }

    #[test]
    fn failure_is_reported_and_sent_again_later() {
        let (mut lights, keyboard) = setup();
        let scene = Scene::default();
        keyboard.set_failure(Some(LightError::NoReply));
        assert_eq!(lights.apply(&scene, None), Err(LightError::NoReply));
        keyboard.set_failure(None);
        lights.apply(&scene, None).unwrap();
        assert_eq!(keyboard.zones(), scene.colors);
    }

    #[test]
    fn a_single_zone_can_be_lit() {
        let (mut lights, keyboard) = setup();
        for zone in 0..ZONES {
            lights.light_only(zone).unwrap();
            let lit = keyboard.zones().map(|c| c != Color::BLACK);
            assert_eq!(lit, std::array::from_fn(|i| i == zone));
        }
        assert_eq!(lights.light_only(ZONES), Err(LightError::Refused));
        assert_eq!(lights.light_id(0x04), Err(LightError::Refused));
        for id in ZONE_ID_SETS.as_flattened() {
            lights.light_id(*id).unwrap();
        }
    }
}
