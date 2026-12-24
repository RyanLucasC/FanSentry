//! Interface language. Every text sits next to its translation, so none can be forgotten.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    /// Brazilian Portuguese.
    Portuguese,
    Spanish,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

impl Language {
    pub const ALL: [Language; 3] = [Language::English, Language::Portuguese, Language::Spanish];

    pub fn current() -> Language {
        Language::ALL[usize::from(CURRENT.load(Ordering::Relaxed))]
    }

    pub fn set(self) {
        CURRENT.store(self as u8, Ordering::Relaxed);
    }

    pub fn code(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::Portuguese => "pt",
            Language::Spanish => "es",
        }
    }

    pub fn from_code(code: &str) -> Option<Language> {
        Language::ALL.into_iter().find(|l| l.code() == code)
    }
}

/// Picks the text in the current language.
pub fn tr(english: &'static str, portuguese: &'static str, spanish: &'static str) -> &'static str {
    match Language::current() {
        Language::English => english,
        Language::Portuguese => portuguese,
        Language::Spanish => spanish,
    }
}

/// `format!` with one template per language.
#[macro_export]
macro_rules! trf {
    ($english:literal, $portuguese:literal, $spanish:literal $(, $argument:expr)* $(,)?) => {
        match $crate::Language::current() {
            $crate::Language::English => format!($english $(, $argument)*),
            $crate::Language::Portuguese => format!($portuguese $(, $argument)*),
            $crate::Language::Spanish => format!($spanish $(, $argument)*),
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip() {
        for l in Language::ALL {
            assert_eq!(Language::from_code(l.code()), Some(l));
            l.set();
            assert_eq!(Language::current(), l);
        }
        assert_eq!(Language::from_code("fr"), None);
    }
}
