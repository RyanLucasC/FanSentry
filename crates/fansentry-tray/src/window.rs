//! Talks to the Windows tray through a window that is never shown.

use crate::extras::{Extras, Signal};
use crate::health::HealthWatch;
use crate::{number::number_icon, text};
use fansentry_core::mode::{Mode, ModeStatus};
use fansentry_core::monitor::{Control, Snapshot, Watchdog};
use fansentry_core::{tr, trf, HeatWarning, Language, State, Unit};
use fansentry_ui::{icon::load_icon, uses_light_theme};
use fansentry_wmi::{history_path, load_heat_limit, load_language, load_tray_number, load_unit};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{w, Owned, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::System::Threading::{
    OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_WARNING,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::*;

/// With a stuck fan, repeats the alert: the first notification may go unnoticed.
const REPEAT: Duration = Duration::from_secs(300);
const TIMER_WATCHDOG: usize = 1;
const TIMER_OPEN: usize = 2;
const TIMER_CLOSE: usize = 3;
const MSG_ICON: u32 = WM_APP + 1;
pub const MSG_SNAPSHOT: u32 = WM_APP + 2;
const MSG_COMPACT: u32 = WM_APP + 3;
/// The window asks for a mode (its position in `Mode::ALL`) or for the state of the modes.
/// Windows does not deliver these from a program that is not administrator, as this one is.
const MSG_MODE: u32 = WM_APP + 4;
const MSG_MODE_STATUS: u32 = WM_APP + 5;
/// The window asks not to hibernate.
const MSG_STAY: u32 = WM_APP + 6;
/// The countdown ended and the laptop is still on. With 1, it is a simulation.
const MSG_STILL_ON: u32 = WM_APP + 7;
const MSG_HOTTER: u32 = WM_APP + 8;
const CLASS: PCWSTR = w!("FanSentryTray");
/// A simulation must never be mistaken for the tray that commands the laptop.
const CLASS_SIMULATED: PCWSTR = w!("FanSentryTraySimulated");
const CMD_OPEN: usize = 1;
const CMD_EXIT: usize = 2;
const CMD_STAY: usize = 3;
/// Followed by one for each mode.
const CMD_MODE: usize = 10;
const UNLOCKED: usize = 8; // WTS_SESSION_UNLOCK
/// While Windows shuts down, how long a change of mode may still take.
const LAST_CHANGE: Duration = Duration::from_secs(4);

/// In the window's process, the process of the tray that opened it.
static TRAY: AtomicU32 = AtomicU32::new(0);

const ICON_NORMAL: &[u8] = include_bytes!("../../../docs/brand/tray-normal.ico");
const ICON_LIGHT: &[u8] = include_bytes!("../../../docs/brand/tray-normal-light.ico");
const ICON_ALERT: &[u8] = include_bytes!("../../../docs/brand/tray-alert.ico");

/// What the icon shows, so it is only swapped when this changes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Alert,
    Logo { light: bool },
    Number { value: u16, light: bool, hot: bool },
}

struct Tray {
    window: HWND,
    /// Made-up data: every text must say so.
    simulated: bool,
    /// Without a language fixed on the command line, follows the choice made in the window.
    follow_language: bool,
    /// Main window, in another process so that closing it gives the memory back.
    opened: RefCell<Option<Child>>,
    /// The window was opened by a game, not by the person.
    for_game: Cell<bool>,
    /// Arguments the window receives.
    arguments: Vec<String>,
    /// This program, at its real path and locked against swapping.
    program: PathBuf,
    watchdog: RefCell<Watchdog>,
    notified_at: Cell<Instant>,
    snapshot: Arc<Mutex<Snapshot>>,
    controls: Sender<Control>,
    extras: Sender<Signal>,
    /// Message Explorer sends when it restarts and loses the icons.
    explorer_restarted: u32,
    icon: Cell<HICON>,
    look: Cell<Option<Look>>,
    heat: RefCell<HeatWarning>,
    began: Instant,
    tooltip: RefCell<String>,
    notified: Cell<State>,
    /// Last state of the modes already told to the person.
    told: Cell<ModeStatus>,
}

/// Creates the tray icon and serves Windows until the user exits. `on_ready` receives the window.
pub fn run(
    program: PathBuf,
    simulated: Option<String>,
    language: Option<Language>,
    snapshot: Arc<Mutex<Snapshot>>,
    controls: Sender<Control>,
    on_ready: impl FnOnce(isize),
) -> Result<()> {
    // SAFETY: everything happens on this thread. `tray` is only freed after the message loop ends,
    // when the window is already destroyed and no longer calls `handle`.
    unsafe {
        let module = GetModuleHandleW(None)?;
        let class = if simulated.is_some() {
            CLASS_SIMULATED
        } else {
            CLASS
        };
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(handle),
            hInstance: module.into(),
            lpszClassName: class,
            ..Default::default()
        });
        let window = CreateWindowExW(
            Default::default(),
            class,
            w!("FanSentry (tray)"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        )?;
        let id = window.0 as isize;
        let games = controls.clone();
        let extras = Extras::start(
            Arc::clone(&snapshot),
            simulated.is_some(),
            move |open| post(id, MSG_COMPACT, open.into()),
            move |mode| drop(games.send(Control::Game(mode))),
        );
        let health = simulated
            .is_none()
            .then(|| HealthWatch::start(Arc::clone(&snapshot), move || post(id, MSG_HOTTER, 0)));
        let tray = Box::new(Tray {
            window,
            simulated: simulated.is_some(),
            follow_language: language.is_none(),
            opened: RefCell::default(),
            for_game: Cell::default(),
            program,
            watchdog: RefCell::default(),
            notified_at: Cell::new(Instant::now()),
            arguments: ["--window", "--tray", &std::process::id().to_string()]
                .into_iter()
                .map(String::from)
                .chain(simulated.into_iter().flat_map(|c| ["--simulate".into(), c]))
                .chain(
                    language
                        .into_iter()
                        .flat_map(|l| ["--lang".into(), l.code().into()]),
                )
                .collect(),
            snapshot,
            controls,
            extras: extras.signals(),
            explorer_restarted: RegisterWindowMessageW(w!("TaskbarCreated")),
            icon: Cell::default(),
            look: Cell::default(),
            heat: RefCell::default(),
            began: Instant::now(),
            tooltip: RefCell::default(),
            notified: Cell::new(State::Normal),
            told: Cell::default(),
        });
        SetWindowLongPtrW(window, GWLP_USERDATA, &*tray as *const Tray as isize);
        // When elevated, Windows blocks this Explorer message unless it is allowed.
        let _ = ChangeWindowMessageFilterEx(window, tray.explorer_restarted, MSGFLT_ALLOW, None);
        // Without this, only the repeated alert on unlock is lost.
        let _ = WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
        tray.update(true);
        on_ready(id);
        SetTimer(Some(window), TIMER_WATCHDOG, 10_000, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = DestroyIcon(tray.icon.get());
        extras.finish();
        if let Some(health) = health {
            health.finish();
        }
    }
    Ok(())
}

/// Tells the window, from any thread, that there is a new snapshot.
pub fn notify_snapshot(window: isize) {
    post(window, MSG_SNAPSHOT, 0);
}

/// At the end of the countdown. Windows only answers after the laptop wakes up, so nobody waits.
pub fn hibernate(window: isize, simulated: bool) {
    thread::spawn(move || {
        if simulated || crate::hibernate::hibernate().is_err() {
            post(window, MSG_STILL_ON, simulated.into());
        }
    });
}

/// Is a change of mode under way?
pub fn is_switching(snapshot: &Mutex<Snapshot>) -> bool {
    let snapshot = snapshot.lock().unwrap_or_else(PoisonError::into_inner);
    snapshot.modes.switching.is_some()
}

/// In the window's process: talks to this tray only, and ends with it. After a crash, the tray
/// that opens again would not know about this window.
pub fn follow_tray(process: u32) {
    TRAY.store(process, Ordering::Relaxed);
    thread::spawn(move || {
        // SAFETY: the handle is closed at the end of the block.
        unsafe {
            let Ok(tray) = OpenProcess(PROCESS_SYNCHRONIZE, false, process) else {
                return;
            };
            let tray = Owned::new(tray);
            WaitForSingleObject(*tray, INFINITE);
        }
        // Each choice was already saved.
        std::process::exit(0);
    });
}

/// The window of the tray that opened this one. Any program can create one that looks like it.
fn find_tray() -> Option<HWND> {
    let process = TRAY.load(Ordering::Relaxed);
    let mut last = None;
    loop {
        let mut owner = 0;
        // SAFETY: plain queries; a window that is gone ends the search.
        unsafe {
            let window = FindWindowExW(None, last, CLASS, None).ok()?;
            GetWindowThreadProcessId(window, Some(&mut owner));
            if owner == process && process != 0 {
                return Some(window);
            }
            last = Some(window);
        }
    }
}

/// Asks the tray, from the window's process. `None` if it does not answer in time.
fn ask(tray: HWND, msg: u32, w: usize) -> Option<u32> {
    const LIMIT_MS: u32 = 200;
    let mut answer = 0usize;
    // SAFETY: message with a time limit; `answer` is alive during the call.
    let delivered = unsafe {
        SendMessageTimeoutW(
            tray,
            msg,
            WPARAM(w),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            LIMIT_MS,
            Some(&mut answer),
        )
    };
    (delivered.0 != 0).then_some(answer as u32)
}

/// Only the tray commands the laptop. Returns whether it took the request. A busy tray still
/// receives it after the time limit, so no answer is not a refusal.
pub fn request_mode(mode: Mode) -> bool {
    let position = Mode::ALL.iter().position(|m| *m == mode).unwrap_or(0);
    find_tray().is_some_and(|tray| ask(tray, MSG_MODE, position) != Some(0))
}

pub fn request_stay() {
    if let Some(tray) = find_tray() {
        ask(tray, MSG_STAY, 0);
    }
}

pub fn mode_status() -> Option<ModeStatus> {
    ask(find_tray()?, MSG_MODE_STATUS, 0).map(ModeStatus::from_code)
}

fn post(window: isize, msg: u32, w: usize) {
    // SAFETY: PostMessageW accepts calls from other threads; an invalid window only returns an error.
    let _ = unsafe { PostMessageW(Some(HWND(window as *mut _)), msg, WPARAM(w), LPARAM(0)) };
}

extern "system" fn handle(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: the pointer is null or refers to the live `Tray` in `run`, on the same thread.
    let tray = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Tray).as_ref() };
    if let Some(b) = tray {
        match msg {
            MSG_SNAPSHOT => {
                b.watchdog.borrow_mut().heard(Instant::now());
                b.update(false);
            }
            WM_TIMER if w.0 == TIMER_OPEN => {
                // SAFETY: timer created by this same window.
                let _ = unsafe { KillTimer(Some(window), TIMER_OPEN) };
                b.open();
            }
            WM_TIMER if w.0 == TIMER_CLOSE => {
                // SAFETY: timer created by this same window.
                let _ = unsafe { KillTimer(Some(window), TIMER_CLOSE) };
                b.game_window(false);
            }
            WM_TIMER => b.check_monitor(),
            MSG_MODE => {
                let taken = Mode::ALL.get(w.0).is_some_and(|mode| b.choose_mode(*mode));
                return LRESULT(taken.into());
            }
            MSG_MODE_STATUS => return LRESULT(b.snapshot().modes.to_code() as isize),
            MSG_STAY => {
                let _ = b.controls.send(Control::Stay);
            }
            MSG_STILL_ON => {
                let (title, message) = text::not_hibernated(w.0 != 0);
                b.notify(title, &message);
            }
            MSG_HOTTER => {
                let (title, message) = text::hotter();
                b.notify(title, &message);
            }
            MSG_COMPACT => {
                // SAFETY: timer of this same window; a missing one only returns an error.
                let _ = unsafe { KillTimer(Some(window), TIMER_CLOSE) };
                b.game_window(w.0 != 0);
            }
            // Windows is closing and will not wait for the usual way out.
            WM_ENDSESSION if w.0 != 0 && !b.simulated => {
                fansentry_games::leave_power();
                let began = Instant::now();
                while is_switching(&b.snapshot) && began.elapsed() < LAST_CHANGE {
                    thread::sleep(Duration::from_millis(20));
                }
            }
            MSG_ICON if l.0 as u32 == WM_RBUTTONUP => b.menu(),
            MSG_ICON if l.0 as u32 == WM_LBUTTONUP => b.open(),
            WM_POWERBROADCAST => {
                let control = match w.0 as u32 {
                    PBT_APMSUSPEND => Some(Control::Suspend),
                    PBT_APMRESUMEAUTOMATIC => Some(Control::Resume),
                    _ => None,
                };
                if matches!(control, Some(Control::Resume)) {
                    let _ = b.extras.send(Signal::Woke);
                }
                if let Some(o) = control {
                    let _ = b.controls.send(o);
                }
                return LRESULT(1);
            }
            // An alert given while the screen was locked may have gone unnoticed.
            // What the model never reports is said once.
            WM_WTSSESSION_CHANGE if w.0 == UNLOCKED && !b.snapshot().reading.cpu_not_reported() => {
                b.notified.set(State::Normal);
                b.update(false);
            }
            WM_SETTINGCHANGE => b.update(false),
            WM_CLOSE | WM_DESTROY => b.exit(msg == WM_CLOSE),
            m if m == b.explorer_restarted => b.update(true),
            // SAFETY: forwards the same arguments received from Windows.
            _ => return unsafe { DefWindowProcW(window, msg, w, l) },
        }
        return LRESULT(0);
    }
    // SAFETY: same as above.
    unsafe { DefWindowProcW(window, msg, w, l) }
}

impl Tray {
    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            ..Default::default()
        }
    }

    fn snapshot(&self) -> Snapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Hands the choice to the monitor, which is the only one that talks to the laptop.
    fn choose_mode(&self, mode: Mode) -> bool {
        let modes = self.snapshot().modes;
        modes.available
            && modes.switching.is_none()
            && self.controls.send(Control::Switch(mode)).is_ok()
    }

    fn tag(&self, text: String) -> String {
        if self.simulated {
            trf!(
                "[Simulation] {text}",
                "[Simulação] {text}",
                "[Simulación] {text}"
            )
        } else {
            text
        }
    }

    fn check_monitor(&self) {
        let alert = self.watchdog.borrow_mut().check(Instant::now());
        if let Some(r) = alert {
            *self.snapshot.lock().unwrap_or_else(PoisonError::into_inner) = r;
            self.update(false);
        }
    }

    fn update(&self, create: bool) {
        load_unit().set();
        if self.follow_language {
            load_language().set();
        }
        let r = self.snapshot();
        let mut d = self.data();
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        d.uCallbackMessage = MSG_ICON;

        let (cpu_c, light) = (
            r.reading.cpu_c,
            uses_light_theme(w!("SystemUsesLightTheme")),
        );
        let hot = self
            .heat
            .borrow_mut()
            .observe(self.began.elapsed(), cpu_c, load_heat_limit());
        let look = match cpu_c {
            _ if r.state.is_alert() || r.modes.hibernating.is_some() => Look::Alert,
            // Too hot: the number shows up in gold, and that is all. Nothing covers the screen.
            Some(c) if hot || load_tray_number() => Look::Number {
                value: Unit::current().convert(c),
                light,
                hot,
            },
            _ => Look::Logo { light },
        };
        let swap = self.look.get() != Some(look);
        if swap {
            let new = match look {
                Look::Alert => load_icon(ICON_ALERT, SM_CXSMICON),
                Look::Logo { light: true } => load_icon(ICON_LIGHT, SM_CXSMICON),
                Look::Logo { light: false } => load_icon(ICON_NORMAL, SM_CXSMICON),
                Look::Number { value, light, hot } => number_icon(value, light, hot),
            };
            if let Ok(new) = new {
                let old = self.icon.replace(new);
                self.look.set(Some(look));
                d.hIcon = new;
                self.send(create, &d);
                // SAFETY: the tray already uses its copy of the new icon.
                let _ = unsafe { DestroyIcon(old) };
            }
        }
        d.hIcon = self.icon.get();
        let tooltip = self.tag(text::tooltip(&r));
        if create || swap || *self.tooltip.borrow() != tooltip {
            copy_text(&tooltip, &mut d.szTip);
            self.tooltip.replace(tooltip);
            // After a creation with a new icon, this is only an update.
            self.send(create && !swap, &d);
        }

        let before = self.told.replace(r.modes);
        if let (None, Some(seconds)) = (before.hibernating, r.modes.hibernating) {
            let (title, message) = text::emergency(seconds);
            self.notify(title, &message);
            // Where the button to cancel is.
            self.open();
        } else if before != r.modes {
            let in_front = self.window_in_front();
            if let Some((title, message)) = text::mode_notice(&before, &r.modes, in_front) {
                self.notify(title, &message);
            }
        }

        let repeat = r.state.is_alert() && self.notified_at.get().elapsed() >= REPEAT;
        if r.state != self.notified.get() || repeat {
            // Suspected does not clear an alert already given, so the same notification is not repeated.
            if r.state != State::Suspected {
                self.notified.set(r.state);
            }
            if let Some((title, message)) = text::alert(&r) {
                self.notified_at.set(Instant::now());
                self.notify(title, &message);
            }
        }
    }

    fn notify(&self, title: &str, message: &str) {
        let mut d = self.data();
        d.uFlags = NIF_INFO;
        d.dwInfoFlags = NIIF_WARNING;
        copy_text(&self.tag(title.into()), &mut d.szInfoTitle);
        copy_text(message, &mut d.szInfo);
        self.send(false, &d);
    }

    fn send(&self, create: bool, d: &NOTIFYICONDATAW) {
        let action = if create { NIM_ADD } else { NIM_MODIFY };
        // SAFETY: `d` is filled in, with the right size in cbSize.
        let succeeded = unsafe { Shell_NotifyIconW(action, d) }.as_bool();
        if !succeeded && !create {
            // The tray did not exist yet (Windows starting, for example): create it now.
            // SAFETY: same as above.
            let _ = unsafe { Shell_NotifyIconW(NIM_ADD, d) };
        }
    }

    fn menu(&self) {
        // SAFETY: the menu is created, used and destroyed here; the strings live during the calls.
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            // Lines without a command only inform.
            let add = |command: usize, text: &str| {
                let flags = if command == 0 {
                    MF_STRING | MF_DISABLED
                } else {
                    MF_STRING
                };
                // `&` becomes an underline in menus; doubled, it shows normally.
                let _ = AppendMenuW(
                    menu,
                    flags,
                    command,
                    &HSTRING::from(text.replace('&', "&&")),
                );
            };
            if self.simulated {
                add(0, tr("Simulation", "Simulação", "Simulación"));
            }
            let r = self.snapshot();
            for line in text::menu_lines(&r) {
                add(0, &line);
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            if r.modes.available {
                for (i, mode) in Mode::ALL.into_iter().enumerate() {
                    let mut flags = MF_STRING;
                    if Mode::shown_by(&r.reading) == Some(mode) {
                        flags |= MF_CHECKED;
                    }
                    if r.modes.switching.is_some() {
                        flags |= MF_GRAYED;
                    }
                    let text = HSTRING::from(text::mode_item(mode, &r.modes));
                    let _ = AppendMenuW(menu, flags, CMD_MODE + i, &text);
                }
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            }
            if r.modes.hibernating.is_some() {
                add(
                    CMD_STAY,
                    tr("Do not hibernate", "Não hibernar", "No hibernar"),
                );
            }
            add(
                CMD_OPEN,
                tr("Open FanSentry", "Abrir FanSentry", "Abrir FanSentry"),
            );
            add(CMD_EXIT, tr("Exit", "Sair", "Salir"));
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            // Without bringing the window to the front, the menu does not close on an outside click.
            let _ = SetForegroundWindow(self.window);
            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                None,
                self.window,
                None,
            );
            let _ = DestroyMenu(menu);
            match choice.0 as usize {
                CMD_OPEN => self.open(),
                CMD_EXIT => self.exit(true),
                CMD_STAY => {
                    let _ = self.controls.send(Control::Stay);
                }
                command => {
                    let mode = command.checked_sub(CMD_MODE).and_then(|i| Mode::ALL.get(i));
                    // Choosing the mode already in use changes nothing.
                    if let Some(mode) = mode {
                        self.choose_mode(*mode);
                    }
                }
            }
        }
    }

    /// Opens the window or brings the one already open to the front.
    fn open(&self) {
        // Bringing another window to the front may deliver a second click right here.
        let Ok(mut opened) = self.opened.try_borrow_mut() else {
            return;
        };
        if let Some(Ok(None)) = opened.as_mut().map(Child::try_wait) {
            // SAFETY: query and focus; a missing window only returns an error.
            unsafe {
                if let Some(j) = opened.as_ref().and_then(|c| self.window_of(c)) {
                    let _ = ShowWindow(j, SW_RESTORE);
                    let _ = SetForegroundWindow(j);
                } else {
                    // Still opening or already closing: try again instead of losing the click.
                    SetTimer(Some(self.window), TIMER_OPEN, 700, None);
                }
            }
            return;
        }
        self.for_game.set(false);
        match Command::new(&self.program).args(&self.arguments).spawn() {
            Ok(child) => *opened = Some(child),
            Err(e) => {
                let mut d = self.data();
                d.uFlags = NIF_INFO;
                d.dwInfoFlags = NIIF_WARNING;
                copy_text(
                    tr(
                        "Could not open the window",
                        "Não consegui abrir a janela",
                        "No se pudo abrir la ventana",
                    ),
                    &mut d.szInfoTitle,
                );
                copy_text(&e.to_string(), &mut d.szInfo);
                self.send(false, &d);
            }
        }
    }

    /// Opens the compact window for a game, and closes it afterwards if it is still compact.
    fn game_window(&self, open: bool) {
        let Ok(mut opened) = self.opened.try_borrow_mut() else {
            return;
        };
        let alive = matches!(opened.as_mut().map(Child::try_wait), Some(Ok(None)));
        // With a stuck fan, the alert is what matters: a new small window would not show it yet.
        if open && !alive && !self.snapshot().state.is_alert() {
            let mut arguments = self.arguments.clone();
            arguments.insert(1, "--compact".into());
            *opened = Command::new(&self.program).args(arguments).spawn().ok();
            self.for_game.set(true);
        } else if !open && alive && self.for_game.get() {
            let window = opened.as_ref().and_then(|c| self.window_of(c));
            let Some(window) = window else {
                // Still opening: closes it as soon as it appears.
                // SAFETY: timer of this same window.
                unsafe { SetTimer(Some(self.window), TIMER_CLOSE, 700, None) };
                return;
            };
            self.for_game.set(false);
            // SAFETY: plain query; a missing window only returns zero.
            let style = unsafe { GetWindowLongW(window, GWL_EXSTYLE) } as u32;
            // The window only reads and saves each choice at once: ending it leaves nothing pending.
            if style & WS_EX_TOPMOST.0 != 0 {
                if let Some(mut child) = opened.take() {
                    let _ = child.kill();
                }
            }
        }
    }

    /// Is the person looking at the large window? The compact one has no room for messages.
    fn window_in_front(&self) -> bool {
        // While it is being used here, the window is on its way to the front.
        let Ok(opened) = self.opened.try_borrow() else {
            return true;
        };
        let window = opened.as_ref().and_then(|child| self.window_of(child));
        window.is_some_and(|window| {
            // SAFETY: plain queries; a window that is gone is not in front.
            let (front, style) = unsafe {
                (
                    GetForegroundWindow(),
                    GetWindowLongW(window, GWL_EXSTYLE) as u32,
                )
            };
            window == front && style & WS_EX_TOPMOST.0 == 0
        })
    }

    /// The visible window of the process this tray opened, and not another one with the same title.
    fn window_of(&self, child: &Child) -> Option<HWND> {
        let title = HSTRING::from(fansentry_ui::title(self.simulated));
        let mut last = None;
        loop {
            let mut owner = 0;
            // SAFETY: plain queries; a window that is gone ends the search.
            unsafe {
                let window = FindWindowExW(None, last, None, &title).ok()?;
                GetWindowThreadProcessId(window, Some(&mut owner));
                if owner == child.id() && IsWindowVisible(window).as_bool() {
                    return Some(window);
                }
                last = Some(window);
            }
        }
    }

    fn exit(&self, destroy: bool) {
        // SAFETY: removes the icon and destroys its own window, on the thread that created it.
        unsafe {
            if destroy {
                let _ = DestroyWindow(self.window);
                return;
            }
            // "Exit" closes everything. The window only reads, so ending it midway leaves nothing pending.
            if let Ok(mut opened) = self.opened.try_borrow_mut() {
                if let Some(mut child) = opened.take() {
                    let _ = child.kill();
                }
            }
            let _ = self.controls.send(Control::Stop);
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
            let _ = WTSUnRegisterSessionNotification(self.window);
            PostQuitMessage(0);
        }
    }
}

fn copy_text(text_: &str, target: &mut [u16]) {
    let truncated = text::truncate(text_, target.len() - 1);
    target.fill(0);
    for (d, c) in target.iter_mut().zip(truncated.encode_utf16()) {
        *d = c;
    }
}

pub fn open_history() {
    let Some(folder) = history_path().and_then(|c| Some(c.parent()?.to_path_buf())) else {
        return;
    };
    // Through Explorer, with a full path: opening the folder directly, as administrator, could
    // run a file of the same name left there. Explorer opens it as the regular user.
    let mut windows = [0u16; 260];
    // SAFETY: the function receives the real size of the target.
    let n = unsafe { GetSystemWindowsDirectoryW(Some(&mut windows)) } as usize;
    if let Some(root) = windows.get(..n).filter(|r| !r.is_empty()) {
        let explorer = PathBuf::from(String::from_utf16_lossy(root)).join("explorer.exe");
        let _ = Command::new(explorer).arg(folder).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icons_load() {
        for ico in [ICON_NORMAL, ICON_LIGHT, ICON_ALERT] {
            assert!(load_icon(ico, SM_CXSMICON).is_ok());
        }
    }
}
