//! The last resort of an overheating laptop. Hibernating keeps what is open, unlike shutting down.

use windows::core::{Owned, Result};
use windows::Win32::Foundation::{GetLastError, ERROR_NOT_ALL_ASSIGNED, HANDLE};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED,
    SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Power::{IsPwrHibernateAllowed, SetSuspendState};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// Is hibernation turned on in Windows?
pub fn is_possible() -> bool {
    // SAFETY: plain system query.
    unsafe { IsPwrHibernateAllowed() != 0 }
}

/// Returns after the laptop wakes up, or with the reason why it did not hibernate.
pub fn hibernate() -> Result<()> {
    allow()?;
    // SAFETY: plain call, without pointers.
    if unsafe { SetSuspendState(1, 0, 0) } != 0 {
        Ok(())
    } else {
        Err(windows::core::Error::from_thread())
    }
}

/// Windows only listens to a program that turned this right on.
fn allow() -> Result<()> {
    // SAFETY: the token is closed at the end, and the pointers refer to live local variables.
    unsafe {
        let mut token = Owned::new(HANDLE::default());
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut *token,
        )?;
        let mut rights = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Attributes: SE_PRIVILEGE_ENABLED,
                ..Default::default()
            }],
        };
        LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut rights.Privileges[0].Luid)?;
        AdjustTokenPrivileges(*token, false, Some(&rights), 0, None, None)?;
        // It also succeeds when it gives nothing.
        if GetLastError() == ERROR_NOT_ALL_ASSIGNED {
            return Err(ERROR_NOT_ALL_ASSIGNED.into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Never hibernates: only checks what comes before it.
    #[test]
    fn windows_gives_the_right_to_hibernate() {
        println!("possible: {}", is_possible());
        allow().unwrap();
    }
}
