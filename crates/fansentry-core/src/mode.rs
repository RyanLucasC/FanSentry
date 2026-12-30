//! Switching between Balanced, Custom and G-Mode. Every command is followed by a new reading: what the
//! firmware answers to the command itself is never taken as proof.

use crate::{tr, Query, ReadError, Reading, Source, CPU_FAN, GPU_FAN};
use std::fmt;
use std::time::Duration;

/// Code of the G-Mode profile. The firmware does not list it.
const G_MODE: u8 = 0xAB;
/// What Custom adds to Balanced, out of 255. Measured on the G15 5515 on 2026-12-28, with the graphics
/// card between 44 and 50 degrees: 77 gives 3,200 RPM, 85 gives 3,800 and 102 gives 4,200.
pub const QUIET_BOOST: u8 = 85;
/// The least while the laptop is warm.
pub const WARM_BOOST: u8 = 102;
/// Boosts go in steps of this size, so that the default and the warm one are steps too.
const STEP: u8 = 17;
/// The steps a person can choose. The lowest is a boost of 51: 2,100 RPM on the G15 5515, where no fan
/// stopped. The highest is all of it, 255.
pub const STEPS: std::ops::RangeInclusive<u8> = 3..=15;

/// How much Custom adds to each fan: the one of the CPU and the one of the graphics card. Always
/// steps on offer, whatever the text in the settings says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Levels([u8; 2]);

impl Default for Levels {
    fn default() -> Levels {
        Levels([QUIET_BOOST; 2])
    }
}

impl Levels {
    pub fn from_steps(steps: [u8; 2]) -> Levels {
        Levels(steps.map(|s| s.clamp(*STEPS.start(), *STEPS.end()) * STEP))
    }

    pub fn steps(self) -> [u8; 2] {
        self.0.map(|level| level / STEP)
    }

    pub fn to_text(self) -> String {
        let [cpu, gpu] = self.0;
        format!("{cpu},{gpu}")
    }

    pub fn from_text(text: &str) -> Option<Levels> {
        let (cpu, gpu) = text.split_once(',')?;
        let levels = [cpu.parse().ok()?, gpu.parse().ok()?];
        Levels::offers(levels).then_some(Levels(levels))
    }

    fn offers(boost: [u8; 2]) -> bool {
        boost
            .iter()
            .all(|b| b % STEP == 0 && STEPS.contains(&(b / STEP)))
    }

    pub(crate) fn quiet(self) -> [u8; 2] {
        self.0
    }

    /// While the laptop is warm: always more than the choice, unless that is already all of it.
    pub(crate) fn warm(self) -> [u8; 2] {
        self.0.map(|b| b.saturating_add(STEP).max(WARM_BOOST))
    }

    /// To get a stopped fan going. Only the default was seen doing it.
    pub(crate) fn starting(self) -> [u8; 2] {
        self.0.map(|b| b.max(QUIET_BOOST))
    }
}
/// How many times the result is read, and the pause before each one.
const CHECKS: u32 = 6;
const PAUSE: Duration = Duration::from_millis(400);
/// G-Mode was measured at 5,000 RPM within 10 s, and Balanced at 3,400 at most.
pub const G_MODE_RPM: u16 = 4_000;

/// Modes the person can choose. The firmware goes on driving the fans in all of them.
/// In order of how much air they move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd)]
pub enum Mode {
    Balanced,
    /// The Balanced profile with a boost, so that the fans never stop. Plain Balanced stops both fans of
    /// a cold G15 5515. Not the `Custom` profile of Command Center.
    Custom,
    GMode,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Balanced, Mode::Custom, Mode::GMode];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Balanced => tr("Balanced", "Equilibrado", "Equilibrado"),
            Mode::Custom => tr("Custom", "Personalizado", "Personalizado"),
            Mode::GMode => "G-Mode",
        }
    }

    /// For the settings. The same in every language.
    pub fn id(self) -> &'static str {
        match self {
            Mode::Balanced => "balanced",
            Mode::Custom => "custom",
            Mode::GMode => "g-mode",
        }
    }

    pub fn from_id(id: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.id() == id)
    }

    /// The mode a reading shows. Profile and Game Shift must agree: the G key may change only one
    /// of them, and then choosing a mode puts things right.
    pub fn shown_by(reading: &Reading) -> Option<Mode> {
        match (reading.profile?, reading.g_mode) {
            (crate::Profile::Balanced, Some(false) | None) => Some(match reading.boost {
                Some([cpu, gpu]) if cpu > 0 && gpu > 0 => Mode::Custom,
                _ => Mode::Balanced,
            }),
            (crate::Profile::GMode, Some(true) | None) => Some(Mode::GMode),
            _ => None,
        }
    }
}

/// Closed list of everything that changes the fans. None of them can make a fan slower than the
/// firmware wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Activates a profile of the firmware. Only this module can build one.
    Activate(Profile),
    /// Flips Game Shift: it does not turn it on. Only sent right after reading the current state.
    ToggleGameShift,
    /// Adds to the speed the firmware chose.
    Boost(Boost),
}

/// One fan and how much to add. Only this module can build one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Boost {
    fan: u8,
    level: u8,
}

/// A profile code the firmware listed as Balanced, or G-Mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile(u8);

impl Command {
    /// Method and number sent to the firmware: operation in the first byte, argument in the second.
    pub const fn call(self) -> (&'static str, u32) {
        match self {
            Command::Activate(Profile(code)) => ("Thermal_Control", 0x01 | (code as u32) << 8),
            Command::ToggleGameShift => ("GameShiftStatus", 0x01),
            Command::Boost(Boost { fan, level }) => (
                "Thermal_Control",
                0x02 | (fan as u32) << 8 | (level as u32) << 16,
            ),
        }
    }
}

/// The Balanced code of this laptop, when the firmware lists one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Balanced(u8);

impl Balanced {
    pub(crate) fn from_code(code: u32) -> Option<Balanced> {
        // One family of codes for each generation. A model never has both.
        matches!(code, 0x97 | 0xA0).then_some(Balanced(code as u8))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchError {
    /// Alienware Command Center is running and would fight over the same setting.
    Conflict,
    /// Not a tested model, or not connected.
    NotAvailable,
    NoReply,
    /// Windows or the firmware refused.
    Refused,
    /// The command was accepted, but the laptop stayed as it was.
    NotConfirmed,
    /// G-Mode is on, but the CPU fan did not speed up.
    FanDidNotFollow,
}

impl SwitchError {
    const ALL: [SwitchError; 6] = [
        SwitchError::Conflict,
        SwitchError::NotAvailable,
        SwitchError::NoReply,
        SwitchError::Refused,
        SwitchError::NotConfirmed,
        SwitchError::FanDidNotFollow,
    ];
}

impl From<ReadError> for SwitchError {
    fn from(e: ReadError) -> SwitchError {
        match e {
            ReadError::NoReply => SwitchError::NoReply,
            ReadError::NoInterface | ReadError::NotPresent => SwitchError::NotAvailable,
            _ => SwitchError::Refused,
        }
    }
}

impl fmt::Display for SwitchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SwitchError::Conflict => tr(
                "Mode not changed: close Alienware Command Center first.",
                "O modo não mudou: feche o Alienware Command Center.",
                "El modo no cambió: cierra antes Alienware Command Center.",
            ),
            SwitchError::NotAvailable => tr(
                "Mode not changed: not available right now.",
                "O modo não mudou: indisponível agora.",
                "El modo no cambió: no disponible ahora.",
            ),
            SwitchError::NoReply => tr(
                "The laptop did not reply. Check the mode in a minute.",
                "O notebook não respondeu. Confira o modo em um minuto.",
                "El portátil no respondió. Comprueba el modo en un minuto.",
            ),
            SwitchError::Refused => tr(
                "The laptop refused to change the mode.",
                "O notebook recusou a troca de modo.",
                "El portátil rechazó el cambio de modo.",
            ),
            SwitchError::NotConfirmed => tr(
                "The laptop did not change the mode.",
                "O notebook não trocou de modo.",
                "El portátil no cambió de modo.",
            ),
            SwitchError::FanDidNotFollow => tr(
                "G-Mode is on, but the CPU fan did not speed up.",
                "G-Mode ligado, mas a ventoinha da CPU não acelerou.",
                "G-Mode activado, pero el ventilador de la CPU no aceleró.",
            ),
        })
    }
}

/// What the screens show about the modes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModeStatus {
    /// The buttons only exist on a tested laptop.
    pub available: bool,
    pub switching: Option<Mode>,
    pub problem: Option<SwitchError>,
    /// FanSentry itself turned G-Mode on, because of a stuck fan.
    pub rescued: bool,
    /// FanSentry itself turned Custom on, because a fan had stopped.
    pub restarted: bool,
    /// FanSentry itself turned G-Mode on to cool a hot CPU, and will go back to the mode of before.
    pub cooling: bool,
    /// Seconds until the laptop hibernates, in an emergency. Zero means now.
    pub hibernating: Option<u8>,
}

impl ModeStatus {
    /// As one number, for the window to ask the tray. Zero is "nothing available".
    pub fn to_code(self) -> u32 {
        let place = |found: Option<usize>| found.map_or(0, |i| i as u32 + 1);
        let switching = place(Mode::ALL.iter().position(|m| Some(*m) == self.switching));
        let problem = place(
            SwitchError::ALL
                .iter()
                .position(|e| Some(*e) == self.problem),
        );
        u32::from(self.available)
            | switching << 1
            | problem << 4
            | u32::from(self.rescued) << 8
            | u32::from(self.restarted) << 9
            | u32::from(self.cooling) << 10
            | self.hibernating.map_or(0, |s| u32::from(s) + 1) << 11
    }

    pub fn from_code(code: u32) -> ModeStatus {
        let at = |shift: u32, mask: u32| ((code >> shift & mask) as usize).checked_sub(1);
        ModeStatus {
            available: code & 1 != 0,
            switching: at(1, 0b111).and_then(|i| Mode::ALL.get(i).copied()),
            problem: at(4, 0b1111).and_then(|i| SwitchError::ALL.get(i).copied()),
            rescued: code >> 8 & 1 != 0,
            restarted: code >> 9 & 1 != 0,
            cooling: code >> 10 & 1 != 0,
            hibernating: at(11, 0xFF).map(|s| s as u8),
        }
    }
}

/// Changes the mode and returns only when a new reading confirms it.
///
/// Each command is sent once at most. If going to G-Mode stops halfway, it goes back to Balanced.
/// `boost` is what Custom adds to each fan. `pause` waits, and answers whether commands may still be sent: the laptop may be going to sleep.
pub fn switch(
    source: &mut dyn Source,
    balanced: Balanced,
    mode: Mode,
    boost: [u8; 2],
    pause: &mut dyn FnMut(Duration) -> bool,
) -> Result<(), SwitchError> {
    let mut sent = false;
    let result = go(source, balanced, mode, pause, &mut sent);
    match (mode, result) {
        // The boost only leaves after the new mode is on, or the fans could stop on the way. In G-Mode
        // it makes no difference, so a failure there is not one of the switch.
        (Mode::GMode, Ok(())) => {
            let _ = set_boost(source, [0; 2], pause);
            Ok(())
        }
        (Mode::Balanced, Ok(())) => set_boost(source, [0; 2], pause),
        (Mode::Custom, Ok(())) => set_boost(source, boost, pause),
        // An interface that does not reply is left alone, and so is a mode nobody touched.
        (Mode::GMode, Err(e)) if sent && e != SwitchError::NoReply => {
            let _ = go(source, balanced, Mode::Balanced, pause, &mut sent);
            Err(e)
        }
        (_, result) => result,
    }
}

/// Sets the boost of each fan, sending only what is different, and confirms it.
pub(crate) fn set_boost(
    source: &mut dyn Source,
    boost: [u8; 2],
    pause: &mut dyn FnMut(Duration) -> bool,
) -> Result<(), SwitchError> {
    for (fan, level) in [CPU_FAN, GPU_FAN].into_iter().zip(boost) {
        if source.query(Query::Boost, fan)? == u32::from(level) {
            continue;
        }
        if !pause(Duration::ZERO) {
            return Err(SwitchError::NotConfirmed);
        }
        let boost = Command::Boost(Boost { fan, level });
        if matches!(source.command(boost)?, 0xFFFF_FFFE | u32::MAX) {
            return Err(SwitchError::Refused);
        }
        confirm(source, (Query::Boost, fan), level.into(), pause)?;
    }
    Ok(())
}

fn go(
    source: &mut dyn Source,
    Balanced(balanced): Balanced,
    mode: Mode,
    pause: &mut dyn FnMut(Duration) -> bool,
    sent: &mut bool,
) -> Result<(), SwitchError> {
    let mut send = |source: &mut dyn Source, command, pause: &mut dyn FnMut(Duration) -> bool| {
        if !pause(Duration::ZERO) {
            return Err(SwitchError::NotConfirmed);
        }
        *sent = true;
        match source.command(command)? {
            0xFFFF_FFFE | u32::MAX => Err(SwitchError::Refused),
            _ => Ok(()),
        }
    };
    let (code, shift) = match mode {
        Mode::Balanced | Mode::Custom => (balanced, 0),
        Mode::GMode => (G_MODE, 1),
    };
    // The G key also flips Game Shift, so the state is read again right before the command.
    if read(source, (Query::GMode, 0))? != shift {
        send(source, Command::ToggleGameShift, pause)?;
        confirm(source, (Query::GMode, 0), shift, pause)?;
    }
    if read(source, (Query::CurrentProfile, 0))? & 0xFF != u32::from(code) {
        send(source, Command::Activate(Profile(code)), pause)?;
    }
    confirm(source, (Query::CurrentProfile, 0), code.into(), pause)?;
    // The profile may have changed Game Shift too.
    confirm(source, (Query::GMode, 0), shift, pause)
}

fn read(source: &mut dyn Source, (query, item): (Query, u8)) -> Result<u32, SwitchError> {
    match (query, source.query(query, item)?) {
        // Without knowing the current state, toggling could do the opposite.
        (Query::GMode, 2..) | (_, 0x200..) => Err(SwitchError::Refused),
        (_, value) => Ok(value),
    }
}

fn confirm(
    source: &mut dyn Source,
    query: (Query, u8),
    wanted: u32,
    pause: &mut dyn FnMut(Duration) -> bool,
) -> Result<(), SwitchError> {
    for check in 0..CHECKS {
        if check > 0 {
            pause(PAUSE);
        }
        if read(source, query)? & 0xFF == wanted {
            return Ok(());
        }
    }
    Err(SwitchError::NotConfirmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_only_the_planned_ones() {
        let boost = Boost {
            fan: 0x33,
            level: 0x55,
        };
        assert_eq!(
            Command::Boost(boost).call(),
            ("Thermal_Control", 0x0055_3302)
        );
        assert_eq!(
            Command::ToggleGameShift.call(),
            ("GameShiftStatus", 0x0000_0001)
        );
        assert_eq!(
            Command::Activate(Profile(G_MODE)).call(),
            ("Thermal_Control", 0x0000_AB01)
        );
        // The profile of Command Center (0x00) can never be chosen here.
        for code in 0..=0xFFF {
            assert_eq!(
                Balanced::from_code(code).is_some(),
                code == 0x97 || code == 0xA0
            );
        }
    }

    #[test]
    fn only_the_steps_on_offer_are_accepted() {
        let default = Levels::default();
        assert_eq!((default.quiet(), default.warm()), ([85; 2], [102; 2]));
        assert_eq!(default.starting(), [85; 2]);
        for cpu in STEPS {
            for gpu in STEPS {
                let levels = Levels::from_steps([cpu, gpu]);
                assert_eq!(levels.steps(), [cpu, gpu]);
                assert_eq!(Levels::from_text(&levels.to_text()), Some(levels));
                assert!(Levels::offers(levels.warm()) && Levels::offers(levels.starting()));
                for (quiet, warm) in levels.quiet().into_iter().zip(levels.warm()) {
                    assert!(quiet >= 51 && warm >= WARM_BOOST);
                    assert!(warm > quiet || quiet == 255);
                }
            }
        }
        assert_eq!(Levels::from_steps([0, 99]).quiet(), [51, 255]);
        for text in [
            "", "85", "0,0", "34,85", "85,86", "85,272", "85,85,85", "-1,85",
        ] {
            assert_eq!(Levels::from_text(text), None, "{text}");
        }
    }

    #[test]
    fn half_a_mode_is_not_a_mode() {
        use crate::Profile::{Balanced, Custom, GMode};
        for (profile, g_mode, expected) in [
            (Some(Balanced), Some(false), Some(Mode::Balanced)),
            (Some(GMode), Some(true), Some(Mode::GMode)),
            (Some(Balanced), Some(true), None),
            (Some(GMode), Some(false), None),
            (Some(Custom), Some(false), None),
            (None, Some(true), None),
        ] {
            let reading = Reading {
                profile,
                g_mode,
                ..Reading::default()
            };
            assert_eq!(Mode::shown_by(&reading), expected);
            // A boost only makes a difference in Balanced.
            let boosted = Reading {
                boost: Some([QUIET_BOOST; 2]),
                ..reading
            };
            let expected = match expected {
                Some(Mode::Balanced) => Some(Mode::Custom),
                other => other,
            };
            assert_eq!(Mode::shown_by(&boosted), expected);
        }
    }

    #[test]
    fn status_survives_the_trip_between_processes() {
        for available in [false, true] {
            for switching in [None].into_iter().chain(Mode::ALL.into_iter().map(Some)) {
                for problem in [None]
                    .into_iter()
                    .chain(SwitchError::ALL.into_iter().map(Some))
                {
                    let status = ModeStatus {
                        available,
                        switching,
                        problem,
                        rescued: !available,
                        restarted: available,
                        cooling: !available,
                        hibernating: problem.map(|_| 60),
                    };
                    assert_eq!(ModeStatus::from_code(status.to_code()), status);
                }
            }
        }
        assert_eq!(ModeStatus::from_code(0), ModeStatus::default());
        // Nonsense from another program does not break anything.
        assert_eq!(ModeStatus::from_code(0b1111_1110).problem, None);
    }
}
