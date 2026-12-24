//! Windows icons from the brand files.

use windows::core::{Result, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Uses the `.ico`, which has its own drawing for each size.
const ICON: &[u8] = include_bytes!("../../../docs/brand/fansentry.ico");

/// Sets the icon on this thread's windows.
pub(crate) fn apply() {
    extern "system" fn each(window: HWND, _: LPARAM) -> BOOL {
        for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            if let Ok(i) = load_icon(ICON, metric) {
                // SAFETY: the window belongs to this thread; the icon lasts until the process ends.
                unsafe {
                    SendMessageW(
                        window,
                        WM_SETICON,
                        Some(WPARAM(kind as usize)),
                        Some(LPARAM(i.0 as isize)),
                    )
                };
            }
        }
        BOOL(1)
    }
    // SAFETY: the callback only uses the windows during the call.
    let _ = unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), LPARAM(0)) };
}

/// Picks from the `.ico` the image in the size Windows uses on this screen.
/// `metric` is `SM_CXSMICON` (tray and title bar) or `SM_CXICON` (taskbar).
pub fn load_icon(ico: &[u8], metric: SYSTEM_METRICS_INDEX) -> Result<HICON> {
    // SAFETY: plain system query.
    let target = unsafe { GetSystemMetrics(metric) };
    let image = image_from_ico(ico, target as u32).ok_or_else(windows::core::Error::empty)?;
    // SAFETY: `image` is a valid slice holding a complete PNG.
    unsafe { CreateIconFromResourceEx(image, true, 0x0003_0000, target, target, LR_DEFAULTCOLOR) }
}

/// Smallest image that covers the requested size; if none does, the largest.
fn image_from_ico(ico: &[u8], target: u32) -> Option<&[u8]> {
    let count = u16::from_le_bytes(ico.get(4..6)?.try_into().ok()?) as usize;
    let mut itens = Vec::new();
    for i in 0..count {
        let e = ico.get(6 + i * 16..22 + i * 16)?;
        let number =
            |p: usize| Some(u32::from_le_bytes(e.get(p..p + 4)?.try_into().ok()?) as usize);
        let side = if e[0] == 0 { 256 } else { u32::from(e[0]) };
        let (size, began) = (number(8)?, number(12)?);
        itens.push((side, ico.get(began..began.checked_add(size)?)?));
    }
    itens.sort_by_key(|(side, _)| *side);
    itens
        .iter()
        .find(|(side, _)| *side >= target)
        .or(itens.last())
        .map(|(_, data)| *data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_have_the_right_images() {
        {
            let ico = ICON;
            for (target, expected) in [(16, 16), (18, 20), (24, 24), (32, 32), (48, 48)] {
                let png = image_from_ico(ico, target).unwrap();
                assert_eq!(&png[1..4], b"PNG");
                assert_eq!(
                    u32::from_be_bytes(png[16..20].try_into().unwrap()),
                    expected
                );
            }
            assert!(load_icon(ico, SM_CXSMICON).is_ok());
        }
        assert!(image_from_ico(&[0; 5], 16).is_none());
    }
}
