//! Keyboard that exists only in memory.

use crate::protocol::Command;
use crate::{Color, LightError, Transport, ZONES, ZONE_ID_SETS};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[derive(Debug, Default)]
struct State {
    /// Colors that each zone goes through.
    playing: BTreeMap<u8, Vec<Color>>,
    /// Animation being received.
    draft: Option<BTreeMap<u8, Vec<Color>>>,
    selected: Vec<u8>,
    accepted: usize,
    failure: Option<LightError>,
}

/// Decodes the reports as the controller would and refuses anything it does not know.
///
/// Clones are the same keyboard: give one to [`crate::Lights::with`] and look at the other.
#[derive(Clone, Debug, Default)]
pub struct SimulatedKeyboard(Arc<Mutex<State>>);

impl SimulatedKeyboard {
    pub fn new() -> SimulatedKeyboard {
        SimulatedKeyboard::default()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Color of each zone, at the start of the animation.
    pub fn zones(&self) -> [Color; ZONES] {
        std::array::from_fn(|zone| self.steps(zone).first().copied().unwrap_or(Color::BLACK))
    }

    /// Every color that the zone goes through. Empty if it is off.
    pub fn steps(&self, zone: usize) -> Vec<Color> {
        ZONE_ID_SETS[0]
            .get(zone)
            .and_then(|id| self.state().playing.get(id).cloned())
            .unwrap_or_default()
    }

    /// Reports accepted so far.
    pub fn accepted(&self) -> usize {
        self.state().accepted
    }

    /// Makes every report fail, or work again.
    pub fn set_failure(&self, failure: Option<LightError>) {
        self.state().failure = failure;
    }
}

impl Transport for SimulatedKeyboard {
    fn send(&mut self, report: &[u8]) -> Result<(), LightError> {
        let mut guard = self.state();
        let state = &mut *guard;
        if let Some(e) = &state.failure {
            return Err(e.clone());
        }
        let command = Command::decode(report).ok_or(LightError::Refused)?;
        match (command, &mut state.draft) {
            (Command::Begin, draft) => {
                *draft = Some(BTreeMap::new());
                state.selected.clear();
            }
            (Command::Select(zones), Some(_)) => state.selected = zones,
            (Command::Add(actions), Some(draft)) if !state.selected.is_empty() => {
                for zone in &state.selected {
                    let steps = draft.entry(*zone).or_default();
                    steps.extend(actions.iter().map(|a| a.color));
                }
            }
            (Command::Play, Some(draft)) if !draft.is_empty() => {
                state.playing = std::mem::take(draft);
                state.draft = None;
            }
            _ => return Err(LightError::Refused),
        }
        state.accepted += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn out_of_order_commands_are_refused() {
        let mut keyboard = SimulatedKeyboard::new();
        let mut send = |c: Command| keyboard.send(&c.encode());
        assert_eq!(send(Command::Play), Err(LightError::Refused));
        assert_eq!(send(Command::Select(vec![0])), Err(LightError::Refused));
        assert_eq!(send(Command::Begin), Ok(()));
        assert_eq!(send(Command::Play), Err(LightError::Refused));
        assert_eq!(keyboard.send(&[0xFF; 33]), Err(LightError::Refused));
        assert_eq!(keyboard.accepted(), 1);
    }
}
