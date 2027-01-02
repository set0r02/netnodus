use std::mem::size_of;
use std::ptr;
use std::time::{SystemTime, UNIX_EPOCH};

use jpeg_encoder::{ColorType, Encoder};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    CAPTUREBLT, COLORONCOLOR, DIB_RGB_COLORS, SRCCOPY,
};
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, GetCursorInfo, GetIconInfo, GetSystemMetrics, CURSORINFO, CURSOR_SHOWING,
    DI_NORMAL, ICONINFO, SM_CXSCREEN, SM_CYSCREEN,
};

use crate::capture::{Capturer, ScreenFrame};
use crate::error::AppError;

/// Enables Per-Monitor DPI Awareness V2 so Windows reports physical pixels instead of scaled values.
pub fn enable_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// High-speed Windows screen capturer using Win32 GDI StretchBlt + pure-Rust JPEG encoding.
pub struct WindowsGdiCapturer {
    jpeg_quality: u8,
    max_width: u32,
    bgra_buf: Vec<u8>,
    rgb_buf: Vec<u8>,
}

impl WindowsGdiCapturer {
    pub fn new(jpeg_quality: u8, max_width: u32) -> Self {
        Self {
            jpeg_quality: jpeg_quality.clamp(20, 95),
            max_width,
            bgra_buf: Vec::new(),
            rgb_buf: Vec::new(),
        }
    }
}

impl Capturer for WindowsGdiCapturer {
    fn capture_frame(&mut self) -> Result<ScreenFrame, AppError> {
        let src_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let src_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        if src_w <= 0 || src_h <= 0 {
            return Err(AppError::Capture(format!(
                "invalid screen dimensions: {src_w}x{src_h}"
            )));
        }

        // Proportionally scale down if max_width is set (e.g., 1280x720 for ultra-smooth 25-30 FPS).
        let (dst_w, dst_h) = if self.max_width > 0 && (src_w as u32) > self.max_width {
            let w = self.max_width as i32;
            let h = ((src_h as i64 * w as i64) / src_w as i64).max(1) as i32;
            (w, h)
        } else {
            (src_w, src_h)
        };

        let w = dst_w as u32;
        let h = dst_h as u32;
        let bgra_len = (w as usize) * (h as usize) * 4;
        self.bgra_buf.resize(bgra_len, 0);

        unsafe {
            let screen_dc = GetDC(ptr::null_mut());
            if screen_dc.is_null() {
                return Err(AppError::Capture("GetDC failed".into()));
            }

            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                ReleaseDC(ptr::null_mut(), screen_dc);
                return Err(AppError::Capture("CreateCompatibleDC failed".into()));
            }

            let bitmap = CreateCompatibleBitmap(screen_dc, dst_w, dst_h);
            if bitmap.is_null() {
                DeleteDC(mem_dc);
                ReleaseDC(ptr::null_mut(), screen_dc);
                return Err(AppError::Capture("CreateCompatibleBitmap failed".into()));
            }

            let old_obj = SelectObject(mem_dc, bitmap);
            let blt_ok = if dst_w == src_w && dst_h == src_h {
                let ok = BitBlt(
                    mem_dc,
                    0,
                    0,
                    dst_w,
                    dst_h,
                    screen_dc,
                    0,
                    0,
                    SRCCOPY | CAPTUREBLT,
                );
                if ok == 0 {
                    BitBlt(mem_dc, 0, 0, dst_w, dst_h, screen_dc, 0, 0, SRCCOPY)
                } else {
                    ok
                }
            } else {
                SetStretchBltMode(mem_dc, COLORONCOLOR as i32);
                let ok = StretchBlt(
                    mem_dc,
                    0,
                    0,
                    dst_w,
                    dst_h,
                    screen_dc,
                    0,
                    0,
                    src_w,
                    src_h,
                    SRCCOPY | CAPTUREBLT,
                );
                if ok == 0 {
                    StretchBlt(
                        mem_dc, 0, 0, dst_w, dst_h, screen_dc, 0, 0, src_w, src_h, SRCCOPY,
                    )
                } else {
                    ok
                }
            };

            let blt_err = if blt_ok == 0 {
                Some(std::io::Error::last_os_error())
            } else {
                // Render the real Windows mouse cursor onto the captured frame so the viewer
                // always sees the host's live pointer accurately at any resolution/scale.
                draw_host_cursor(mem_dc, src_w, src_h, dst_w, dst_h);
                None
            };

            // Win32 requirement: deselect bitmap from mem_dc before GetDIBits.
            SelectObject(mem_dc, old_obj);

            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: dst_w,
                    biHeight: -dst_h, // top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [std::mem::zeroed(); 1],
            };

            let scanlines = if blt_ok != 0 {
                GetDIBits(
                    screen_dc,
                    bitmap,
                    0,
                    h,
                    self.bgra_buf.as_mut_ptr() as *mut _,
                    &mut bmi,
                    DIB_RGB_COLORS,
                )
            } else {
                0
            };
            let dib_err = if blt_ok != 0 && scanlines == 0 {
                Some(std::io::Error::last_os_error())
            } else {
                None
            };

            DeleteObject(bitmap);
            DeleteDC(mem_dc);
            ReleaseDC(ptr::null_mut(), screen_dc);

            if blt_ok == 0 {
                return Err(AppError::Capture(format!("BitBlt/StretchBlt failed: {:?}", blt_err)));
            }
            if scanlines == 0 {
                return Err(AppError::Capture(format!("GetDIBits failed: {:?}", dib_err)));
            }
        }

        let jpeg_data =
            encode_bgra_to_jpeg(&self.bgra_buf, &mut self.rgb_buf, w, h, self.jpeg_quality)?;

        let timestamp_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        Ok(ScreenFrame {
            width: w,
            height: h,
            jpeg_data,
            timestamp_ms,
        })
    }
}

/// Draws the real Windows mouse cursor onto `mem_dc`, scaled cleanly to `dst_w x dst_h`.
unsafe fn draw_host_cursor(
    mem_dc: windows_sys::Win32::Graphics::Gdi::HDC,
    src_w: i32,
    src_h: i32,
    dst_w: i32,
    dst_h: i32,
) {
    let mut ci: CURSORINFO = std::mem::zeroed();
    ci.cbSize = size_of::<CURSORINFO>() as u32;
    if GetCursorInfo(&mut ci) == 0 || (ci.flags & CURSOR_SHOWING) == 0 || ci.hCursor.is_null() {
        return;
    }

    let mut hot_x = 0i32;
    let mut hot_y = 0i32;
    let mut ii: ICONINFO = std::mem::zeroed();
    if GetIconInfo(ci.hCursor, &mut ii) != 0 {
        hot_x = ii.xHotspot as i32;
        hot_y = ii.yHotspot as i32;
        if !ii.hbmMask.is_null() {
            DeleteObject(ii.hbmMask as _);
        }
        if !ii.hbmColor.is_null() {
            DeleteObject(ii.hbmColor as _);
        }
    }

    let raw_x = ci.ptScreenPos.x - hot_x;
    let raw_y = ci.ptScreenPos.y - hot_y;
    let sx = dst_w as f64 / src_w.max(1) as f64;
    let sy = dst_h as f64 / src_h.max(1) as f64;
    let draw_x = (raw_x as f64 * sx).round() as i32;
    let draw_y = (raw_y as f64 * sy).round() as i32;
    let cur_w = (32.0 * sx).round().clamp(16.0, 48.0) as i32;
    let cur_h = (32.0 * sy).round().clamp(16.0, 48.0) as i32;

    let _ = DrawIconEx(
        mem_dc,
        draw_x,
        draw_y,
        ci.hCursor,
        cur_w,
        cur_h,
        0,
        ptr::null_mut(),
        DI_NORMAL,
    );
}

/// Converts a top-down BGRA pixel buffer into a JPEG byte stream.
pub fn encode_bgra_to_jpeg(
    bgra: &[u8],
    rgb_scratch: &mut Vec<u8>,
    width: u32,
    height: u32,
    quality: u8,
) -> Result<Vec<u8>, AppError> {
    rgb_scratch.clear();
    rgb_scratch.reserve((width as usize) * (height as usize) * 3);
    for px in bgra.chunks_exact(4) {
        rgb_scratch.push(px[2]); // R
        rgb_scratch.push(px[1]); // G
        rgb_scratch.push(px[0]); // B
    }

    let mut jpeg_data = Vec::with_capacity(64 * 1024);
    let encoder = Encoder::new(&mut jpeg_data, quality);
    encoder
        .encode(rgb_scratch, width as u16, height as u16, ColorType::Rgb)
        .map_err(|e| AppError::Capture(format!("jpeg encode: {e}")))?;
    Ok(jpeg_data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_bgra_buffer_to_valid_jpeg() {
        let width = 16u32;
        let height = 16u32;
        let bgra = vec![128u8; (width * height * 4) as usize];
        let mut scratch = Vec::new();
        let jpeg = encode_bgra_to_jpeg(&bgra, &mut scratch, width, height, 70).unwrap();
        assert!(jpeg.len() > 50);
        assert_eq!(&jpeg[0..2], &[0xFF, 0xD8]);
        assert_eq!(&jpeg[jpeg.len() - 2..], &[0xFF, 0xD9]);
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop session"]
    fn captures_real_windows_desktop_as_jpeg() {
        let mut cap = WindowsGdiCapturer::new(65, 1280);
        let frame = cap.capture_frame().expect("desktop capture should succeed");
        assert!(frame.width > 0 && frame.height > 0);
        assert_eq!(&frame.jpeg_data[0..2], &[0xFF, 0xD8]);
    }
}
