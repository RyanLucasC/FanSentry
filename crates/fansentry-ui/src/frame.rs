//! What Slint does not offer about the window itself: theme of the title bar, the compact mode and
//! the maximized window.

use crate::ui::MainWindow;
use slint::platform::WindowEvent;
use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::window::WindowButtons;
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, LogicalSize, PhysicalPosition, Timer, Weak};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND, DWMWCP_ROUND, DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONULL,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, EnumThreadWindows, GetClassNameW, GetForegroundWindow, GetShellWindow,
    GetWindowRect, GetWindowThreadProcessId, IsIconic, SystemParametersInfoW, SC_MAXIMIZE,
    SC_RESTORE, SPI_GETWORKAREA, WM_GETMINMAXINFO, WM_SYSCOMMAND,
};

thread_local! {
    /// The window whose title bar is listened to.
    static LISTENED: RefCell<Option<Weak<MainWindow>>> = const { RefCell::new(None) };
    /// Maximized, or on the way in or out: the fixed size of the window does not count.
    static ANY_SIZE: Cell<bool> = const { Cell::new(false) };
}

/// Size of the compact window, as in `window.slint`.
const COMPACT: (f32, f32) = (312.0, 72.0);
/// The large one, as in `window.slint`, and the height of its title bar.
const LARGE: (f32, f32) = (800.0, 644.0);
const TITLE_BAR: f32 = 36.0;
const MARGIN: f32 = 16.0;

/// Title bar in the same theme as the window, and round corners even without a title bar, except
/// when maximized.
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
        if let Some(p) = corner() {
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
                small.get().filter(|p| on_screen(*p)).or_else(corner)
            } else {
                small.set(here);
                // Opened already small: there is no earlier place, and the corner has no room.
                large.get().filter(|p| on_screen(*p)).or_else(middle)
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

/// Maximized, with the title bar and the taskbar in sight. The window has a fixed layout, so it is the
/// scale that grows, and text stays sharp.
pub struct Maximized {
    on: Cell<bool>,
    /// Windows already tells this program about the maximize button.
    listening: Cell<bool>,
}

pub fn connect_full(window: &MainWindow) -> Rc<Maximized> {
    let state = Rc::new(Maximized {
        on: Cell::new(false),
        listening: Cell::new(false),
    });
    window.on_full_clicked({
        let (state, weak) = (Rc::clone(&state), window.as_weak());
        move || {
            if let Some(window) = weak.upgrade() {
                state.toggle(&window);
                // Once the new size has arrived, without waiting for the next look.
                let (state, weak) = (Rc::clone(&state), weak.clone());
                Timer::single_shot(Duration::from_millis(16), move || {
                    if let Some(window) = weak.upgrade() {
                        state.fit(&window);
                    }
                });
            }
        }
    });
    state
}

impl Maximized {
    fn toggle(&self, window: &MainWindow) {
        if self.on.get() {
            self.leave(window);
        } else {
            self.on.set(true);
            ANY_SIZE.set(true);
            window.window().with_winit_window(|w| w.set_maximized(true));
        }
    }

    fn leave(&self, window: &MainWindow) {
        self.on.set(false);
        window.set_full(false);
        // The scale Windows wants now: the screen may be another one since it began.
        if let Some(scale) = window.window().with_winit_window(|w| w.scale_factor()) {
            set_scale(window, scale as f32);
        }
        window
            .window()
            .with_winit_window(|w| w.set_maximized(false));
        ANY_SIZE.set(false);
    }

    /// Keeps the maximize button of the title bar working. The window has a fixed size, so Slint turns
    /// the button off. Called now and then, once the window exists.
    pub fn offer(&self, window: &MainWindow) {
        if window.get_compact() {
            return;
        }
        let maximized = window.window().with_winit_window(|w| {
            if w.enabled_buttons() != WindowButtons::all() {
                w.set_enabled_buttons(WindowButtons::all());
            }
            if !self.listening.get() {
                if let Ok(RawWindowHandle::Win32(handle)) = w.window_handle().map(|h| h.as_raw()) {
                    LISTENED.set(Some(window.as_weak()));
                    let handle = HWND(handle.hwnd.get() as *mut _);
                    // SAFETY: the window belongs to this thread, and the function never goes away.
                    let done = unsafe { SetWindowSubclass(handle, Some(title_bar), 1, 0) };
                    self.listening.set(done.as_bool());
                }
            }
            // By another way, such as Win + Up: again, now without the limits of the fixed size.
            let maximized = !self.on.get() && w.is_maximized();
            if maximized {
                w.set_maximized(false);
            }
            maximized
        });
        if maximized == Some(true) {
            self.toggle(window);
        }
    }

    /// Fills what Windows gave to the window. Called again now and then: the resolution may change.
    pub fn fit(&self, window: &MainWindow) {
        if !self.on.get() {
            return;
        }
        let state = window
            .window()
            .with_winit_window(|w| (w.is_minimized(), w.is_maximized(), w.inner_size()));
        let Some((minimized, maximized, size)) = state else {
            return;
        };
        if minimized == Some(true) || size.width == 0 || size.height == 0 {
            return;
        }
        if !maximized {
            // Restored by another way, such as Win + Down.
            self.leave(window);
            return;
        }
        // Slint hears of a new size a little later. With the old one, it would ask Windows to resize.
        let known = window.window().size();
        if (known.width, known.height) != (size.width, size.height) {
            return;
        }
        let (width, height) = (size.width as f32, size.height as f32);
        let scale = (width / LARGE.0).min(height / LARGE.1);
        let changed = window.window().scale_factor() != scale;
        set_scale(window, scale);
        window.set_full(true);
        if changed {
            // Slint still has the size measured with the old scale, too large for what it draws on.
            let size = LogicalSize::new(width / scale, height / scale);
            window
                .window()
                .dispatch_event(WindowEvent::Resized { size });
        }
    }
}

/// Maximize and restore buttons, or two clicks on the title bar: the contents change size too.
extern "system" fn title_bar(
    window: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_GETMINMAXINFO && ANY_SIZE.get() {
        // SAFETY: the same arguments received from Windows, without the limits Slint set.
        return unsafe { DefWindowProcW(window, msg, w, l) };
    }
    // The last four bits belong to Windows.
    let command = w.0 as u32 & 0xFFF0;
    // SAFETY: plain query. A minimized window comes back by itself, as it was.
    let minimized = || unsafe { IsIconic(window) }.as_bool();
    if msg == WM_SYSCOMMAND
        && (command == SC_MAXIMIZE || (command == SC_RESTORE && ANY_SIZE.get()))
        && !minimized()
    {
        let full = command == SC_MAXIMIZE;
        let target = LISTENED.with_borrow(Clone::clone);
        // Later, and not from inside a message of the same window.
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(window) = target.and_then(|weak| weak.upgrade()) {
                if !window.get_compact() && window.get_full() != full {
                    window.invoke_full_clicked();
                }
            }
        });
        return LRESULT(0);
    }
    // SAFETY: forwards the same arguments received from Windows.
    unsafe { DefSubclassProc(window, msg, w, l) }
}

fn set_scale(window: &MainWindow, scale_factor: f32) {
    if window.window().scale_factor() != scale_factor {
        let event = WindowEvent::ScaleFactorChanged { scale_factor };
        window.window().dispatch_event(event);
    }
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

/// Scale of the main screen, which may not be the one where the window is.
fn main_scale() -> f32 {
    let (mut x, mut y) = (0, 0);
    // SAFETY: plain queries; the main screen always holds the point (0, 0).
    let found = unsafe {
        let main = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        GetDpiForMonitor(main, MDT_EFFECTIVE_DPI, &mut x, &mut y)
    };
    if found.is_ok() {
        x as f32 / 96.0
    } else {
        1.0
    }
}

/// Middle of the main screen, for the large window.
fn middle() -> Option<PhysicalPosition> {
    let (area, scale) = (work_area()?, main_scale());
    let place =
        |from: i32, to: i32, size: f32| from + ((to - from - (size * scale) as i32) / 2).max(0);
    Some(PhysicalPosition::new(
        place(area.left, area.right, LARGE.0),
        place(area.top, area.bottom, LARGE.1 + TITLE_BAR),
    ))
}

/// Bottom right corner of the main screen, above the taskbar.
fn corner() -> Option<PhysicalPosition> {
    let (area, scale) = (work_area()?, main_scale());
    Some(PhysicalPosition::new(
        area.right - ((COMPACT.0 + MARGIN) * scale) as i32,
        area.bottom - ((COMPACT.1 + MARGIN) * scale) as i32,
    ))
}
