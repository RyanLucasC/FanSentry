//! What Slint does not offer about the window itself: theme of the title bar, the compact mode and
//! full screen.

use crate::ui::MainWindow;
use slint::platform::WindowEvent;
use slint::{ComponentHandle, PhysicalPosition};
use std::cell::Cell;
use std::rc::Rc;
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND, DWMWCP_ROUND, DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTONULL,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumThreadWindows, GetClassNameW, GetForegroundWindow, GetShellWindow, GetWindowRect,
    GetWindowThreadProcessId, SystemParametersInfoW, SPI_GETWORKAREA,
};

/// Size of the compact window, as in `window.slint`.
const COMPACT: (f32, f32) = (312.0, 72.0);
/// The large one, as in `window.slint`, and the height of its title bar.
const LARGE: (f32, f32) = (800.0, 644.0);
const TITLE_BAR: f32 = 36.0;
const MARGIN: f32 = 16.0;

/// Title bar in the same theme as the window, and round corners even without a title bar, except
/// in full screen.
pub fn style(dark: bool, full: bool) {
    type Style = (BOOL, DWM_WINDOW_CORNER_PREFERENCE);
    extern "system" fn each(window: HWND, style: LPARAM) -> BOOL {
        // SAFETY: `style` points to a local variable of the caller, alive during the call.
        let (dark, corners) = unsafe { *(style.0 as *const Style) };
        // SAFETY: each pointer comes with the size of its variable. Old versions of Windows refuse
        // the attribute, and then the window only looks different.
        unsafe {
            let _ = DwmSetWindowAttribute(
                window,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark).cast(),
                size_of_val(&dark) as u32,
            );
            let _ = DwmSetWindowAttribute(
                window,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corners).cast(),
                size_of_val(&corners) as u32,
            );
        }
        BOOL(1)
    }
    let corners = if full {
        DWMWCP_DONOTROUND
    } else {
        DWMWCP_ROUND
    };
    let style: Style = (BOOL::from(dark), corners);
    let style = LPARAM(&raw const style as isize);
    // SAFETY: the callback only uses this thread's windows, and `style`, during the call.
    let _ = unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), style) };
}

/// One of the two Windows theme choices, `AppsUseLightTheme` or `SystemUsesLightTheme`. Dark if
/// it does not say.
pub fn uses_light_theme(choice: PCWSTR) -> bool {
    let (mut value, mut bytes) = (0u32, 4u32);
    // SAFETY: `bytes` states the real size of `value`.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            choice,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut bytes),
        )
    };
    r == ERROR_SUCCESS && value != 0
}

/// Moves the window when it shrinks, grows or is dragged. Each size remembers its place.
/// With `compact`, the window opens for the first time already small.
pub fn connect_compact(window: &MainWindow, compact: bool) {
    if compact {
        // SAFETY: plain query. The window does not know its own scale before it exists.
        let scale = unsafe { GetDpiForSystem() } as f32 / 96.0;
        if let Some(p) = corner(scale) {
            window.window().set_position(p);
        }
    }
    let large = Cell::new(None);
    let small = Cell::new(None);
    // The first "became compact" of a window that opens so is not a change of place.
    let opening = Cell::new(compact);
    window.on_compact_changed({
        let weak = window.as_weak();
        move |compact| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if opening.take() && compact {
                return;
            }
            // Minimized, Windows keeps the window far outside every screen.
            let here = Some(window.window().position()).filter(|p| on_screen(*p));
            let next = if compact {
                large.set(here);
                small
                    .get()
                    .filter(|p| on_screen(*p))
                    .or_else(|| corner(window.window().scale_factor()))
            } else {
                small.set(here);
                // Opened already small: there is no earlier place, and the corner has no room.
                large
                    .get()
                    .filter(|p| on_screen(*p))
                    .or_else(|| middle(window.window().scale_factor()))
            };
            if let Some(p) = next {
                window.window().set_position(p);
            }
        }
    });
    window.on_compact_dragged({
        let weak = window.as_weak();
        move |x, y| {
            if let Some(window) = weak.upgrade() {
                let (here, scale) = (window.window().position(), window.window().scale_factor());
                window.window().set_position(PhysicalPosition::new(
                    here.x + (x * scale).round() as i32,
                    here.y + (y * scale).round() as i32,
                ));
            }
        }
    });
}

/// Full screen. The window has a fixed layout, so it is the scale that grows, and text stays sharp.
pub struct FullScreen {
    /// Scale to go back to. `None` out of full screen.
    normal: Cell<Option<f32>>,
}

pub fn connect_full(window: &MainWindow) -> Rc<FullScreen> {
    let state = Rc::new(FullScreen {
        normal: Cell::new(None),
    });
    window.on_full_clicked({
        let (state, weak) = (Rc::clone(&state), window.as_weak());
        move || {
            if let Some(window) = weak.upgrade() {
                state.toggle(&window);
            }
        }
    });
    state
}

impl FullScreen {
    fn toggle(&self, window: &MainWindow) {
        if let Some(scale) = self.normal.take() {
            window.set_full(false);
            set_scale(window, scale);
            window.window().set_fullscreen(false);
        } else {
            self.normal.set(Some(window.window().scale_factor()));
            window.window().set_fullscreen(true);
            self.fit(window);
        }
    }

    /// Fills the screen where the window is. Called again now and then: the resolution may change.
    pub fn fit(&self, window: &MainWindow) {
        if self.normal.get().is_none() {
            return;
        }
        let Some((width, height)) = screen(window) else {
            return;
        };
        let scale = (width / LARGE.0).min(height / LARGE.1);
        set_scale(window, scale);
        window.set_screen_width(width / scale);
        window.set_screen_height(height / scale);
        window.set_full(true);
    }
}

fn set_scale(window: &MainWindow, scale_factor: f32) {
    if window.window().scale_factor() != scale_factor {
        let event = WindowEvent::ScaleFactorChanged { scale_factor };
        window.window().dispatch_event(event);
    }
}

/// Size, in pixels, of the screen where the window is.
fn screen(window: &MainWindow) -> Option<(f32, f32)> {
    let mut screen = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: plain queries; the pointer refers to a live local variable.
    let known = unsafe {
        let monitor = MonitorFromPoint(center(window), MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut screen).as_bool()
    };
    let area = screen.rcMonitor;
    known.then_some((
        (area.right - area.left) as f32,
        (area.bottom - area.top) as f32,
    ))
}

fn center(window: &MainWindow) -> POINT {
    let (p, size) = (window.window().position(), window.window().size());
    POINT {
        x: p.x + size.width as i32 / 2,
        y: p.y + size.height as i32 / 2,
    }
}

/// Is another program covering the whole screen where this window is, such as a game?
pub fn covered(window: &MainWindow) -> bool {
    let (mut process, mut area) = (0, RECT::default());
    let mut screen = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: plain queries; each pointer refers to a live local variable.
    unsafe {
        let front = GetForegroundWindow();
        GetWindowThreadProcessId(front, Some(&mut process));
        let ours = MonitorFromPoint(center(window), MONITOR_DEFAULTTONULL);
        if front.is_invalid() || process == GetCurrentProcessId() || ours.is_invalid() {
            return false;
        }
        // The desktop is as large as the screen and covers nothing.
        let mut class = [0u16; 16];
        let length = GetClassNameW(front, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..length]);
        if front == GetShellWindow() || class == "WorkerW" || class == "Progman" {
            return false;
        }
        MonitorFromWindow(front, MONITOR_DEFAULTTONULL) == ours
            && GetWindowRect(front, &mut area).is_ok()
            && GetMonitorInfoW(ours, &mut screen).as_bool()
            && area.left <= screen.rcMonitor.left
            && area.top <= screen.rcMonitor.top
            && area.right >= screen.rcMonitor.right
            && area.bottom >= screen.rcMonitor.bottom
    }
}

/// Is the title bar of a window at this place within reach? Its monitor may have been unplugged.
fn on_screen(p: PhysicalPosition) -> bool {
    let inside = POINT {
        x: p.x + 40,
        y: p.y + 20,
    };
    // SAFETY: plain query.
    !unsafe { MonitorFromPoint(inside, MONITOR_DEFAULTTONULL) }.is_invalid()
}

fn work_area() -> Option<RECT> {
    let mut area = RECT::default();
    // SAFETY: this query writes a RECT to the pointer, which is valid during the call.
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&raw mut area).cast()),
            Default::default(),
        )
    }
    .ok()?;
    Some(area)
}

/// Middle of the main screen, for the large window.
fn middle(scale: f32) -> Option<PhysicalPosition> {
    let area = work_area()?;
    let place =
        |from: i32, to: i32, size: f32| from + ((to - from - (size * scale) as i32) / 2).max(0);
    Some(PhysicalPosition::new(
        place(area.left, area.right, LARGE.0),
        place(area.top, area.bottom, LARGE.1 + TITLE_BAR),
    ))
}

/// Bottom right corner of the main screen, above the taskbar.
fn corner(scale: f32) -> Option<PhysicalPosition> {
    let area = work_area()?;
    Some(PhysicalPosition::new(
        area.right - ((COMPACT.0 + MARGIN) * scale) as i32,
        area.bottom - ((COMPACT.1 + MARGIN) * scale) as i32,
    ))
}
