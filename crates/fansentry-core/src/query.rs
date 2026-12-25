use crate::mode::Command;
use crate::trf;
use std::fmt;

/// Closed list of every reading the program may ask of the laptop.
///
/// Whatever changes the hardware has no variant here, so it cannot be sent as a reading:
/// `Thermal_Control` and `GameShiftStatus` `0x01` only exist in [`Command`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Query {
    /// How many fans, sensors and profiles exist.
    Description,
    /// Code of the item at a given position of the list.
    Identifier,
    Temperature,
    Speed,
    MaxSpeed,
    CurrentProfile,
    Boost,
    GMode,
}

impl Query {
    pub const ALL: [Query; 8] = [
        Query::Description,
        Query::Identifier,
        Query::Temperature,
        Query::Speed,
        Query::MaxSpeed,
        Query::CurrentProfile,
        Query::Boost,
        Query::GMode,
    ];

    /// Method and operation sent to the firmware.
    pub const fn pair(self) -> (&'static str, u8) {
        match self {
            Query::Description => ("Thermal_Information", 0x02),
            Query::Identifier => ("Thermal_Information", 0x03),
            Query::Temperature => ("Thermal_Information", 0x04),
            Query::Speed => ("Thermal_Information", 0x05),
            Query::MaxSpeed => ("Thermal_Information", 0x09),
            Query::CurrentProfile => ("Thermal_Information", 0x0B),
            Query::Boost => ("Thermal_Information", 0x0C),
            Query::GMode => ("GameShiftStatus", 0x02),
        }
    }

    /// Turns a pair into a query. Any pair outside the list is refused.
    pub fn authorize(method: &str, operation: u8) -> Result<Query, ReadError> {
        Query::ALL
            .into_iter()
            .find(|c| c.pair() == (method, operation))
            .ok_or_else(|| ReadError::Refused(format!("{method} 0x{operation:02X}")))
    }

    /// The single number the firmware expects: operation in the first byte, argument in the second.
    pub const fn pack(self, argument: u8) -> u32 {
        self.pair().1 as u32 | (argument as u32) << 8
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// Windows requires administrator rights for this reading.
    NoPermission,
    /// The laptop does not have Dell's interface.
    NoInterface,
    /// Dell's interface did not reply in time.
    NoReply,
    /// The firmware replied with an error.
    Firmware,
    /// The number received makes no sense.
    ImpossibleValue(u32),
    /// The laptop did not report this sensor or fan.
    NotPresent,
    /// Request outside the read-only list.
    Refused(String),
    System(String),
}

impl ReadError {
    /// Errors that apply to every reading: there is no point in trying the next ones.
    pub fn is_fatal(&self) -> bool {
        matches!(
            self,
            ReadError::NoPermission | ReadError::NoInterface | ReadError::NoReply
        )
    }
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::NoPermission => f.write_str(&trf!(
                "Windows only allows this reading for administrators",
                "o Windows só libera esta leitura para administrador",
                "Windows solo permite esta lectura al administrador"
            )),
            ReadError::NoInterface => f.write_str(&trf!(
                "this computer does not have Dell's interface",
                "a interface da Dell não existe neste computador",
                "este equipo no tiene la interfaz de Dell"
            )),
            ReadError::NoReply => f.write_str(&trf!(
                "Dell's interface did not reply in time",
                "a interface da Dell não respondeu a tempo",
                "la interfaz de Dell no respondió a tiempo"
            )),
            ReadError::Firmware => f.write_str(&trf!(
                "the firmware replied with an error",
                "o firmware respondeu com erro",
                "el firmware respondió con un error"
            )),
            ReadError::ImpossibleValue(v) => f.write_str(&trf!(
                "impossible value received (0x{v:X})",
                "valor impossível recebido (0x{v:X})",
                "valor imposible recibido (0x{v:X})"
            )),
            ReadError::NotPresent => f.write_str(&trf!(
                "not found on this laptop",
                "não encontrado neste notebook",
                "no encontrado en este portátil"
            )),
            ReadError::Refused(o) => f.write_str(&trf!(
                "operation outside the read-only list: {o}",
                "operação fora da lista de leitura: {o}",
                "operación fuera de la lista de lectura: {o}"
            )),
            ReadError::System(m) => f.write_str(&trf!(
                "Windows error: {m}",
                "erro do Windows: {m}",
                "error de Windows: {m}"
            )),
        }
    }
}

impl std::error::Error for ReadError {}

/// Where the numbers come from: the real laptop or the simulator.
pub trait Source {
    /// Returns the raw number. `0xFFFFFFFF` must still be treated as an error.
    fn query(&mut self, query: Query, argument: u8) -> Result<u32, ReadError>;

    /// Changes the fans. A source that does not say how refuses everything.
    fn command(&mut self, command: Command) -> Result<u32, ReadError> {
        Err(ReadError::Refused(command.call().0.into()))
    }

    /// The laptop woke up: the next reading makes a new connection, without waiting for a pause.
    fn reconnect(&mut self) {}

    /// Model name reported by the BIOS, for example "Dell G15 5515".
    fn model(&self) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Walks through every possible operation of the known methods.
    #[test]
    fn accepts_only_the_eight_planned_pairs() {
        let mut accepted = Vec::new();
        for method in [
            "Thermal_Information",
            "GameShiftStatus",
            "Thermal_Control",
            "MemoryOCControl",
            "FWUpdateGPIOtoggle",
        ] {
            for op in 0..=u8::MAX {
                match Query::authorize(method, op) {
                    Ok(c) => {
                        assert_eq!(c.pair(), (method, op));
                        accepted.push((method, op));
                    }
                    Err(e) => assert!(matches!(e, ReadError::Refused(_))),
                }
            }
        }
        assert_eq!(
            accepted,
            [
                ("Thermal_Information", 0x02),
                ("Thermal_Information", 0x03),
                ("Thermal_Information", 0x04),
                ("Thermal_Information", 0x05),
                ("Thermal_Information", 0x09),
                ("Thermal_Information", 0x0B),
                ("Thermal_Information", 0x0C),
                ("GameShiftStatus", 0x02),
            ]
        );
    }

    #[test]
    fn refuses_whatever_controls_the_hardware() {
        assert!(Query::authorize("GameShiftStatus", 0x01).is_err());
        assert!(Query::authorize("Thermal_Control", 0x01).is_err());
        assert!(Query::authorize("Thermal_Control", 0x02).is_err());
    }

    /// The argument must not change the operation, whatever its value.
    #[test]
    fn argument_never_changes_the_operation() {
        for c in Query::ALL {
            for a in 0..=u8::MAX {
                let n = c.pack(a);
                assert_eq!(n & 0xFF, c.pair().1 as u32);
                assert_eq!(n >> 8, a as u32);
            }
        }
    }
}
