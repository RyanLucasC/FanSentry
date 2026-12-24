//! Tray icon that shows a number, drawn when it changes.

use windows::core::{w, Result};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, GetSystemMetrics, HICON, ICONINFO, SM_CXSMICON,
};

/// White or dark digits, opposite to the taskbar (`light`), or gold when too hot.
/// The caller destroys the icon.
pub fn number_icon(number: u16, light: bool, hot: bool) -> Result<HICON> {
    // SAFETY: plain system query.
    let side = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 256);
    let text: Vec<u16> = number.to_string().encode_utf16().collect();
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            // Negative: the first row is the top one.
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: every GDI object created here is freed here. `bits` points to side x side pixels of
    // 4 bytes for as long as `color` exists, and GDI has finished drawing after GdiFlush.
    unsafe {
        let dc = CreateCompatibleDC(None);
        let color = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(b) => b,
            Err(e) => {
                let _ = DeleteDC(dc);
                return Err(e);
            }
        };
        let before = SelectObject(dc, color.into());
        draw(dc, side, &text);
        let _ = GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), (side * side) as usize);
        // Blue, green and red, as GDI stores them. The golds are those of the visual identity.
        let [b, g, r] = match (hot, light) {
            (true, true) => [0x00, 0x5A, 0x8A],
            (true, false) => [0x4C, 0xB4, 0xE9],
            (false, true) => [0x14; 3],
            (false, false) => [0xFF; 3],
        };
        for p in pixels {
            // White over black: the brightness is how much of the pixel the digit covers.
            let cover = p[0].max(p[1]).max(p[2]);
            *p = [b, g, r, cover];
        }
        SelectObject(dc, before);
        let _ = DeleteDC(dc);

        // Rows of the mask have 16-bit alignment. All zeros: transparency comes from the alpha.
        let zeros = vec![0u8; ((side + 15) / 16 * 2 * side) as usize];
        let mask = CreateBitmap(side, side, 1, 1, Some(zeros.as_ptr().cast()));
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: true.into(),
            hbmMask: mask,
            hbmColor: color,
            ..Default::default()
        });
        let _ = DeleteObject(mask.into());
        let _ = DeleteObject(color.into());
        icon
    }
}

/// Largest digits that fit, in the center.
///
/// # Safety
/// `dc` must be valid and have a bitmap of `side` pixels selected.
unsafe fn draw(dc: HDC, side: i32, text: &[u16]) {
    // SAFETY: `dc` is valid by contract; each font is removed from it before being deleted.
    unsafe {
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, windows::Win32::Foundation::COLORREF(0x00FF_FFFF));
        for height in (6..=side * 5 / 4).rev() {
            let font = CreateFontW(
                -height,
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                w!("Segoe UI"),
            );
            let before = SelectObject(dc, font.into());
            let mut size = SIZE::default();
            let _ = GetTextExtentPoint32W(dc, text, &mut size);
            let fits = size.cx <= side;
            if fits {
                let _ = TextOutW(dc, (side - size.cx) / 2, (side - size.cy) / 2, text);
            }
            SelectObject(dc, before);
            let _ = DeleteObject(font.into());
            if fits {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetGuiResources, GR_GDIOBJECTS};
    use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;

    /// The tray may swap the icon tens of thousands of times a day.
    #[test]
    fn does_not_leak_gdi_objects() {
        let count = || unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) };
        let before = count();
        for number in 0..300 {
            let icon = number_icon(number, false, false).unwrap();
            // SAFETY: icon created on the line above.
            unsafe { DestroyIcon(icon) }.unwrap();
        }
        // Other tests on other threads may hold a few at this moment.
        assert!(count() <= before + 20, "{before} -> {}", count());
    }

    #[test]
    fn draws_every_size_of_number() {
        for (number, light) in [(5, false), (91, true), (212, false)] {
            let icon = number_icon(number, light, light).unwrap();
            // SAFETY: icon created on the line above.
            unsafe { DestroyIcon(icon) }.unwrap();
        }
    }
}
