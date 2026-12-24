use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
};

pub const SETTINGS: PCWSTR = w!("Software\\FanSentry");

/// Reads a text of at most `limit` UTF-16 units. Anything longer was not written by FanSentry.
pub fn read(key: PCWSTR, name: PCWSTR, limit: usize) -> Option<String> {
    let mut text = vec![0u16; limit + 1];
    let mut bytes = (text.len() * 2) as u32;
    // SAFETY: `bytes` states the real size of `text`, and the function never writes past it.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    let value = String::from_utf16_lossy(text.split(|c| *c == 0).next()?);
    (r == ERROR_SUCCESS).then_some(value)
}

pub fn write(key: PCWSTR, name: PCWSTR, value: &str) -> bool {
    let text: Vec<u16> = value.encode_utf16().chain([0]).collect();
    // SAFETY: the pointer and the size in bytes refer to `text`, alive during the call.
    let r = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            REG_SZ.0,
            Some(text.as_ptr().cast()),
            (text.len() * 2) as u32,
        )
    };
    r == ERROR_SUCCESS
}

/// Returns whether the value is gone, including when it never existed.
pub fn delete(key: PCWSTR, name: PCWSTR) -> bool {
    // SAFETY: both names are texts ending in zero.
    let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name) };
    r == ERROR_SUCCESS || r == ERROR_FILE_NOT_FOUND
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::RegDeleteTreeW;

    /// A key only for this test, deleted even if the test fails.
    struct Throwaway(HSTRING);

    impl Drop for Throwaway {
        fn drop(&mut self) {
            // SAFETY: the name is a text ending in zero, of a key created by this test.
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &self.0) };
        }
    }

    #[test]
    fn saves_reads_and_deletes() {
        let key = Throwaway(HSTRING::from(format!(
            "Software\\FanSentry-games-test-{}",
            std::process::id()
        )));
        let (key, name) = (PCWSTR(key.0.as_ptr()), w!("Value"));
        assert_eq!(read(key, name, 10), None);
        assert!(write(key, name, "a\tb\nção"));
        assert_eq!(read(key, name, 10).as_deref(), Some("a\tb\nção"));
        assert_eq!(read(key, name, 7).as_deref(), Some("a\tb\nção"));
        assert_eq!(read(key, name, 6), None);
        assert!(delete(key, name));
        assert!(delete(key, name));
        assert_eq!(read(key, name, 10), None);
    }
}
