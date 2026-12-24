use windows::core::{PCSTR, PCWSTR};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

/// A function whose real signature only the caller knows.
pub type Address = unsafe extern "system" fn() -> isize;

/// Address of a function in a Windows library, or `None` where this Windows lacks it.
///
/// Loaded on demand and only from System32: a normal import would be resolved before the program
/// can protect itself, and a fake library next to the .exe would then run as administrator.
pub fn function(library: PCWSTR, name: PCSTR) -> Option<Address> {
    // SAFETY: both names are static texts ending in zero. The library is never unloaded, so the
    // address stays valid.
    unsafe {
        let library = LoadLibraryExW(library, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        GetProcAddress(library, name)
    }
}
