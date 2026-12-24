use crate::rules::{clean_name, key, normalize};
use crate::system::{self, Address};
use std::collections::HashSet;
use std::ffi::c_void;
use std::mem::transmute;
use std::sync::OnceLock;
use windows::core::{s, w, Owned, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW,
};

/// A program with a window open now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningApp {
    pub name: String,
    pub program: String,
}

/// Full path of the program whose window is in front. `None` if there is none (locked screen, for
/// example) or if Windows does not say.
pub fn foreground_program() -> Option<String> {
    // SAFETY: plain system query. The window may close at any time: the next calls just fail.
    program_of(process_of(unsafe { GetForegroundWindow() })?)
}

/// Is any process of this program open? It goes through the process list, so call it only while
/// the game is not the one in front.
pub fn is_running(program: &str) -> bool {
    let Some(wanted) = key(program) else {
        return false;
    };
    let file = wanted.rsplit('\\').next().unwrap_or_default();
    // The names come from a list made by Windows. Only a process with the right name is asked for
    // its path, and if it refuses it counts as the game: the 15 s out of the front still apply.
    processes().into_iter().any(|(id, name)| {
        name.to_lowercase() == file
            && program_of(id).is_none_or(|path| key(&path).as_ref() == Some(&wanted))
    })
}

/// Programs with a visible window, by name, for the person to choose a game. Without FanSentry
/// and without those that come with Windows.
pub fn running_apps() -> Vec<RunningApp> {
    let windows_folder = windows_folder();
    let mut processes = HashSet::new();
    let mut programs = HashSet::new();
    let mut apps: Vec<RunningApp> = windows()
        .into_iter()
        .filter(|w| is_app_window(*w))
        .filter_map(process_of)
        .filter(|id| *id != std::process::id() && processes.insert(*id))
        .filter_map(|id| normalize(&program_of(id)?))
        .filter(|p| is_choosable(p, windows_folder.as_deref()) && programs.insert(p.to_lowercase()))
        .filter_map(|program| {
            let name = file_description(&program).or_else(|| file_stem(&program))?;
            Some(RunningApp { name, program })
        })
        .collect();
    apps.sort_by_cached_key(|a| (a.name.to_lowercase(), a.program.to_lowercase()));
    apps
}

fn process_of(window: HWND) -> Option<u32> {
    let mut id = 0;
    // SAFETY: `id` is alive during the call. An invalid window only makes it fail.
    unsafe { GetWindowThreadProcessId(window, Some(&mut id)) };
    (id != 0).then_some(id)
}

fn program_of(process: u32) -> Option<String> {
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: the access right only allows asking for basic information, `length` states the real
    // size of `path`, and the handle is closed when `process` goes out of scope.
    unsafe {
        let process =
            Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?);
        QueryFullProcessImageNameW(
            *process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        )
        .ok()?;
    }
    String::from_utf16(path.get(..length as usize)?).ok()
}

/// Is any part of Alienware Command Center running? If Windows does not say, assumes it is.
pub fn command_center_running() -> bool {
    let list = processes();
    list.is_empty() || list.iter().any(|(_, name)| is_command_center(name))
}

/// `AWCC.exe`, `AWCCService.exe` and the others: all of them start the same way.
fn is_command_center(file: &str) -> bool {
    file.get(..4)
        .is_some_and(|s| s.eq_ignore_ascii_case("awcc"))
}

/// Number and file name of every process.
fn processes() -> Vec<(u32, String)> {
    let mut list = vec![];
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: `entry` states its own size, and the handle is closed at the end of the block.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return list;
        };
        let snapshot = Owned::new(snapshot);
        let mut next = Process32FirstW(*snapshot, &mut entry);
        while next.is_ok() {
            let name = entry.szExeFile.split(|c| *c == 0).next();
            let name = String::from_utf16_lossy(name.unwrap_or_default());
            list.push((entry.th32ProcessID, name));
            next = Process32NextW(*snapshot, &mut entry);
        }
    }
    list
}

fn windows() -> Vec<HWND> {
    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the address of the vector below, used by nobody else until
        // `EnumWindows` returns.
        unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
        true.into()
    }
    let mut list: Vec<HWND> = vec![];
    // SAFETY: `collect` only runs during this call, with `list` alive.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut list as isize)) };
    list
}

/// Would this window appear in the taskbar?
fn is_app_window(window: HWND) -> bool {
    // SAFETY: queries that send nothing to the other program and fail if the window has closed.
    unsafe {
        IsWindowVisible(window).as_bool()
            && GetWindow(window, GW_OWNER).is_err()
            && GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0
            && GetWindowTextLengthW(window) > 0
            && !is_cloaked(window)
    }
}

/// Store apps in the background keep a "visible" window that Windows hides in another way.
fn is_cloaked(window: HWND) -> bool {
    type GetAttribute = unsafe extern "system" fn(HWND, u32, *mut c_void, u32) -> i32;
    const DWMWA_CLOAKED: u32 = 14;
    static GET: OnceLock<Option<GetAttribute>> = OnceLock::new();
    let get = GET.get_or_init(|| {
        let f = system::function(w!("dwmapi.dll"), s!("DwmGetWindowAttribute"))?;
        // SAFETY: this is the documented signature of the function.
        Some(unsafe { transmute::<Address, GetAttribute>(f) })
    });
    let mut cloaked = 0u32;
    // SAFETY: this attribute is a 32-bit number, the stated size.
    let r = get.map(|get| unsafe { get(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4) });
    r == Some(0) && cloaked != 0
}

/// `C:\windows\`, in lower case.
fn windows_folder() -> Option<String> {
    let mut path = [0u16; 260];
    // SAFETY: the function receives the real size of `path`.
    let length = unsafe { GetSystemWindowsDirectoryW(Some(&mut path)) } as usize;
    let path = String::from_utf16(path.get(..length)?).ok()?;
    (!path.is_empty()).then(|| format!("{}\\", path.to_lowercase().trim_end_matches('\\')))
}

fn is_choosable(program: &str, windows_folder: Option<&str>) -> bool {
    let program = program.to_lowercase();
    let file = program.rsplit('\\').next().unwrap_or_default();
    !file.starts_with("fansentry") && !windows_folder.is_some_and(|w| program.starts_with(w))
}

fn file_stem(program: &str) -> Option<String> {
    let file = program.rsplit('\\').next()?;
    let name = clean_name(&file[..file.len().checked_sub(4)?]);
    (!name.is_empty()).then_some(name)
}

/// The name the maker gave the program, from the file's version information.
fn file_description(program: &str) -> Option<String> {
    type GetSize = unsafe extern "system" fn(PCWSTR, *mut u32) -> u32;
    type GetInfo = unsafe extern "system" fn(PCWSTR, u32, u32, *mut c_void) -> i32;
    type Query =
        unsafe extern "system" fn(*const c_void, PCWSTR, *mut *mut c_void, *mut u32) -> i32;
    static LIBRARY: OnceLock<Option<(GetSize, GetInfo, Query)>> = OnceLock::new();
    /// Real ones take a few KB.
    const MAX_BYTES: u32 = 1 << 20;

    let (get_size, get_info, query) = (*LIBRARY.get_or_init(|| {
        let find = |name| system::function(w!("version.dll"), name);
        // SAFETY: these are the documented signatures of the three functions.
        unsafe {
            Some((
                transmute::<Address, GetSize>(find(s!("GetFileVersionInfoSizeW"))?),
                transmute::<Address, GetInfo>(find(s!("GetFileVersionInfoW"))?),
                transmute::<Address, Query>(find(s!("VerQueryValueW"))?),
            ))
        }
    }))?;

    let path = HSTRING::from(program);
    // SAFETY: the path ends in zero.
    let bytes = unsafe { get_size(PCWSTR(path.as_ptr()), std::ptr::null_mut()) };
    if bytes == 0 || bytes > MAX_BYTES {
        return None;
    }
    let mut info = vec![0u16; (bytes as usize).div_ceil(2)];
    // SAFETY: `info` has at least the stated size.
    if unsafe { get_info(PCWSTR(path.as_ptr()), 0, bytes, info.as_mut_ptr().cast()) } == 0 {
        return None;
    }
    // The file belongs to another program: the answer is only accepted if it is inside `info`.
    let read = |name: &str, unit_bytes: usize| -> Option<&[u16]> {
        let name = HSTRING::from(name);
        let (mut value, mut length) = (std::ptr::null_mut(), 0);
        // SAFETY: `info` was filled by `get_info`, and the other pointers are alive.
        let found = unsafe {
            query(
                info.as_ptr().cast(),
                PCWSTR(name.as_ptr()),
                &mut value,
                &mut length,
            )
        };
        let start = (value as usize).checked_sub(info.as_ptr() as usize)?;
        let units = (length as usize).checked_mul(unit_bytes)? / 2;
        (found != 0 && start % 2 == 0)
            .then(|| info.get(start / 2..(start / 2).checked_add(units)?))?
    };
    // The length is in bytes here, and in characters in the texts.
    let language = read(r"\VarFileInfo\Translation", 1)
        .and_then(|t| Some((*t.first()?, *t.get(1)?)))
        .unwrap_or((0x0409, 0x04B0));
    ["FileDescription", "ProductName"].iter().find_map(|field| {
        let (language, page) = language;
        let text = read(
            &format!(r"\StringFileInfo\{language:04x}{page:04x}\{field}"),
            2,
        )?;
        let text = String::from_utf16_lossy(text.split(|c| *c == 0).next()?);
        let name = clean_name(&text);
        (!name.is_empty()).then_some(name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn this_program() -> String {
        std::env::current_exe().unwrap().display().to_string()
    }

    #[test]
    fn finds_this_process() {
        let path = program_of(std::process::id()).unwrap();
        assert_eq!(key(&path), key(&this_program()));
        assert!(is_running(&this_program()));
        assert!(!is_running(r"C:\FanSentry\does-not-exist.exe"));
        // Same file name in another folder is another program.
        let file = path.rsplit('\\').next().unwrap();
        assert!(!is_running(&format!(r"C:\elsewhere\{file}")));
        assert!(!is_running("not a path"));
    }

    #[test]
    fn lists_without_repeating_or_failing() {
        let apps = running_apps();
        // Only the count: which programs are open is nobody's business.
        println!("{} programs", apps.len());
        let unique: HashSet<_> = apps.iter().map(|a| key(&a.program).unwrap()).collect();
        assert_eq!(unique.len(), apps.len());
        assert!(apps.iter().all(|a| !a.name.is_empty()));
        let names: Vec<_> = apps.iter().map(|a| a.name.to_lowercase()).collect();
        assert!(names.is_sorted());
    }

    #[test]
    fn hides_windows_and_fansentry() {
        let folder = windows_folder();
        assert!(folder.as_ref().unwrap().ends_with('\\'));
        let ok = |p| is_choosable(p, Some(r"c:\windows\"));
        assert!(!ok(r"C:\Windows\explorer.exe"));
        assert!(!ok(r"C:\WINDOWS\System32\ApplicationFrameHost.exe"));
        assert!(!ok(r"D:\Tools\FanSentry.exe"));
        assert!(ok(r"C:\Windows Games\a.exe"));
    }

    #[test]
    fn names_come_from_the_file() {
        let explorer = format!("{}explorer.exe", windows_folder().unwrap());
        assert!(file_description(&explorer).is_some());
        assert_eq!(file_description(r"C:\does-not-exist.exe"), None);
        assert_eq!(file_stem(r"C:\x\My Game.exe").as_deref(), Some("My Game"));
    }

    #[test]
    fn looking_at_the_front_is_cheap() {
        let start = std::time::Instant::now();
        for _ in 0..200 {
            let _ = foreground_program();
        }
        let each = start.elapsed() / 200;
        println!(
            "{each:?} per look, found: {}",
            foreground_program().is_some()
        );
        let start = std::time::Instant::now();
        is_running(r"C:\FanSentry\does-not-exist.exe");
        println!("{:?} to go through the processes", start.elapsed());
        assert!(each < std::time::Duration::from_millis(5));
    }
}
