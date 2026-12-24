//! A second, tiny process that opens the tray again if it crashes, so that a stuck fan does not go
//! unnoticed. It never talks to the laptop: only the tray does.

use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{Owned, PWSTR};
use windows::Win32::Foundation::WAIT_OBJECT_0;
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, INFINITE,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};

/// First argument of the watcher, before the number of the tray's process.
pub const WATCH: &str = "--watch";
/// First argument of a tray that already has a watcher.
pub const WATCHED: &str = "--watched";
/// Time for Windows to clean up after the crash.
const REST: Duration = Duration::from_secs(2);
const MOST: usize = 3;
const PERIOD: Duration = Duration::from_secs(3_600);

/// Starts the watcher of this process. Without it the tray works the same, so a failure is not fatal.
pub fn start(program: &Path, arguments: &[String]) {
    let _ = Command::new(program)
        .arg(WATCH)
        .arg(std::process::id().to_string())
        .args(arguments)
        .spawn();
}

/// Runs as the watcher until the tray exits normally. `program` must stay locked meanwhile.
/// Returns whether it gave up on a tray that keeps crashing.
pub fn run(program: &Path, tray: u32, arguments: &[String]) -> bool {
    let began = Instant::now();
    let mut reopened = Reopened::default();
    let mut code = wait_for(program, tray);
    while code.is_some_and(is_crash) && reopened.allow(began.elapsed()) {
        thread::sleep(REST);
        code = Command::new(program)
            .arg(WATCHED)
            .args(arguments)
            .spawn()
            .and_then(|mut child| child.wait())
            .ok()
            .and_then(|status| status.code())
            .map(|code| code as u32);
    }
    code.is_some_and(is_crash)
}

/// Waits for the process to end and returns its exit code. `None` if it is not the tray: Windows
/// may have given the number to another program.
fn wait_for(program: &Path, process: u32) -> Option<u32> {
    let access = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
    let mut path = [0u16; 1024];
    let (mut length, mut code) = (path.len() as u32, 0);
    // SAFETY: the handle is closed at the end; every pointer refers to a live local variable, and
    // `length` states the real size of `path`.
    unsafe {
        let handle = Owned::new(OpenProcess(access, false, process).ok()?);
        let text = PWSTR(path.as_mut_ptr());
        QueryFullProcessImageNameW(*handle, PROCESS_NAME_WIN32, text, &mut length).ok()?;
        let path = String::from_utf16(path.get(..length as usize)?).ok()?;
        if Path::new(&path).canonicalize().ok()? != program {
            return None;
        }
        if WaitForSingleObject(*handle, INFINITE) != WAIT_OBJECT_0 {
            return None;
        }
        GetExitCodeProcess(*handle, &mut code).ok()?;
    }
    Some(code)
}

/// Did the program fail by itself? Being closed by the person, by the installer or by Windows
/// shutting down does not count.
fn is_crash(code: u32) -> bool {
    const PANIC: u32 = 101;
    const CTRL_C: u32 = 0xC000_013A;
    match code {
        PANIC => true,
        CTRL_C => false,
        // Serious errors reported by Windows, such as a memory violation.
        0xC000_0000..=0xCFFF_FFFF => true,
        _ => false,
    }
}

/// When the tray was reopened, so that one that always crashes is left closed.
#[derive(Default)]
struct Reopened(Vec<Duration>);

impl Reopened {
    fn allow(&mut self, now: Duration) -> bool {
        self.0.retain(|at| now.saturating_sub(*at) < PERIOD);
        let allowed = self.0.len() < MOST;
        if allowed {
            self.0.push(now);
        }
        allowed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_crash_reopens_the_tray() {
        for code in [101, 0xC000_0005, 0xC000_0409, 0xC000_00FD] {
            assert!(is_crash(code), "{code:X}");
        }
        // Exit, Task Manager, wrong usage, shutdown, Ctrl+C and Stop-Process.
        for code in [0, 1, 2, 0x4001_0004, 0xC000_013A, u32::MAX] {
            assert!(!is_crash(code), "{code:X}");
        }
    }

    #[test]
    fn gives_up_on_a_tray_that_keeps_crashing() {
        let minutes = |m: u64| Duration::from_secs(m * 60);
        let mut reopened = Reopened::default();
        assert!([0, 1, 2].into_iter().all(|m| reopened.allow(minutes(m))));
        assert!(!reopened.allow(minutes(59)));
        assert!(reopened.allow(minutes(60)));
        assert!(!reopened.allow(minutes(60)));
    }

    #[test]
    fn another_program_with_the_same_number_is_ignored() {
        let other = Path::new(r"C:\Windows\explorer.exe");
        assert_eq!(wait_for(other, std::process::id()), None);
    }
}
