//! Reports understood by the AW-ELC controller (USB 187C:0550).
//!
//! The controller also has commands that save animations, change the power lights, reset it or
//! erase its flash. They are left out on purpose: [`Command`] cannot express them.

use crate::{Color, ZONES, ZONE_ID_SETS};

pub const REPORT: usize = 33;
/// Actions that fit in one report.
pub const MAX_ACTIONS: usize = 3;
/// First byte of every report and of every reply.
pub const MARK: u8 = 0x03;

const ANIMATION: u8 = 0x21;
const SELECT: u8 = 0x23;
const ADD: u8 = 0x24;
/// Animation slot that lives only in memory. Any other would be saved.
const TEMPORARY: [u8; 2] = [0xFF, 0xFF];
const NEW: [u8; 2] = [0x00, 0x01];
const FINISH_AND_PLAY: [u8; 2] = [0x00, 0x03];
const LOOP: u8 = 1;
const TEMPO: [u8; 2] = [0x00, 0xFA];
const ACTION: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Still = 0,
    /// Fades to the next action's color.
    Morph = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action {
    pub mode: Mode,
    pub duration_ms: u16,
    pub color: Color,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Starts a temporary animation.
    Begin,
    /// The next actions are for these zones.
    Select(Vec<u8>),
    Add(Vec<Action>),
    /// Ends the temporary animation and shows it.
    Play,
}

impl Command {
    pub fn encode(&self) -> [u8; REPORT] {
        let mut bytes = vec![MARK];
        match self {
            Command::Begin => {
                bytes.push(ANIMATION);
                bytes.extend(NEW);
                bytes.extend(TEMPORARY);
            }
            Command::Play => {
                bytes.push(ANIMATION);
                bytes.extend(FINISH_AND_PLAY);
                bytes.extend(TEMPORARY);
            }
            Command::Select(zones) => {
                bytes.extend([SELECT, LOOP, 0, zones.len() as u8]);
                bytes.extend(zones);
            }
            Command::Add(actions) => {
                bytes.push(ADD);
                for a in actions {
                    bytes.push(a.mode as u8);
                    bytes.extend(a.duration_ms.to_be_bytes());
                    bytes.extend(TEMPO);
                    bytes.extend([a.color.r, a.color.g, a.color.b]);
                }
            }
        }
        let mut report = [0; REPORT];
        // An oversized command would be cut here and then refused by `decode`.
        for (to, from) in report.iter_mut().zip(bytes) {
            *to = from;
        }
        report
    }

    /// Reads a report back. `None` for anything that `encode` would not produce.
    pub fn decode(report: &[u8]) -> Option<Command> {
        let report: &[u8; REPORT] = report.try_into().ok()?;
        let command = match report[1] {
            ANIMATION if report[2..4] == NEW => Command::Begin,
            ANIMATION => Command::Play,
            SELECT => {
                let count = usize::from(report[4]);
                let zones = report.get(5..5 + count)?;
                let known = |id| ZONE_ID_SETS.as_flattened().contains(id);
                let repeated = (1..count).any(|i| zones[..i].contains(&zones[i]));
                if !(1..=ZONES).contains(&count) || repeated || !zones.iter().all(known) {
                    return None;
                }
                Command::Select(zones.to_vec())
            }
            ADD => {
                let mut actions = Vec::new();
                for a in report[2..2 + MAX_ACTIONS * ACTION].chunks(ACTION) {
                    let duration_ms = u16::from_be_bytes([a[1], a[2]]);
                    // No duration: an unused place at the end.
                    if duration_ms == 0 {
                        break;
                    }
                    actions.push(Action {
                        mode: match a[0] {
                            0 => Mode::Still,
                            2 => Mode::Morph,
                            _ => return None,
                        },
                        duration_ms,
                        color: Color::new(a[5], a[6], a[7]),
                    });
                }
                if actions.is_empty() {
                    return None;
                }
                Command::Add(actions)
            }
            _ => return None,
        };
        // Covers all that was not looked at above: mark, slot, subcommand, tempo and padding.
        (command.encode() == *report).then_some(command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn padded(start: &[u8]) -> [u8; REPORT] {
        let mut report = [0; REPORT];
        report[..start.len()].copy_from_slice(start);
        report
    }

    #[test]
    fn reports_have_the_documented_bytes() {
        let action = |mode, color| Action {
            mode,
            duration_ms: 2_000,
            color,
        };
        let add = Command::Add(vec![
            action(Mode::Still, Color::new(1, 2, 3)),
            action(Mode::Morph, Color::new(4, 5, 6)),
        ]);
        for (command, bytes) in [
            (Command::Begin, &[3, 0x21, 0, 1, 0xFF, 0xFF][..]),
            (Command::Select(vec![0, 2]), &[3, 0x23, 1, 0, 2, 0, 2]),
            (
                add,
                &[
                    3, 0x24, 0, 7, 0xD0, 0, 0xFA, 1, 2, 3, 2, 7, 0xD0, 0, 0xFA, 4, 5, 6,
                ],
            ),
            (Command::Play, &[3, 0x21, 0, 3, 0xFF, 0xFF]),
        ] {
            assert_eq!(command.encode(), padded(bytes));
            assert_eq!(Command::decode(&padded(bytes)), Some(command));
        }
    }

    #[test]
    fn commands_that_save_or_erase_are_unknown() {
        for command in 0..=u8::MAX {
            if ![ANIMATION, SELECT, ADD].contains(&command) {
                assert_eq!(
                    Command::decode(&padded(&[3, command, 0, 1, 0xFF, 0xFF])),
                    None
                );
            }
        }
        for sub in (0..=u8::MAX).filter(|s| ![1, 3].contains(s)) {
            assert_eq!(
                Command::decode(&padded(&[3, 0x21, 0, sub, 0xFF, 0xFF])),
                None
            );
        }
        for slot in 0..u16::MAX {
            let [a, b] = slot.to_be_bytes();
            for sub in [1, 3] {
                assert_eq!(Command::decode(&padded(&[3, 0x21, 0, sub, a, b])), None);
            }
        }
    }

    #[test]
    fn malformed_reports_are_refused() {
        for bad in [
            &[0, 0x21, 0, 1, 0xFF, 0xFF][..],
            &[3, 0x21, 0, 1, 0xFF, 0xFF, 1],
            &[3, 0x23, 1, 0, 0],
            &[3, 0x23, 1, 0, 1, 0x0C],
            &[3, 0x23, 1, 0, 2, 1, 1],
            &[3, 0x23, 1, 0, 0xFF],
            &[3, 0x24],
            &[3, 0x24, 1, 7, 0xD0, 0, 0xFA, 1, 2, 3],
        ] {
            assert_eq!(Command::decode(&padded(bad)), None, "{bad:?}");
        }
        assert_eq!(Command::decode(&[]), None);
        assert_eq!(Command::decode(&[3; REPORT + 1]), None);
        // Too many zones for the report are cut, never sent.
        assert_eq!(
            Command::decode(&Command::Select(vec![0; 40]).encode()),
            None
        );
    }
}
