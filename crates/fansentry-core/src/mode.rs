//! Switching between Balanced and G-Mode. Every command is followed by a new reading: what the
//! firmware answers to the command itself is never taken as proof.

use crate::{tr, Query, ReadError, Reading, Source};
use std::fmt;
use std::time::Duration;

/// Code of the G-Mode profile. The firmware does not list it.
const G_MODE: u8 = 0xAB;
/// How many times the result is read, and the pause before each one.
const CHECKS: u32 = 6;
const PAUSE: Duration = Duration::from_millis(400);
/// G-Mode was measured at 5,000 RPM within 10 s, and Balanced at 3,400 at most.
pub const G_MODE_RPM: u16 = 4_000;

/// Modes the person can choose. Both belong to the firmware, which goes on driving the fans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Balanced,
    GMode,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Balanced, Mode::GMode];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Balanced => tr("Balanced", "Equilibrado", "Equilibrado"),
            Mode::GMode => "G-Mode",
        }
    }

    /// The mode a reading shows. Profile and Game Shift must agree: the G key may change only one
    /// of them, and then choosing a mode puts things right.
    pub fn shown_by(reading: &Reading) -> Option<Mode> {
        match (reading.profile?, reading.g_mode) {
            (crate::Profile::Balanced, Some(false) | None) => Some(Mode::Balanced),
            (crate::Profile::GMode, Some(true) | None) => Some(Mode::GMode),
            _ => None,
        }
    }
}

/// Closed list of everything that changes the fans. There is no command to write a fan speed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Activates a profile of the firmware. Only this module can build one.
    Activate(Profile),
    /// Flips Game Shift: it does not turn it on. Only sent right after reading the current state.
    ToggleGameShift,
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
                "O modo não mudou: feche antes o Alienware Command Center.",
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
    /// FanSentry itself sent Balanced again, because the CPU fan had stopped.
    pub restarted: bool,
    /// FanSentry itself turned G-Mode on to cool a hot CPU, and will go back to Balanced.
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
/// `pause` waits, and answers whether commands may still be sent: the laptop may be going to sleep.
pub fn switch(
    source: &mut dyn Source,
    balanced: Balanced,
    mode: Mode,
    pause: &mut dyn FnMut(Duration) -> bool,
) -> Result<(), SwitchError> {
    let mut sent = false;
    let result = go(source, balanced, mode, false, pause, &mut sent);
    match (mode, result) {
        // An interface that does not reply is left alone, and so is a mode nobody touched.
        (Mode::GMode, Err(e)) if sent && e != SwitchError::NoReply => {
            let _ = go(source, balanced, Mode::Balanced, false, pause, &mut sent);
            Err(e)
        }
        (_, result) => result,
    }
}

/// Sends Balanced again to a laptop that is already in it, for a fan that stopped turning.
/// The confirmation only says the mode is right. Whether the fan turns is for the next readings.
pub fn refresh(
    source: &mut dyn Source,
    balanced: Balanced,
    pause: &mut dyn FnMut(Duration) -> bool,
) -> Result<(), SwitchError> {
    go(source, balanced, Mode::Balanced, true, pause, &mut false)
}

fn go(
    source: &mut dyn Source,
    Balanced(balanced): Balanced,
    mode: Mode,
    again: bool,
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
        Mode::Balanced => (balanced, 0),
        Mode::GMode => (G_MODE, 1),
    };
    // The G key also flips Game Shift, so the state is read again right before the command.
    if read(source, Query::GMode)? != shift {
        send(source, Command::ToggleGameShift, pause)?;
        confirm(source, Query::GMode, shift, pause)?;
    }
    if again || read(source, Query::CurrentProfile)? & 0xFF != u32::from(code) {
        send(source, Command::Activate(Profile(code)), pause)?;
    }
    confirm(source, Query::CurrentProfile, code.into(), pause)?;
    // The profile may have changed Game Shift too.
    confirm(source, Query::GMode, shift, pause)
}

fn read(source: &mut dyn Source, query: Query) -> Result<u32, SwitchError> {
    match (query, source.query(query, 0)?) {
        // Without knowing the current state, toggling could do the opposite.
        (Query::GMode, 2..) | (_, 0x200..) => Err(SwitchError::Refused),
        (_, value) => Ok(value),
    }
}

fn confirm(
    source: &mut dyn Source,
    query: Query,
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
    fn commands_are_only_the_two_planned_ones() {
        assert_eq!(
            Command::ToggleGameShift.call(),
            ("GameShiftStatus", 0x0000_0001)
        );
        assert_eq!(
            Command::Activate(Profile(G_MODE)).call(),
            ("Thermal_Control", 0x0000_AB01)
        );
        // Custom (0x00) stops the firmware from driving the fans: it can never be chosen here.
        for code in 0..=0xFFF {
            assert_eq!(
                Balanced::from_code(code).is_some(),
                code == 0x97 || code == 0xA0
            );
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
        }
    }

    #[test]
    fn status_survives_the_trip_between_processes() {
        for available in [false, true] {
            for switching in [None, Some(Mode::Balanced), Some(Mode::GMode)] {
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
