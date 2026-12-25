use crate::registry;
use crate::system::{self, Address};
use std::mem::transmute;
use std::sync::{Mutex, OnceLock, PoisonError};
use windows::core::{s, w, GUID, PCWSTR};
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

/// The three choices of Settings > System > Power > Power mode, in Windows 11.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerMode {
    Efficiency,
    Balanced,
    Performance,
}

impl PowerMode {
    pub const ALL: [PowerMode; 3] = [
        PowerMode::Efficiency,
        PowerMode::Balanced,
        PowerMode::Performance,
    ];

    /// Name used in the settings, not on the screen.
    pub fn name(self) -> &'static str {
        match self {
            PowerMode::Efficiency => "efficiency",
            PowerMode::Balanced => "balanced",
            PowerMode::Performance => "performance",
        }
    }

    pub fn from_name(name: &str) -> Option<PowerMode> {
        PowerMode::ALL.into_iter().find(|m| m.name() == name)
    }

    /// Identifiers documented by Microsoft (`GUID_POWER_MODE_*`).
    fn guid(self) -> GUID {
        match self {
            PowerMode::Efficiency => GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a),
            PowerMode::Balanced => GUID::from_u128(0),
            PowerMode::Performance => GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238),
        }
    }
}

/// Windows keeps one power mode for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerSource {
    PluggedIn,
    Battery,
}

impl PowerSource {
    const ALL: [PowerSource; 2] = [PowerSource::PluggedIn, PowerSource::Battery];

    fn name(self) -> &'static str {
        match self {
            PowerSource::PluggedIn => "plugged",
            PowerSource::Battery => "battery",
        }
    }
}

/// A power mode changed because of a game, and how to undo it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Restore {
    source: PowerSource,
    before: PowerMode,
    set: PowerMode,
}

impl Restore {
    /// `None` if there is nothing to change, and so nothing to undo.
    pub fn new(source: PowerSource, before: PowerMode, set: PowerMode) -> Option<Restore> {
        (before != set).then_some(Restore {
            source,
            before,
            set,
        })
    }

    /// The mode to go back to, given the one in use now for [`source`](Self::source). `None` if
    /// the person has changed it since then: their choice stays.
    pub fn target(&self, now: PowerMode) -> Option<PowerMode> {
        (now == self.set).then_some(self.before)
    }

    /// The laptop may have been unplugged during the game: only this source was changed.
    pub fn source(&self) -> PowerSource {
        self.source
    }

    pub fn to_text(&self) -> String {
        let (before, set) = (self.before.name(), self.set.name());
        format!("1 {} {before} {set}", self.source.name())
    }

    pub fn from_text(text: &str) -> Option<Restore> {
        let parts: Vec<&str> = text.split(' ').collect();
        let ["1", source, before, set] = parts[..] else {
            return None;
        };
        let source = PowerSource::ALL.into_iter().find(|s| s.name() == source)?;
        Restore::new(
            source,
            PowerMode::from_name(before)?,
            PowerMode::from_name(set)?,
        )
    }
}

/// The mode Settings shows now, for the current power source.
///
/// `None` when Windows does not offer the choice: before Windows 11, or with a power plan that
/// is not based on Balanced (High performance, for example), where the mode has no effect.
pub fn power_mode() -> Option<PowerMode> {
    let source = Windows.source()?;
    Windows.available().then(|| Windows.get(source))?
}

/// Changes only the mode of the current power source, never the power plan. Returns whether
/// Windows accepted; always `false` where [`power_mode`] is `None`.
pub fn set_power_mode(mode: PowerMode) -> bool {
    Windows.available() && Windows.source().is_some_and(|s| Windows.set(s, mode))
}

/// Changes the mode for a game, first saving in the registry how to undo it, so that not even a
/// crash leaves it changed forever. Returns whether the mode is now the one asked for.
pub fn enter_power(mode: PowerMode) -> bool {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    enter(&Windows, mode)
}

/// Undoes [`enter_power`], unless the person has changed the mode since. Call it when the game
/// ends, when FanSentry closes and when it opens: that is what recovers from a crash.
///
/// Returns `false` if it could not be undone yet. It stays saved: try again later.
pub fn leave_power() -> bool {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    leave(&Windows)
}

/// Windows closing calls [`leave_power`] from another thread. In the middle of an `enter_power` it
/// would erase the way back just before the mode changed.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// What the switching needs from Windows, so that it can be tested without changing this PC.
trait System {
    /// Does the power mode have any effect here?
    fn available(&self) -> bool;
    fn source(&self) -> Option<PowerSource>;
    fn get(&self, source: PowerSource) -> Option<PowerMode>;
    /// Did some other program choose a mode that is not one of the three?
    fn is_foreign(&self, source: PowerSource) -> bool;
    fn set(&self, source: PowerSource, mode: PowerMode) -> bool;
    fn pending(&self) -> Option<Restore>;
    /// Returns whether it was saved, or erased if `None`.
    fn save_pending(&self, pending: Option<Restore>) -> bool;
}

fn enter(system: &impl System, mode: PowerMode) -> bool {
    // An older change would be lost if the new one were saved over it.
    if !leave(system) || !system.available() {
        return false;
    }
    let Some(source) = system.source() else {
        return false;
    };
    let Some(before) = system.get(source) else {
        return false;
    };
    let Some(restore) = Restore::new(source, before, mode) else {
        return true;
    };
    if !system.save_pending(Some(restore)) {
        return false;
    }
    let accepted = system.set(source, mode);
    if !accepted {
        system.save_pending(None);
    }
    accepted
}

fn leave(system: &impl System) -> bool {
    let Some(restore) = system.pending() else {
        return true;
    };
    let Some(now) = system.get(restore.source()) else {
        // Changed by someone else since: not ours to undo.
        return system.is_foreign(restore.source()) && system.save_pending(None);
    };
    let undone = restore
        .target(now)
        .is_none_or(|before| system.set(restore.source(), before));
    undone && system.save_pending(None)
}

const PENDING: PCWSTR = w!("PowerModeBeforeGame");
const MAX_PENDING: usize = 64;

type GetMode = unsafe extern "system" fn(*mut GUID) -> u32;
type SetMode = unsafe extern "system" fn(*const GUID) -> u32;
type GetActiveScheme = unsafe extern "system" fn(*const (), *mut *mut GUID) -> u32;
type ReadValue =
    unsafe extern "system" fn(*const (), *const GUID, *const GUID, *const GUID, *mut u32) -> u32;

/// Functions of powrprof.dll. The modes are documented, but only exist in Windows 11.
struct Library {
    get_plugged: GetMode,
    get_battery: GetMode,
    set_plugged: SetMode,
    set_battery: SetMode,
    active_scheme: GetActiveScheme,
    read_value: ReadValue,
}

fn library() -> Option<&'static Library> {
    static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
    let load = || {
        let find = |name| system::function(w!("powrprof.dll"), name);
        // SAFETY: each type is the signature Microsoft documents for the function of that name.
        unsafe {
            Some(Library {
                get_plugged: transmute::<Address, GetMode>(find(s!(
                    "PowerGetUserConfiguredACPowerMode"
                ))?),
                get_battery: transmute::<Address, GetMode>(find(s!(
                    "PowerGetUserConfiguredDCPowerMode"
                ))?),
                set_plugged: transmute::<Address, SetMode>(find(s!(
                    "PowerSetUserConfiguredACPowerMode"
                ))?),
                set_battery: transmute::<Address, SetMode>(find(s!(
                    "PowerSetUserConfiguredDCPowerMode"
                ))?),
                active_scheme: transmute::<Address, GetActiveScheme>(find(s!(
                    "PowerGetActiveScheme"
                ))?),
                read_value: transmute::<Address, ReadValue>(find(s!("PowerReadACValueIndex"))?),
            })
        }
    };
    LIBRARY.get_or_init(load).as_ref()
}

/// The identifier Windows has now. `None` when it does not answer.
fn configured(source: PowerSource) -> Option<GUID> {
    let library = library()?;
    let get = match source {
        PowerSource::PluggedIn => library.get_plugged,
        PowerSource::Battery => library.get_battery,
    };
    let mut guid = GUID::from_u128(u128::MAX);
    // SAFETY: the function only fills the identifier.
    (unsafe { get(&mut guid) } == 0).then_some(guid)
}

struct Windows;

impl System for Windows {
    fn available(&self) -> bool {
        // Which of the three basic plans the active one derives from.
        const NO_SUBGROUP: GUID = GUID::from_u128(0xfea3413e_7e05_4911_9a71_700331f1c294);
        const PERSONALITY: GUID = GUID::from_u128(0x245d8541_3943_4422_b025_13a784f679b7);
        const BALANCED: u32 = 2;
        let Some(library) = library() else {
            return false;
        };
        let mut plan = std::ptr::null_mut();
        let mut personality = 0;
        // SAFETY: Windows allocates `plan`, which is only used if the call succeeded and is
        // released once. The other pointers are to values alive during the calls.
        let read = unsafe {
            (library.active_scheme)(std::ptr::null(), &mut plan) == 0 && !plan.is_null() && {
                let r = (library.read_value)(
                    std::ptr::null(),
                    plan,
                    &NO_SUBGROUP,
                    &PERSONALITY,
                    &mut personality,
                );
                LocalFree(Some(HLOCAL(plan.cast())));
                r == 0
            }
        };
        read && personality == BALANCED
    }

    fn source(&self) -> Option<PowerSource> {
        let mut status = SYSTEM_POWER_STATUS::default();
        // SAFETY: the function only fills the structure.
        unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
        match status.ACLineStatus {
            0 => Some(PowerSource::Battery),
            1 => Some(PowerSource::PluggedIn),
            _ => None,
        }
    }

    fn get(&self, source: PowerSource) -> Option<PowerMode> {
        let guid = configured(source)?;
        PowerMode::ALL.into_iter().find(|m| m.guid() == guid)
    }

    fn is_foreign(&self, source: PowerSource) -> bool {
        configured(source).is_some_and(|guid| PowerMode::ALL.iter().all(|m| m.guid() != guid))
    }

    fn set(&self, source: PowerSource, mode: PowerMode) -> bool {
        let Some(library) = library() else {
            return false;
        };
        let set = match source {
            PowerSource::PluggedIn => library.set_plugged,
            PowerSource::Battery => library.set_battery,
        };
        // SAFETY: the identifier is alive during the call, and the function only reads it.
        unsafe { set(&mode.guid()) == 0 }
    }

    fn pending(&self) -> Option<Restore> {
        Restore::from_text(&registry::read(registry::SETTINGS, PENDING, MAX_PENDING)?)
    }

    fn save_pending(&self, pending: Option<Restore>) -> bool {
        match pending {
            Some(p) => registry::write(registry::SETTINGS, PENDING, &p.to_text()),
            None => registry::delete(registry::SETTINGS, PENDING),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PowerMode::*;
    use super::PowerSource::*;
    use super::*;
    use std::cell::{Cell, RefCell};

    /// A pretend Windows. The registry is a text, as in the real one.
    struct Fake {
        available: Cell<bool>,
        source: Cell<PowerSource>,
        plugged: Cell<Option<PowerMode>>,
        battery: Cell<Option<PowerMode>>,
        accepts: Cell<bool>,
        saves: Cell<bool>,
        foreign: Cell<bool>,
        saved: RefCell<Option<String>>,
    }

    impl Fake {
        fn new() -> Fake {
            Fake {
                available: true.into(),
                source: PluggedIn.into(),
                plugged: Some(Balanced).into(),
                battery: Some(Efficiency).into(),
                accepts: true.into(),
                saves: true.into(),
                foreign: false.into(),
                saved: None.into(),
            }
        }

        fn modes(&self) -> (Option<PowerMode>, Option<PowerMode>) {
            (self.plugged.get(), self.battery.get())
        }

        fn clean(&self) -> bool {
            self.saved.borrow().is_none()
        }
    }

    impl System for Fake {
        fn available(&self) -> bool {
            self.available.get()
        }
        fn source(&self) -> Option<PowerSource> {
            Some(self.source.get())
        }
        fn get(&self, source: PowerSource) -> Option<PowerMode> {
            match source {
                PluggedIn => self.plugged.get(),
                Battery => self.battery.get(),
            }
        }
        fn is_foreign(&self, _: PowerSource) -> bool {
            self.foreign.get()
        }
        fn set(&self, source: PowerSource, mode: PowerMode) -> bool {
            // Nothing may change without the way back already saved.
            assert!(!self.clean());
            if self.accepts.get() {
                match source {
                    PluggedIn => self.plugged.set(Some(mode)),
                    Battery => self.battery.set(Some(mode)),
                }
            }
            self.accepts.get()
        }
        fn pending(&self) -> Option<Restore> {
            Restore::from_text(self.saved.borrow().as_ref()?)
        }
        fn save_pending(&self, pending: Option<Restore>) -> bool {
            if self.saves.get() {
                *self.saved.borrow_mut() = pending.map(|p| p.to_text());
            }
            self.saves.get()
        }
    }

    #[test]
    fn goes_back_to_how_it_was() {
        let f = Fake::new();
        assert!(enter(&f, Performance));
        assert_eq!(f.modes(), (Some(Performance), Some(Efficiency)));
        // Unplugged during the game: still undoes the source it changed.
        f.source.set(Battery);
        assert!(leave(&f));
        assert_eq!(f.modes(), (Some(Balanced), Some(Efficiency)));
        assert!(f.clean());
        assert!(leave(&f));
        assert_eq!(f.modes(), (Some(Balanced), Some(Efficiency)));
    }

    #[test]
    fn keeps_a_change_made_by_hand() {
        let f = Fake::new();
        assert!(enter(&f, Performance));
        f.plugged.set(Some(Efficiency));
        assert!(leave(&f));
        assert_eq!(f.plugged.get(), Some(Efficiency));
        assert!(f.clean());
    }

    #[test]
    fn nothing_to_undo_when_nothing_changed() {
        let f = Fake::new();
        assert!(enter(&f, Balanced));
        assert!(f.clean());
        f.available.set(false);
        assert!(!enter(&f, Performance));
        assert_eq!(f.plugged.get(), Some(Balanced));
        assert!(f.clean());
    }

    #[test]
    fn a_second_game_does_not_forget_the_original_mode() {
        let f = Fake::new();
        assert!(enter(&f, Performance));
        // As after a crash: nobody called `leave`.
        assert!(enter(&f, Efficiency));
        assert!(leave(&f));
        assert_eq!(f.plugged.get(), Some(Balanced));
    }

    #[test]
    fn does_not_change_what_it_could_not_undo() {
        let f = Fake::new();
        f.saves.set(false);
        assert!(!enter(&f, Performance));
        assert_eq!(f.plugged.get(), Some(Balanced));
        f.saves.set(true);
        f.accepts.set(false);
        assert!(!enter(&f, Performance));
        assert!(f.clean());
    }

    #[test]
    fn a_failure_to_undo_is_tried_again() {
        let f = Fake::new();
        assert!(enter(&f, Performance));
        f.accepts.set(false);
        assert!(!leave(&f));
        assert!(!enter(&f, Efficiency));
        f.accepts.set(true);
        f.plugged.set(None);
        assert!(!leave(&f));
        f.plugged.set(Some(Performance));
        // The plan may have changed meanwhile: the way back does not depend on it.
        f.available.set(false);
        assert!(leave(&f));
        assert_eq!(f.plugged.get(), Some(Balanced));
        assert!(f.clean());
    }

    #[test]
    fn a_mode_of_another_program_is_left_alone() {
        let f = Fake::new();
        assert!(enter(&f, Performance));
        f.plugged.set(None);
        f.foreign.set(true);
        assert!(leave(&f));
        assert!(f.clean() && f.plugged.get().is_none());
    }

    #[test]
    fn tampered_marker_is_ignored() {
        let real = Restore::new(Battery, Balanced, Performance).unwrap();
        assert_eq!(real.to_text(), "1 battery balanced performance");
        assert_eq!(Restore::from_text(&real.to_text()), Some(real));
        for bad in [
            "",
            "1",
            "2 battery balanced performance",
            "1 solar balanced performance",
            "1 battery balanced turbo",
            "1 battery balanced balanced",
            "1 battery balanced performance ",
            "1 battery balanced performance more",
            "1  battery balanced performance",
        ] {
            assert_eq!(Restore::from_text(bad), None, "{bad}");
        }
        let f = Fake::new();
        *f.saved.borrow_mut() = Some("garbage".into());
        assert!(leave(&f));
        assert_eq!(f.modes(), (Some(Balanced), Some(Efficiency)));
    }

    #[test]
    fn names_survive_saving() {
        for mode in PowerMode::ALL {
            assert_eq!(PowerMode::from_name(mode.name()), Some(mode));
        }
        assert_eq!(PowerMode::from_name("Balanced"), None);
    }

    #[test]
    fn reading_this_pc_does_not_fail() {
        // `None` is a valid answer: it depends on the Windows version and on the power plan.
        let mode = power_mode();
        println!("available: {}, mode: {mode:?}", Windows.available());
        for source in PowerSource::ALL {
            println!("{source:?}: {:?}", Windows.get(source));
        }
        assert!(mode.is_none() || Windows.available());
    }

    #[test]
    #[ignore = "changes the power mode of this PC, for an instant"]
    fn windows_accepts_the_change() {
        let before = power_mode().expect("needs Windows 11 and a plan based on Balanced");
        let accepted = PowerMode::ALL.map(|m| set_power_mode(m) && power_mode() == Some(m));
        assert!(set_power_mode(before));
        assert_eq!(accepted, [true; 3]);
    }
}
