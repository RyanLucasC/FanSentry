//! Opens the tray when the user signs in, through a Windows scheduled task.
//!
//! The task starts the program as administrator with no prompt. So it is only offered for the copy
//! in Program Files, which other programs cannot swap without being administrator already.

use fansentry_ui::Startup;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;
use windows::core::{Interface, Result, BSTR, PWSTR};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IDispatch, IServiceProvider,
    CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, COINIT, COINIT_APARTMENTTHREADED,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::RemoteDesktop::{
    WTSFreeMemory, WTSQuerySessionInformationW, WTSSessionInfo, WTSINFOW, WTS_CURRENT_SESSION,
};
use windows::Win32::System::TaskScheduler::{
    ITaskFolder, ITaskService, TaskScheduler, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    FOLDERID_ProgramFiles, IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows,
    SHGetKnownFolderPath, SID_STopLevelBrowser, ShellWindows, KF_FLAG_DEFAULT, SVGIO_BACKGROUND,
    SWC_DESKTOP, SWFO_NEEDDISPATCH,
};

const TASK: &str = "FanSentry";
const RELEASES: &str = "https://github.com/RyanLucasC/FanSentry/releases/latest";
/// Windows answers in milliseconds. A stuck service must not freeze the window.
const LIMIT: Duration = Duration::from_secs(3);
/// The task waits 10 s, and a busy laptop takes longer to open everything.
const JUST_NOW: Duration = Duration::from_secs(300);

/// Current state, for the Settings screen.
pub fn state() -> Startup {
    if installed_program().is_none() {
        return Startup::Unavailable;
    }
    match run(|_, folder| {
        // SAFETY: COM active on this thread.
        match unsafe { folder.GetTask(&BSTR::from(TASK)) } {
            Ok(_) => Ok(true),
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(false),
            Err(e) => Err(e),
        }
    }) {
        Some(true) => Startup::On,
        Some(false) => Startup::Off,
        None => Startup::Unavailable,
    }
}

/// Did the user sign in a moment ago? Also true after Fast Startup, which signs in again, and false
/// after sleep and for a program opened later.
pub fn just_signed_in() -> bool {
    let mut data = PWSTR::null();
    let mut size = 0;
    // SAFETY: Windows allocates `data` and states its size, checked before reading. The structure is
    // copied out before being freed.
    unsafe {
        let session = WTS_CURRENT_SESSION;
        if WTSQuerySessionInformationW(None, session, WTSSessionInfo, &mut data, &mut size).is_err()
        {
            return false;
        }
        let info = (size as usize >= size_of::<WTSINFOW>())
            .then(|| data.0.cast::<WTSINFOW>().read_unaligned());
        WTSFreeMemory(data.0.cast());
        info.is_some_and(|i| is_recent(i.LogonTime, i.CurrentTime))
    }
}

/// Both in units of 100 ns. Zero is a time Windows does not know.
fn is_recent(signed_in: i64, now: i64) -> bool {
    let limit = (JUST_NOW.as_nanos() / 100) as i64;
    signed_in > 0 && (0..=limit).contains(&(now - signed_in))
}

/// Turns it on or off. Returns whether Windows accepted.
pub fn set(on: bool) -> bool {
    let Some(program) = installed_program() else {
        return false;
    };
    run(move |service, folder| {
        if on {
            register(service, folder, &program, TASK_CREATE_OR_UPDATE.0)
        } else {
            // SAFETY: COM active on this thread.
            unsafe { folder.DeleteTask(&BSTR::from(TASK), 0) }
        }
    })
    .is_some()
}

fn register(
    service: &ITaskService,
    folder: &ITaskFolder,
    program: &Path,
    flags: i32,
) -> Result<()> {
    let empty = VARIANT::default();
    // SAFETY: COM active on this thread; every pointer refers to a live local variable.
    unsafe {
        let user = format!(
            "{}\\{}",
            String::from_utf16_lossy(&service.ConnectedDomain()?),
            String::from_utf16_lossy(&service.ConnectedUser()?)
        );
        let xml = task_xml(&user, &program.to_string_lossy());
        let registered = folder.RegisterTask(
            &BSTR::from(TASK),
            &BSTR::from(xml),
            flags,
            &empty,
            &empty,
            TASK_LOGON_INTERACTIVE_TOKEN,
            &empty,
        );
        match registered {
            // When only checking, Windows succeeds without returning the task.
            Err(e) if e.code().is_err() => Err(e),
            _ => Ok(()),
        }
    }
}

/// By default Windows would not start it on battery and would stop it after three days.
fn task_xml(user: &str, program: &str) -> String {
    let (user, program) = (escape(user), escape(program));
    format!(
        r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Description>Opens FanSentry in the tray.</Description></RegistrationInfo>
<Triggers><LogonTrigger><UserId>{user}</UserId><Delay>PT10S</Delay></LogonTrigger></Triggers>
<Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit></Settings>
<Actions Context="Author"><Exec><Command>"{program}"</Command></Exec></Actions>
</Task>"#
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// This program, only when it runs from Program Files. The real path goes through no links.
fn installed_program() -> Option<PathBuf> {
    // SAFETY: the returned text is copied and then released once, as Windows asks.
    let root = unsafe {
        let text = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None).ok()?;
        let copy = text.to_string();
        CoTaskMemFree(Some(text.0.cast()));
        PathBuf::from(copy.ok()?)
    };
    inside(&std::env::current_exe().ok()?, &root)
}

fn inside(program: &Path, root: &Path) -> Option<PathBuf> {
    let program = program.canonicalize().ok()?;
    if !program.starts_with(root.canonicalize().ok()?) {
        return None;
    }
    // The scheduler does not take the `\\?\` form.
    let text = program.to_str()?;
    Some(text.strip_prefix(r"\\?\").unwrap_or(text).into())
}

/// Runs on a thread of its own, with a time limit. `None` means it failed.
fn run<T: Send + 'static>(
    work: impl FnOnce(&ITaskService, &ITaskFolder) -> Result<T> + Send + 'static,
) -> Option<T> {
    with_com(COINIT_MULTITHREADED, move || {
        let empty = VARIANT::default();
        // SAFETY: COM active on this thread.
        let (service, folder) = unsafe {
            let service: ITaskService =
                CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
            service.Connect(&empty, &empty, &empty, &empty)?;
            let folder = service.GetFolder(&BSTR::from("\\"))?;
            (service, folder)
        };
        work(&service, &folder)
    })
}

fn with_com<T: Send + 'static>(
    model: COINIT,
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Option<T> {
    let (reply, arrival) = mpsc::channel();
    thread::spawn(move || {
        // SAFETY: called on its own thread; every COM object is released inside `work`.
        let result = unsafe {
            CoInitializeEx(None, model).ok().and_then(|()| {
                let r = work();
                CoUninitialize();
                r
            })
        };
        let _ = reply.send(result.ok());
    });
    arrival.recv_timeout(LIMIT).ok().flatten()
}

/// Opens the download page in the browser. FanSentry itself never uses the network.
///
/// The request goes through the desktop, which runs as the regular user. Opening it directly would
/// start the browser as administrator. If the desktop does not answer, nothing opens.
pub fn open_releases() {
    with_com(COINIT_APARTMENTTHREADED, || {
        // SAFETY: COM active on this thread; every pointer refers to a live local variable.
        unsafe {
            let windows: IShellWindows =
                CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
            let (empty, mut handle) = (VARIANT::default(), 0);
            let desktop = windows.FindWindowSW(
                &empty,
                &empty,
                SWC_DESKTOP,
                &mut handle,
                SWFO_NEEDDISPATCH,
            )?;
            let browser: IShellBrowser = desktop
                .cast::<IServiceProvider>()?
                .QueryService(&SID_STopLevelBrowser)?;
            let background: IDispatch = browser
                .QueryActiveShellView()?
                .GetItemObject(SVGIO_BACKGROUND)?;
            let shell: IShellDispatch2 = background
                .cast::<IShellFolderViewDual>()?
                .Application()?
                .cast()?;
            shell.ShellExecute(&BSTR::from(RELEASES), &empty, &empty, &empty, &empty)
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_recent_sign_in_counts() {
        const SECOND: i64 = 10_000_000;
        let now = 134_000_000_000_000_000;
        assert!(is_recent(now, now) && is_recent(now - 300 * SECOND, now));
        assert!(!is_recent(now - 301 * SECOND, now));
        // Unknown, or a clock that was set back.
        assert!(!is_recent(0, now) && !is_recent(now + SECOND, now));
    }

    /// Windows itself checks the text, without creating anything.
    #[test]
    fn windows_accepts_the_task() {
        const TASK_VALIDATE_ONLY: i32 = 1;
        let program = Path::new(r"C:\Program Files\A & B\fansentry-tray.exe");
        let ok = run(move |service, folder| register(service, folder, program, TASK_VALIDATE_ONLY));
        assert!(ok.is_some());
    }

    #[test]
    fn special_characters_do_not_break_the_task() {
        let xml = task_xml("PC\\a&b", r"C:\<x>\f.exe");
        assert!(xml.contains("a&amp;b") && xml.contains(r"C:\&lt;x&gt;\f.exe"));
    }

    #[test]
    fn only_the_installed_copy_is_accepted() {
        let program = std::env::current_exe().unwrap();
        let folder = program.parent().unwrap();
        let found = inside(&program, folder).unwrap();
        assert!(!found.to_string_lossy().starts_with(r"\\?\"));
        assert_eq!(inside(&program, &folder.join("other")), None);
        assert_eq!(inside(&program, Path::new(r"C:\Windows")), None);
        // The tests run from the source folder, never from Program Files.
        assert_eq!(state(), Startup::Unavailable);
        assert!(!set(true));
    }
}
