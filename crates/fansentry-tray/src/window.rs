//! Talks to the Windows tray through a window that is never shown.

use crate::{extras::Extras, number::number_icon, text};
use fansentry_core::monitor::{Control, Snapshot, Watchdog};
use fansentry_core::{tr, trf, HeatWarning, History, Language, State, Unit};
use fansentry_ui::icon::load_icon;
use fansentry_wmi::{load_heat_limit, load_language, load_tray_number, load_unit};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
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
const CMD_HISTORY: usize = 1;
const CMD_EXIT: usize = 2;
const CMD_OPEN: usize = 3;
const UNLOCKED: usize = 8; // WTS_SESSION_UNLOCK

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
    /// Message Explorer sends when it restarts and loses the icons.
    explorer_restarted: u32,
    icon: Cell<HICON>,
    look: Cell<Option<Look>>,
    heat: RefCell<HeatWarning>,
    began: Instant,
    tooltip: RefCell<String>,
    notified: Cell<State>,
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
        let class = w!("FanSentryTray");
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
        let tray = Box::new(Tray {
            window,
            simulated: simulated.is_some(),
            follow_language: language.is_none(),
            opened: RefCell::default(),
            for_game: Cell::default(),
            program,
            watchdog: RefCell::default(),
            notified_at: Cell::new(Instant::now()),
            arguments: ["--window".to_string()]
                .into_iter()
                .chain(simulated.into_iter().flat_map(|c| ["--simulate".into(), c]))
                .chain(
                    language
                        .into_iter()
                        .flat_map(|l| ["--lang".into(), l.code().into()]),
                )
                .collect(),
            snapshot,
            controls,
            explorer_restarted: RegisterWindowMessageW(w!("TaskbarCreated")),
            icon: Cell::default(),
            look: Cell::default(),
            heat: RefCell::default(),
            began: Instant::now(),
            tooltip: RefCell::default(),
            notified: Cell::new(State::Normal),
        });
        SetWindowLongPtrW(window, GWLP_USERDATA, &*tray as *const Tray as isize);
        // When elevated, Windows blocks this Explorer message unless it is allowed.
        let _ = ChangeWindowMessageFilterEx(window, tray.explorer_restarted, MSGFLT_ALLOW, None);
        // Without this, only the repeated alert on unlock is lost.
        let _ = WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
        tray.update(true);
        let id = window.0 as isize;
        let extras = Extras::start(Arc::clone(&tray.snapshot), tray.simulated, move |open| {
            post(id, MSG_COMPACT, open.into())
        });
        on_ready(id);
        SetTimer(Some(window), TIMER_WATCHDOG, 10_000, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = DestroyIcon(tray.icon.get());
        extras.finish();
    }
    Ok(())
}

/// Tells the window, from any thread, that there is a new snapshot.
pub fn notify_snapshot(window: isize) {
    post(window, MSG_SNAPSHOT, 0);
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
            MSG_COMPACT => {
                // SAFETY: timer of this same window; a missing one only returns an error.
                let _ = unsafe { KillTimer(Some(window), TIMER_CLOSE) };
                b.game_window(w.0 != 0);
            }
            // Windows is closing and will not wait for the usual way out.
            WM_ENDSESSION if w.0 != 0 && !b.simulated => {
                fansentry_games::leave_power();
            }
            MSG_ICON if l.0 as u32 == WM_RBUTTONUP => b.menu(),
            MSG_ICON if l.0 as u32 == WM_LBUTTONUP => b.open(),
            WM_POWERBROADCAST => {
                let control = match w.0 as u32 {
                    PBT_APMSUSPEND => Some(Control::Suspend),
                    PBT_APMRESUMEAUTOMATIC => Some(Control::Resume),
                    _ => None,
                };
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

        let (cpu_c, light) = (r.reading.cpu_c, light_taskbar());
        let hot = self
            .heat
            .borrow_mut()
            .observe(self.began.elapsed(), cpu_c, load_heat_limit());
        let look = match cpu_c {
            _ if r.state == State::Stuck => Look::Alert,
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

        let repeat = r.state == State::Stuck && self.notified_at.get().elapsed() >= REPEAT;
        if r.state != self.notified.get() || repeat {
            // Suspected does not clear an alert already given, so the same notification is not repeated.
            if r.state != State::Suspected {
                self.notified.set(r.state);
            }
            if let Some((title, message)) = text::alert(&r) {
                let mut d = self.data();
                d.uFlags = NIF_INFO;
                d.dwInfoFlags = NIIF_WARNING;
                self.notified_at.set(Instant::now());
                copy_text(&self.tag(title.into()), &mut d.szInfoTitle);
                copy_text(&message, &mut d.szInfo);
                self.send(false, &d);
            }
        }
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
            if self.simulated {
                let _ = AppendMenuW(
                    menu,
                    MF_STRING | MF_DISABLED,
                    0,
                    &HSTRING::from(tr("Simulation", "Simulação", "Simulación")),
                );
            }
            for line in text::menu_lines(&self.snapshot()) {
                // `&` becomes an underline in menus; doubled, it shows normally.
                let t = HSTRING::from(line.replace('&', "&&"));
                let _ = AppendMenuW(menu, MF_STRING | MF_DISABLED, 0, &t);
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_OPEN,
                &HSTRING::from(tr("Open FanSentry", "Abrir FanSentry", "Abrir FanSentry")),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_HISTORY,
                &HSTRING::from(tr(
                    "Open history folder",
                    "Abrir pasta do histórico",
                    "Abrir carpeta del historial",
                )),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_EXIT,
                &HSTRING::from(tr("Exit", "Sair", "Salir")),
            );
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
                CMD_HISTORY => open_history(),
                CMD_EXIT => self.exit(true),
                _ => {}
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
        if open && !alive && self.snapshot().state != State::Stuck {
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
    let Some(folder) = History::default_path().and_then(|c| Some(c.parent()?.to_path_buf())) else {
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

/// True when the taskbar uses the light theme.
fn light_taskbar() -> bool {
    let (mut value, mut bytes) = (0u32, 4u32);
    // SAFETY: `bytes` states the real size of `value`.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut bytes),
        )
    };
    r == ERROR_SUCCESS && value == 1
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
