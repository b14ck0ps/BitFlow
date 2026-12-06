use crate::taskbar::Theme;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET,
    DIB_RGB_COLORS, DT_BOTTOM, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_TOP, DeleteDC,
    DeleteObject, DrawTextW, FW_NORMAL, GdiFlush, GetTextExtentPoint32W, OUT_TT_PRECIS,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
use windows_sys::w;

/// Draws the `up` rate over the `down` rate, each followed by its arrow, into the layered
/// window at its current position, resizing it to `width` x `height`.
pub fn draw(
    hwnd: HWND,
    width: i32,
    height: i32,
    dpi: u32,
    theme: Theme,
    up: &str,
    down: &str,
) -> bool {
    if width <= 0 || height <= 0 {
        return false;
    }
    // SAFETY: every GDI object is null-checked, selected out and deleted before returning; `bits` points to a top-down 32-bit DIB of exactly width*height pixels.
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return false;
        }
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height; // top-down
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(
            dc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        if bitmap.is_null() {
            DeleteDC(dc);
            return false;
        }
        // Same face and size as the neighbouring taskbar widgets. Grayscale antialiasing:
        // ClearType colour fringes would corrupt the alpha mask.
        let font = |face, px: i32| {
            CreateFontW(
                -px,
                0,
                0,
                0,
                FW_NORMAL as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_TT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                ANTIALIASED_QUALITY as u32,
                0,
                face,
            )
        };
        // Full size, shrunk only when the wider line plus its arrow column overflows (narrow bars).
        let full = 14 * dpi as i32 / 96;
        let probe = font(w!("Segoe UI Variable Text Semibold"), full);
        let old_font = SelectObject(dc, probe);
        // A typical widest rate is the floor, so the size stays steady as units change.
        let needed = ["888 KB/s", up, down]
            .map(|text| {
                let wide: Vec<u16> = text.encode_utf16().collect();
                let mut extent = SIZE { cx: 0, cy: 0 };
                GetTextExtentPoint32W(dc, wide.as_ptr(), wide.len() as i32, &mut extent);
                extent.cx
            })
            .into_iter()
            .max()
            .unwrap_or(0)
            + full;
        let px = full * width.min(needed) / needed;
        let value_font = font(w!("Segoe UI Variable Text Semibold"), px);
        let arrow_font = font(w!("Segoe UI Variable Text"), px);
        let old_bitmap = SelectObject(dc, bitmap);
        SelectObject(dc, value_font);
        DeleteObject(probe);
        SetBkMode(dc, TRANSPARENT as i32);

        let middle = height / 2;
        let column = px; // arrow plus the space before it
        for (value, arrow, top, bottom, align) in [
            (up, "↑", 0, middle, DT_BOTTOM),
            (down, "↓", middle, height, DT_TOP),
        ] {
            let draw_right = |text: &str, font, gray, right| {
                SelectObject(dc, font);
                SetTextColor(dc, gray);
                let wide: Vec<u16> = text.encode_utf16().collect();
                let mut line = RECT {
                    left: 0,
                    top,
                    right,
                    bottom,
                };
                DrawTextW(
                    dc,
                    wide.as_ptr(),
                    wide.len() as i32,
                    &mut line,
                    DT_RIGHT | DT_SINGLELINE | DT_NOPREFIX | align,
                );
            };
            draw_right(value, value_font, 0x00FF_FFFF, width - column);
            // Gray becomes lower alpha: the arrow is dimmed like the other widgets' labels.
            draw_right(arrow, arrow_font, 0x009E_9E9E, width);
        }
        GdiFlush();

        premultiply(
            std::slice::from_raw_parts_mut(bits.cast::<u32>(), (width * height) as usize),
            theme,
        );

        let size = SIZE {
            cx: width,
            cy: height,
        };
        let origin = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let ok = UpdateLayeredWindow(
            hwnd,
            std::ptr::null_mut(),
            std::ptr::null(),
            &size,
            dc,
            &origin,
            0,
            &blend,
            ULW_ALPHA,
        ) != 0;

        SelectObject(dc, old_font);
        SelectObject(dc, old_bitmap);
        DeleteObject(value_font);
        DeleteObject(arrow_font);
        DeleteObject(bitmap);
        DeleteDC(dc);
        ok
    }
}

/// Turns white-on-black GDI text into premultiplied BGRA: brightness becomes alpha, and the
/// colour is white on a dark taskbar or black on a light one.
fn premultiply(pixels: &mut [u32], theme: Theme) {
    for pixel in pixels {
        let [blue, green, red, _] = pixel.to_le_bytes();
        // Fully transparent pixels are click-through; 1 keeps the whole rect right-clickable.
        let alpha = blue.max(green).max(red).max(1);
        let colour = match theme {
            Theme::Light => 0,
            Theme::Dark => alpha,
        };
        *pixel = u32::from_le_bytes([colour, colour, colour, alpha]);
    }
}

#[cfg(test)]
mod tests {
    use super::{Theme, premultiply};

    #[test]
    fn brightness_becomes_alpha() {
        // Background, full white text, and a gray antialiased edge.
        let input = [0x0000_0000, 0x00FF_FFFF, 0x0040_8020];
        let mut dark = input;
        premultiply(&mut dark, Theme::Dark);
        assert_eq!(dark, [0x0101_0101, 0xFFFF_FFFF, 0x8080_8080]);
        let mut light = input;
        premultiply(&mut light, Theme::Light);
        assert_eq!(light, [0x0100_0000, 0xFF00_0000, 0x8000_0000]);
    }
}
