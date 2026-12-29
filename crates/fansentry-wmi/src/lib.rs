//! The only part of FanSentry that talks to the hardware, through Dell's Windows interface (WMI).
//!
//! It only accepts the core's closed lists: [`Query`], the readings, and [`Command`], the two
//! commands that change the mode.

use fansentry_core::mode::{Command, Levels};
use fansentry_core::{Language, Query, ReadError, Source, Theme, Unit, HEAT_LIMITS};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{w, Owned, BSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, E_ACCESSDENIED, HANDLE,
};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Security::TOKEN_QUERY;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::LibraryLoader::{
    SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Registry::{
    RegGetValueW, RegSetKeyValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_SZ,
    RRF_RT_REG_SZ,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenMutexW, OpenProcessToken, ProcessExtensionPointDisablePolicy,
    ProcessImageLoadPolicy, ProcessRedirectionTrustPolicy, SetProcessMitigationPolicy,
    SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_E_ACCESS_DENIED,
    WBEM_E_INVALID_CLASS, WBEM_E_INVALID_NAMESPACE, WBEM_E_NOT_FOUND, WBEM_E_NOT_SUPPORTED,
    WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY,
};
use windows::Win32::UI::Shell::GetUserProfileDirectoryW;

/// Longest wait to connect or for each reading.
const TIMEOUT: Duration = Duration::from_secs(5);
/// Pause before reconnecting. Doubles on each failure, because each attempt may leave a stuck thread.
const RECONNECT: Duration = Duration::from_secs(60);
/// Windows errors in a row that mean the connection was lost (WMI service restarted, for example).
const CONNECTION_LOST: u32 = 3;
const CLASS_NAME: &str = "AWCCWmiMethodFunction";

/// Everything that can be sent to the firmware.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    Read(Query, u8),
    Change(Command),
}

impl Call {
    /// Method and number.
    fn parts(self) -> (&'static str, u32) {
        match self {
            Call::Read(query, argument) => (query.pair().0, query.pack(argument)),
            Call::Change(command) => command.call(),
        }
    }
}

struct Request {
    call: Call,
    reply: Sender<Result<u32, ReadError>>,
}

/// Connection to the laptop. Calls run on another thread, so that a
/// stuck interface does not freeze the program.
pub struct Laptop {
    requests: Sender<Request>,
    /// Until when to hold back. The old thread may be stuck: send nothing else to it.
    paused_until: Option<Instant>,
    /// Times in a row without a reply.
    silences: u32,
    /// Windows errors in a row.
    errors: u32,
    /// A command that got no reply in time. It may still happen, so no other goes out before it ends.
    late: Option<Receiver<Result<u32, ReadError>>>,
}

/// `%LOCALAPPDATA%\\FanSentry\\history.csv`, without trusting that variable: any program of the
/// same user can change it, and FanSentry writes there as administrator.
pub fn history_path() -> Option<PathBuf> {
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: the token is closed at the end; `length` states the real size of `path`.
    unsafe {
        let mut token = Owned::new(HANDLE::default());
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut *token).ok()?;
        GetUserProfileDirectoryW(*token, Some(PWSTR(path.as_mut_ptr())), &mut length).ok()?;
    }
    let end = path.iter().position(|c| *c == 0)?;
    let profile = PathBuf::from(String::from_utf16(&path[..end]).ok()?);
    Some(profile.join(r"AppData\Local\FanSentry\history.csv"))
}

/// Next to the history: how hot the CPU gets for the same work, day by day.
pub fn health_path() -> Option<PathBuf> {
    Some(history_path()?.with_file_name("health.csv"))
}

/// Held by the tray that records the history, while it runs.
pub const TRAY_NAME: PCWSTR = w!("Local\\FanSentryTray");

/// Does another FanSentry hold this name? "Access denied" also means yes: it runs as administrator.
pub fn name_in_use(name: PCWSTR) -> bool {
    // SAFETY: plain query; the handle, if any, is closed right away.
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, name) {
            Ok(m) => {
                let _ = CloseHandle(m);
                true
            }
            Err(e) => e.code() != ERROR_FILE_NOT_FOUND.to_hresult(),
        }
    }
}

impl Laptop {
    pub fn connect() -> Result<Laptop, ReadError> {
        Ok(Laptop::with(start()?))
    }

    fn with(requests: Sender<Request>) -> Laptop {
        Laptop {
            requests,
            paused_until: None,
            silences: 0,
            errors: 0,
            late: None,
        }
    }

    fn pause(&mut self) {
        self.paused_until = Some(Instant::now() + RECONNECT * 2u32.pow(self.silences.min(5)));
        self.silences += 1;
    }

    fn send(&mut self, call: Call) -> Result<u32, ReadError> {
        let (reply, arrival) = mpsc::channel();
        let result = match self.requests.send(Request { call, reply }) {
            Ok(()) => wait_for(&arrival),
            Err(_) => Err(ReadError::NoReply),
        };
        match &result {
            Err(ReadError::NoReply) => {
                self.pause();
                if matches!(call, Call::Change(_)) {
                    self.late = Some(arrival);
                }
            }
            // Dell's interface may have been reloaded, and this connection still looks at the old one.
            Err(ReadError::System(_) | ReadError::NoInterface | ReadError::NoPermission) => {
                self.errors += 1;
                if self.errors >= CONNECTION_LOST {
                    self.paused_until = Some(Instant::now() + TIMEOUT);
                }
            }
            _ => (self.silences, self.errors) = (0, 0),
        }
        result
    }
}

fn start() -> Result<Sender<Request>, ReadError> {
    let (requests, queue) = mpsc::channel::<Request>();
    let (notify, ready) = mpsc::channel();
    thread::Builder::new()
        .name("wmi".into())
        .spawn(move || work(queue, notify))
        .map_err(|e| ReadError::System(e.to_string()))?;
    wait_for(&ready)?;
    Ok(requests)
}

impl Source for Laptop {
    fn model(&self) -> Option<String> {
        model()
    }

    fn query(&mut self, query: Query, argument: u8) -> Result<u32, ReadError> {
        if let Some(until) = self.paused_until {
            if Instant::now() < until {
                return Err(ReadError::NoReply);
            }
            match start() {
                Ok(p) => self.requests = p,
                Err(e) => {
                    self.pause();
                    return Err(e);
                }
            }
            self.paused_until = None;
            self.errors = 0;
        }
        self.send(Call::Read(query, argument))
    }

    /// Keeps `late`: a command from before the sleep may still happen.
    fn reconnect(&mut self) {
        (self.paused_until, self.silences) = (Some(Instant::now()), 0);
    }

    /// Never the first call of a connection: a command does not reconnect nor wait in line.
    fn command(&mut self, command: Command) -> Result<u32, ReadError> {
        if self.paused_until.is_some() {
            return Err(ReadError::NoReply);
        }
        if let Some(late) = &self.late {
            if late.try_recv() == Err(TryRecvError::Empty) {
                return Err(ReadError::NoReply);
            }
            self.late = None;
        }
        self.send(Call::Change(command))
    }
}

fn wait_for<T>(channel: &Receiver<Result<T, ReadError>>) -> Result<T, ReadError> {
    match channel.recv_timeout(TIMEOUT) {
        Ok(result) => result,
        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => Err(ReadError::NoReply),
    }
}

/// Shuts down the thread's COM last, after the objects are released.
struct Com;
impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: only exists after a successful CoInitializeEx on this same thread.
        unsafe { CoUninitialize() }
    }
}

fn work(queue: Receiver<Request>, notify: Sender<Result<(), ReadError>>) {
    // SAFETY: called on its own thread, with the matching CoUninitialize in `Com`.
    if let Err(e) = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok() {
        let _ = notify.send(Err(translate(e)));
        return;
    }
    let _com = Com;
    let connection = match Connection::open() {
        Ok(c) => c,
        Err(e) => {
            let _ = notify.send(Err(translate(e)));
            return;
        }
    };
    if notify.send(Ok(())).is_err() {
        return;
    }
    for p in queue {
        let r = connection.call(p.call).map_err(translate);
        let _ = p.reply.send(r);
    }
}

fn translate(e: windows::core::Error) -> ReadError {
    let code = e.code().0;
    if code == WBEM_E_ACCESS_DENIED.0 || code == E_ACCESSDENIED.0 {
        ReadError::NoPermission
    } else if [
        WBEM_E_INVALID_CLASS.0,
        WBEM_E_INVALID_NAMESPACE.0,
        WBEM_E_NOT_FOUND.0,
        WBEM_E_NOT_SUPPORTED.0,
    ]
    .contains(&code)
    {
        ReadError::NoInterface
    } else {
        ReadError::System(format!("{} (0x{code:08X})", e.message().trim()))
    }
}

struct Connection {
    service: IWbemServices,
    class: IWbemClassObject,
    instance: BSTR,
}

impl Connection {
    fn open() -> windows::core::Result<Connection> {
        // SAFETY: COM already started on this thread; every pointer refers to a live local variable.
        unsafe {
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
            let empty = BSTR::new();
            let service = locator.ConnectServer(
                &BSTR::from("ROOT\\WMI"),
                &empty,
                &empty,
                &empty,
                0,
                &empty,
                None,
            )?;
            CoSetProxyBlanket(
                &service,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )?;
            let mut class = None;
            service.GetObject(
                &BSTR::from(CLASS_NAME),
                Default::default(),
                None,
                Some(&mut class),
                None,
            )?;
            let not_found =
                || windows::core::Error::from_hresult(windows::core::HRESULT(WBEM_E_NOT_FOUND.0));
            let class = class.ok_or_else(not_found)?;

            let list = service.CreateInstanceEnum(
                &BSTR::from(CLASS_NAME),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )?;
            let (mut itens, mut returned) = ([None], 0);
            list.Next(TIMEOUT.as_millis() as i32, &mut itens, &mut returned)
                .ok()?;
            let item = itens[0].take().ok_or_else(not_found)?;
            let mut path = VARIANT::default();
            item.Get(w!("__PATH"), 0, &mut path, None, None)?;
            Ok(Connection {
                service,
                class,
                instance: BSTR::try_from(&path)?,
            })
        }
    }

    fn call(&self, call: Call) -> windows::core::Result<u32> {
        let (method, number) = call.parts();
        let method = BSTR::from(method);
        // SAFETY: COM active on this thread; objects and local pointers live until the end of the block.
        unsafe {
            let mut template = None;
            self.class.GetMethod(
                PCWSTR(method.as_ptr()),
                0,
                &mut template,
                std::ptr::null_mut(),
            )?;
            let missing =
                || windows::core::Error::from_hresult(windows::core::HRESULT(WBEM_E_NOT_FOUND.0));
            let input = template.ok_or_else(missing)?.SpawnInstance(0)?;
            let number = VARIANT::from(number as i32);
            input.Put(w!("arg2"), 0, &number, 0)?;
            let mut output = None;
            self.service.ExecMethod(
                &self.instance,
                &method,
                Default::default(),
                None,
                &input,
                Some(&mut output),
                None,
            )?;
            let mut result = VARIANT::default();
            output
                .ok_or_else(missing)?
                .Get(w!("argr"), 0, &mut result, None, None)?;
            // WMI returns uint32 as a signed integer: -1 is the firmware's 0xFFFFFFFF.
            Ok(i32::try_from(&result)? as u32)
        }
    }
}

/// Hardens the process before anything else. Call it on the first line of the program.
///
/// Refusals are ignored: older Windows versions do not know every protection.
pub fn harden_process() {
    const NO_REMOTE_AND_PREFER_SYSTEM32: u32 = 0b101;
    const ON: u32 = 1;
    // SAFETY: each policy receives a 32-bit number, with the stated size.
    unsafe {
        // Libraries only from System32: nobody can plant a fake one next to the program.
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
        for (policy, value) in [
            (ProcessImageLoadPolicy, NO_REMOTE_AND_PREFER_SYSTEM32),
            // Blocks legacy hooks that load other programs' code in here.
            (ProcessExtensionPointDisablePolicy, ON),
            // Does not follow junctions created by non-administrators (Windows 11).
            (ProcessRedirectionTrustPolicy, ON),
        ] {
            let _ = SetProcessMitigationPolicy(policy, (&raw const value).cast(), 4);
        }
    }
}

/// Model reported by the BIOS, for example "Dell G15 5515".
pub fn model() -> Option<String> {
    let name = read_text(
        HKEY_LOCAL_MACHINE,
        w!("HARDWARE\\DESCRIPTION\\System\\BIOS"),
        w!("SystemProductName"),
    )?;
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

fn read_text(root: HKEY, key: PCWSTR, name: PCWSTR) -> Option<String> {
    // The saved light themes are the longest.
    let mut text = [0u16; 1024];
    let mut bytes = size_of_val(&text) as u32;
    // SAFETY: `bytes` states the real size of `text`, and the function never writes past it.
    let r = unsafe {
        RegGetValueW(
            root,
            key,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    let value = String::from_utf16_lossy(text.split(|c| *c == 0).next()?);
    (r == ERROR_SUCCESS).then_some(value)
}

const SETTINGS: PCWSTR = w!("Software\\FanSentry");
const LANGUAGE: PCWSTR = w!("Language");
const UNIT: PCWSTR = w!("Temperature");
const THEME: PCWSTR = w!("Theme");
const HEAT: PCWSTR = w!("HighTemperature");
const TRAY_NUMBER: PCWSTR = w!("TrayTemperature");
const RESCUE: PCWSTR = w!("GModeIfStuck");
const RESTART: PCWSTR = w!("RestartStoppedFan");
const COOL: PCWSTR = w!("GModeAboveHeat");
const CUSTOM_LEVELS: PCWSTR = w!("CustomBoost");
const START_CUSTOM: PCWSTR = w!("StartInCustom");
const HIBERNATE: PCWSTR = w!("HibernateInEmergency");
const LIGHT: PCWSTR = w!("Light");
const LIGHT_CONTROL: PCWSTR = w!("LightControl");
const LIGHT_STATUS: PCWSTR = w!("LightStatus");
const LIGHT_BATTERY: PCWSTR = w!("LightOnBattery");
const LIGHT_THEMES: PCWSTR = w!("LightThemes");

/// Language chosen in the window or, if none was, the one Windows uses.
pub fn load_language() -> Language {
    // Primary part of the Windows language code.
    const PORTUGUESE: u16 = 0x16;
    const SPANISH: u16 = 0x0A;
    read_text(HKEY_CURRENT_USER, SETTINGS, LANGUAGE)
        .and_then(|code| Language::from_code(&code))
        .unwrap_or_else(|| {
            // SAFETY: plain system query.
            match unsafe { GetUserDefaultUILanguage() } & 0x3FF {
                PORTUGUESE => Language::Portuguese,
                SPANISH => Language::Spanish,
                _ => Language::English,
            }
        })
}

/// Remembers the choice for this user. Without it, the language only lasts until closing.
pub fn save_language(language: Language) {
    save_text(LANGUAGE, language.code());
}

/// Temperature unit chosen in the window. Celsius if none was.
pub fn load_unit() -> Unit {
    read_text(HKEY_CURRENT_USER, SETTINGS, UNIT)
        .and_then(|symbol| Unit::from_symbol(&symbol))
        .unwrap_or(Unit::Celsius)
}

pub fn save_unit(unit: Unit) {
    save_text(UNIT, unit.symbol());
}

/// Colors chosen in the window. Without a choice, follows Windows.
pub fn load_theme() -> Theme {
    read_text(HKEY_CURRENT_USER, SETTINGS, THEME)
        .and_then(|name| Theme::from_name(&name))
        .unwrap_or(Theme::Auto)
}

pub fn save_theme(theme: Theme) {
    save_text(THEME, theme.name());
}

/// Limit of the high temperature warning, in Celsius. Off unless it is one of those offered.
pub fn load_heat_limit() -> Option<u8> {
    let limit = read_text(HKEY_CURRENT_USER, SETTINGS, HEAT)?.parse().ok();
    HEAT_LIMITS.contains(&limit).then_some(limit)?
}

pub fn save_heat_limit(limit: Option<u8>) {
    save_text(HEAT, &limit.map_or("off".into(), |c| c.to_string()));
}

/// Does the tray icon show the CPU temperature?
pub fn load_tray_number() -> bool {
    read_text(HKEY_CURRENT_USER, SETTINGS, TRAY_NUMBER).as_deref() == Some("on")
}

pub fn save_tray_number(on: bool) {
    save_text(TRAY_NUMBER, if on { "on" } else { "off" });
}

/// Turn G-Mode on when a fan stays too slow for a hot CPU? On without a choice: on the G15 5515 a fan
/// can stop following the temperature, and Balanced comes back by itself.
pub fn load_rescue() -> bool {
    read_text(HKEY_CURRENT_USER, SETTINGS, RESCUE).as_deref() != Some("off")
}

pub fn save_rescue(on: bool) {
    save_text(RESCUE, if on { "on" } else { "off" });
}

/// Get a stopped CPU fan going again? On without a choice: a stopped fan with a hot CPU is never
/// normal, and both modes it uses belong to the firmware.
pub fn load_restart() -> bool {
    read_text(HKEY_CURRENT_USER, SETTINGS, RESTART).as_deref() != Some("off")
}

pub fn save_restart(on: bool) {
    save_text(RESTART, if on { "on" } else { "off" });
}

/// Turn G-Mode on while the CPU is too hot? On without a choice: it only makes noise, and Balanced
/// comes back by itself.
pub fn load_cool() -> bool {
    read_text(HKEY_CURRENT_USER, SETTINGS, COOL).as_deref() != Some("off")
}

pub fn save_cool(on: bool) {
    save_text(COOL, if on { "on" } else { "off" });
}

/// What Custom adds to each fan. The default unless both numbers are on offer: any program of the same
/// user can write there.
pub fn load_levels() -> Levels {
    read_text(HKEY_CURRENT_USER, SETTINGS, CUSTOM_LEVELS)
        .and_then(|text| Levels::from_text(&text))
        .unwrap_or_default()
}

pub fn save_levels(levels: Levels) {
    save_text(CUSTOM_LEVELS, &levels.to_text());
}

/// Go to Custom when the laptop is turned on? Off without a choice: until then the laptop starts in the
/// mode the firmware wants.
pub fn load_start_custom() -> bool {
    read_text(HKEY_CURRENT_USER, SETTINGS, START_CUSTOM).as_deref() == Some("on")
}

pub fn save_start_custom(on: bool) {
    save_text(START_CUSTOM, if on { "on" } else { "off" });
}

/// Hibernate when a fan stays stopped or the CPU gets close to 100 degrees? On without a choice: it
/// keeps what is open, and a minute goes by before it, with a button to cancel.
pub fn load_hibernate() -> bool {
    read_text(HKEY_CURRENT_USER, SETTINGS, HIBERNATE).as_deref() != Some("off")
}

pub fn save_hibernate(on: bool) {
    save_text(HIBERNATE, if on { "on" } else { "off" });
}

/// Colors and effect of the keyboard, as text. Whoever uses it must check it.
pub fn load_light() -> Option<String> {
    read_text(HKEY_CURRENT_USER, SETTINGS, LIGHT)
}

pub fn save_light(scene: &str) {
    save_text(LIGHT, scene);
}

/// Did the person let FanSentry control the keyboard light? Without a choice, it never touches it.
pub fn load_light_control() -> bool {
    read_text(HKEY_CURRENT_USER, SETTINGS, LIGHT_CONTROL).as_deref() == Some("on")
}

pub fn save_light_control(on: bool) {
    save_text(LIGHT_CONTROL, if on { "on" } else { "off" });
}

/// What the tray last said about the keyboard light, for the window to show.
pub fn load_light_status() -> String {
    read_text(HKEY_CURRENT_USER, SETTINGS, LIGHT_STATUS).unwrap_or_default()
}

pub fn save_light_status(status: &str) {
    save_text(LIGHT_STATUS, status);
}

/// What the light does on battery, as text. Whoever uses it must check it.
pub fn load_light_battery() -> String {
    read_text(HKEY_CURRENT_USER, SETTINGS, LIGHT_BATTERY).unwrap_or_default()
}

pub fn save_light_battery(choice: &str) {
    save_text(LIGHT_BATTERY, choice);
}

/// Lights saved with a name, as text. Whoever uses it must check it.
pub fn load_light_themes() -> String {
    read_text(HKEY_CURRENT_USER, SETTINGS, LIGHT_THEMES).unwrap_or_default()
}

pub fn save_light_themes(themes: &str) {
    save_text(LIGHT_THEMES, themes);
}

fn save_text(name: PCWSTR, value: &str) {
    let text: Vec<u16> = value.encode_utf16().chain([0]).collect();
    // SAFETY: the pointer and the size in bytes refer to `text`, alive during the call.
    let _ = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            SETTINGS,
            name,
            REG_SZ.0,
            Some(text.as_ptr().cast()),
            (text.len() * 2) as u32,
        )
    };
}

/// Local date and time, as `2026-12-24 07:30:00`.
pub fn local_timestamp() -> String {
    // SAFETY: the function only returns a filled structure.
    let t = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_matches_the_history_format() {
        assert_eq!(local_timestamp().len(), 19);
    }

    #[test]
    fn unresponsive_interface_becomes_an_error_and_backs_off() {
        // A thread that takes the request and never replies, like a stuck WMI that then went away.
        let (requests, queue) = mpsc::channel::<Request>();
        thread::spawn(move || drop(queue.recv()));
        let mut n = Laptop::with(requests);
        assert_eq!(n.query(Query::Temperature, 1), Err(ReadError::NoReply));
        let until = n.paused_until.expect("should schedule a pause");
        assert_eq!(n.query(Query::Temperature, 1), Err(ReadError::NoReply));
        assert_eq!(n.paused_until, Some(until), "should not try again yet");
    }

    #[test]
    fn a_command_goes_as_it_is_and_never_to_a_silent_interface() {
        let (requests, queue) = mpsc::channel::<Request>();
        let (seen, calls) = mpsc::channel();
        thread::spawn(move || {
            for p in queue {
                let _ = seen.send(p.call);
                let _ = p.reply.send(Ok(0));
            }
        });
        let mut n = Laptop::with(requests);
        assert_eq!(n.command(Command::ToggleGameShift), Ok(0));
        let call = calls.recv().unwrap();
        assert_eq!(call, Call::Change(Command::ToggleGameShift));
        assert_eq!(call.parts(), ("GameShiftStatus", 1));
        assert_eq!(Call::Read(Query::GMode, 0).parts(), ("GameShiftStatus", 2));
        n.pause();
        assert_eq!(n.command(Command::ToggleGameShift), Err(ReadError::NoReply));
        assert!(calls.try_recv().is_err(), "nothing may be sent");
    }

    #[test]
    fn history_goes_to_the_profile_of_the_user() {
        let expected =
            std::env::var("USERPROFILE").unwrap() + r"\AppData\Local\FanSentry\history.csv";
        assert_eq!(history_path(), Some(PathBuf::from(expected)));
    }

    /// A command without a reply may still happen: a second one could undo it.
    #[test]
    fn no_command_goes_out_while_a_late_one_may_still_happen() {
        let (requests, calls) = mpsc::channel::<Request>();
        let mut n = Laptop::with(requests);
        let (late, arrival) = mpsc::channel();
        n.late = Some(arrival);
        // Waking up makes a new connection, but does not forget the command.
        n.pause();
        n.reconnect();
        assert!(n.paused_until.is_some_and(|until| until <= Instant::now()));
        n.paused_until = None;
        assert_eq!(n.command(Command::ToggleGameShift), Err(ReadError::NoReply));
        assert!(calls.try_recv().is_err(), "nothing may be sent");
        late.send(Ok(0)).unwrap();
        thread::spawn(move || calls.recv().unwrap().reply.send(Ok(0)));
        assert_eq!(n.command(Command::ToggleGameShift), Ok(0));
    }

    #[test]
    fn lost_connection_triggers_a_reconnect() {
        let (requests, queue) = mpsc::channel::<Request>();
        thread::spawn(move || {
            for p in queue {
                // Also when Dell's interface was reloaded.
                let error = match p.call {
                    Call::Read(Query::Speed, _) => ReadError::NoInterface,
                    _ => ReadError::System("RPC".into()),
                };
                let _ = p.reply.send(Err(error));
            }
        });
        let mut n = Laptop::with(requests);
        for attempt in 1..=CONNECTION_LOST {
            let query = [Query::Temperature, Query::Speed][attempt as usize % 2];
            assert!(n.query(query, 1).is_err());
            assert_eq!(n.paused_until.is_some(), attempt == CONNECTION_LOST);
        }
    }
}
