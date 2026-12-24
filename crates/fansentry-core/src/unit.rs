//! Temperature unit on screen. Readings, limits and the history are always in Celsius.

use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Celsius,
    Fahrenheit,
}

static FAHRENHEIT: AtomicBool = AtomicBool::new(false);

impl Unit {
    pub const ALL: [Unit; 2] = [Unit::Celsius, Unit::Fahrenheit];

    pub fn current() -> Unit {
        Unit::ALL[usize::from(FAHRENHEIT.load(Ordering::Relaxed))]
    }

    pub fn set(self) {
        FAHRENHEIT.store(self == Unit::Fahrenheit, Ordering::Relaxed);
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Unit::Celsius => "°C",
            Unit::Fahrenheit => "°F",
        }
    }

    pub fn from_symbol(symbol: &str) -> Option<Unit> {
        Unit::ALL.into_iter().find(|u| u.symbol() == symbol)
    }

    pub fn convert(self, celsius: u8) -> u16 {
        match self {
            Unit::Celsius => celsius.into(),
            Unit::Fahrenheit => (u16::from(celsius) * 9 + 2) / 5 + 32,
        }
    }
}

/// `91 °C` or `196 °F`, in the current unit.
pub fn temperature(celsius: u8) -> String {
    let unit = Unit::current();
    format!("{} {}", unit.convert(celsius), unit.symbol())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_and_rounds() {
        for (c, f) in [
            (0, 32),
            (40, 104),
            (70, 158),
            (91, 196),
            (100, 212),
            (115, 239),
        ] {
            assert_eq!(Unit::Fahrenheit.convert(c), f);
            assert_eq!(Unit::Celsius.convert(c), u16::from(c));
        }
        for c in 0..=u8::MAX {
            let exact = (f64::from(c) * 1.8 + 32.0).round() as u16;
            assert_eq!(Unit::Fahrenheit.convert(c), exact);
        }
        for u in Unit::ALL {
            assert_eq!(Unit::from_symbol(u.symbol()), Some(u));
        }
    }
}
