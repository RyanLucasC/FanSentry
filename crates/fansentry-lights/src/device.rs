//! The real controller, through the Windows HID driver.

use crate::protocol::{Command, MARK, REPORT};
use crate::{LightError, Transport};
use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::thread;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_List_SizeW,
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CR_SUCCESS,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData,
    HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{
    ERROR_DEVICE_NOT_CONNECTED, ERROR_FILE_NOT_FOUND, ERROR_IO_INCOMPLETE, ERROR_IO_PENDING,
    ERROR_SHARING_VIOLATION, HANDLE, WAIT_TIMEOUT, WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use windows::Win32::System::Threading::CreateEventW;
use windows::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResultEx, OVERLAPPED};

/// How the controller presents itself, read from a Dell G15 5515.
const EXPECTED: Identity = Identity {
    vendor: 0x187C,
    product: 0x0550,
    usage_page: 0xFF00,
    usage: 0x0001,
    input: BUFFER,
    output: BUFFER,
    feature: 0,
};
/// Same identity in the device path, so that other keyboards are not even opened.
const IN_PATH: &str = "vid_187c&pid_0550";
/// Windows puts the report number before the report. This device has none, so it is zero.
const BUFFER: usize = REPORT + 1;

/// `HID_IN_CTL_CODE(101)` and `HID_OUT_CTL_CODE(104)` of hidclass.h, missing from the bindings.
const IOCTL_HID_SET_OUTPUT_REPORT: u32 = 0x000B_0195;
const IOCTL_HID_GET_INPUT_REPORT: u32 = 0x000B_01A2;

const TIMEOUT: Duration = Duration::from_secs(1);
/// Pauses the controller needs. Without them it is known to hang until power is cut.
const PAUSE: Duration = Duration::from_millis(60);
const PAUSE_AFTER_PLAY: Duration = Duration::from_secs(1);

#[derive(Debug, PartialEq, Eq)]
struct Identity {
    vendor: u16,
    product: u16,
    usage_page: u16,
    usage: u16,
    input: usize,
    output: usize,
    feature: usize,
}

pub struct Controller {
    file: File,
    /// It stopped replying: send nothing else through this connection.
    stuck: bool,
}

impl Controller {
    /// Opens the controller, if it is exactly the expected one. Sends nothing.
    pub fn open() -> Result<Controller, LightError> {
        let mut problem = LightError::NotFound;
        for path in hid_paths()? {
            if !path.to_ascii_lowercase().contains(IN_PATH) {
                continue;
            }
            let opened = OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
                .custom_flags(FILE_FLAG_OVERLAPPED.0)
                .open(&path);
            match opened {
                Ok(file) if identity(&file) == Some(EXPECTED) => {
                    return Ok(Controller { file, stuck: false })
                }
                Ok(_) => {}
                Err(e) => problem = translate(e.into()),
            }
        }
        Err(problem)
    }

    fn exchange(&self, report: &[u8], pause: Duration) -> Result<(), LightError> {
        let mut buffer = [0; BUFFER];
        buffer[1..].copy_from_slice(report);
        control(&self.file, IOCTL_HID_SET_OUTPUT_REPORT, buffer)?;
        thread::sleep(pause);
        let reply = control(&self.file, IOCTL_HID_GET_INPUT_REPORT, [0; BUFFER])?;
        // A hung controller answers with zeros.
        if reply[1] == MARK {
            Ok(())
        } else {
            Err(LightError::Refused)
        }
    }
}

impl Transport for Controller {
    fn send(&mut self, report: &[u8]) -> Result<(), LightError> {
        if self.stuck {
            return Err(LightError::NoReply);
        }
        // Last barrier: only what the closed list of commands can produce reaches the hardware.
        let pause = match Command::decode(report).ok_or(LightError::Refused)? {
            Command::Play => PAUSE_AFTER_PLAY,
            _ => PAUSE,
        };
        let result = self.exchange(report, pause);
        self.stuck = result == Err(LightError::NoReply);
        result
    }
}

/// Paths of the HID devices present, as Windows gives them. Opens none.
fn hid_paths() -> Result<Vec<String>, LightError> {
    // SAFETY: plain query of a constant.
    let class = unsafe { HidD_GetHidGuid() };
    let mut length = 0;
    // SAFETY: both pointers refer to live local variables.
    let r = unsafe {
        CM_Get_Device_Interface_List_SizeW(
            &mut length,
            &class,
            PCWSTR::null(),
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    };
    let failed = |code: u32| LightError::System(format!("device list: error {code}"));
    if r != CR_SUCCESS {
        return Err(failed(r.0));
    }
    // Some room for devices plugged in between the two calls.
    let mut list = vec![0u16; length as usize + 1024];
    // SAFETY: the binding passes the real size of `list`.
    let r = unsafe {
        CM_Get_Device_Interface_ListW(
            &class,
            PCWSTR::null(),
            &mut list,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    };
    if r != CR_SUCCESS {
        return Err(failed(r.0));
    }
    Ok(list
        .split(|c| *c == 0)
        .filter(|path| !path.is_empty())
        .map(String::from_utf16_lossy)
        .collect())
}

fn identity(file: &File) -> Option<Identity> {
    let handle = HANDLE(file.as_raw_handle());
    let mut attributes = HIDD_ATTRIBUTES {
        Size: size_of::<HIDD_ATTRIBUTES>() as u32,
        ..Default::default()
    };
    let mut caps = HIDP_CAPS::default();
    // SAFETY: the handle is open while `file` lives, the pointers refer to live local variables,
    // and the preparsed data is used only between being obtained and being freed.
    unsafe {
        if HidD_GetAttributes(handle, &mut attributes) == 0 {
            return None;
        }
        let mut data = PHIDP_PREPARSED_DATA::default();
        if HidD_GetPreparsedData(handle, &mut data) == 0 {
            return None;
        }
        let status = HidP_GetCaps(data, &mut caps);
        HidD_FreePreparsedData(data);
        if status != HIDP_STATUS_SUCCESS {
            return None;
        }
    }
    Some(Identity {
        vendor: attributes.VendorID,
        product: attributes.ProductID,
        usage_page: caps.UsagePage,
        usage: caps.Usage,
        input: caps.InputReportByteLength.into(),
        output: caps.OutputReportByteLength.into(),
        feature: caps.FeatureReportByteLength.into(),
    })
}

/// What Windows uses while the request is running. It must stay in place until the end.
struct Operation {
    overlapped: OVERLAPPED,
    buffer: [u8; BUFFER],
    _event: OwnedHandle,
}

/// Sends or fetches one report, waiting at most twice [`TIMEOUT`].
fn control(file: &File, code: u32, buffer: [u8; BUFFER]) -> Result<[u8; BUFFER], LightError> {
    let handle = HANDLE(file.as_raw_handle());
    // SAFETY: creates an unnamed event, whose only owner becomes `OwnedHandle`.
    let event = unsafe {
        let event = CreateEventW(None, true, false, PCWSTR::null()).map_err(translate)?;
        OwnedHandle::from_raw_handle(event.0)
    };
    let operation = Box::into_raw(Box::new(Operation {
        overlapped: OVERLAPPED {
            hEvent: HANDLE(event.as_raw_handle()),
            ..Default::default()
        },
        buffer,
        _event: event,
    }));
    // SAFETY: `operation` stays allocated until Windows says the request ended. If it never does,
    // the memory is leaked instead of freed. The sizes are those of `buffer`.
    unsafe {
        let overlapped = &raw mut (*operation).overlapped;
        let data = (&raw mut (*operation).buffer).cast();
        let size = BUFFER as u32;
        let started = if code == IOCTL_HID_SET_OUTPUT_REPORT {
            DeviceIoControl(
                handle,
                code,
                Some(data),
                size,
                None,
                0,
                None,
                Some(overlapped),
            )
        } else {
            DeviceIoControl(
                handle,
                code,
                None,
                0,
                Some(data),
                size,
                None,
                Some(overlapped),
            )
        };
        if let Err(e) = started {
            if e.code() != ERROR_IO_PENDING.to_hresult() {
                drop(Box::from_raw(operation));
                return Err(translate(e));
            }
        }
        let wait = || {
            let (mut moved, limit) = (0, TIMEOUT.as_millis() as u32);
            GetOverlappedResultEx(handle, overlapped, &mut moved, limit, false)
        };
        let mut result = wait();
        let mut late = false;
        if result.as_ref().is_err_and(still_running) {
            late = true;
            let _ = CancelIoEx(handle, Some(overlapped));
            result = wait();
            if result.as_ref().is_err_and(still_running) {
                return Err(LightError::NoReply);
            }
        }
        let operation = Box::from_raw(operation);
        if late {
            return Err(LightError::NoReply);
        }
        result.map_err(translate)?;
        Ok(operation.buffer)
    }
}

fn still_running(e: &windows::core::Error) -> bool {
    [WIN32_ERROR(WAIT_TIMEOUT.0), ERROR_IO_INCOMPLETE]
        .iter()
        .any(|code| e.code() == code.to_hresult())
}

fn translate(e: windows::core::Error) -> LightError {
    let code = e.code();
    if code == ERROR_SHARING_VIOLATION.to_hresult() {
        LightError::Busy
    } else if [ERROR_FILE_NOT_FOUND, ERROR_DEVICE_NOT_CONNECTED]
        .iter()
        .any(|gone| code == gone.to_hresult())
    {
        LightError::NotFound
    } else {
        LightError::System(format!("{} (0x{:08X})", e.message().trim(), code.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_can_be_listed() {
        // Only the list: opens and sends nothing, and there may be no device at all.
        assert!(hid_paths().is_ok_and(|paths| paths.iter().all(|p| p.starts_with(r"\\?\"))));
    }

    #[test]
    fn a_common_file_is_not_a_light_controller() {
        let file = File::open(std::env::current_exe().unwrap()).unwrap();
        assert_eq!(identity(&file), None);
    }

    #[test]
    fn unknown_reports_stop_before_the_device() {
        let file = File::open(std::env::current_exe().unwrap()).unwrap();
        let mut controller = Controller { file, stuck: false };
        assert_eq!(controller.send(&[0xFF; REPORT]), Err(LightError::Refused));
        // A valid one goes on to Windows, which knows no such request for a file.
        let valid = Command::Begin.encode();
        assert!(matches!(
            controller.send(&valid),
            Err(LightError::System(_))
        ));
        controller.stuck = true;
        assert_eq!(controller.send(&valid), Err(LightError::NoReply));
    }
}
