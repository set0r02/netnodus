use std::mem::size_of;
use std::ptr;
use std::time::{SystemTime, UNIX_EPOCH};

use jpeg_encoder::{ColorType, Encoder};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS,
    SRCCOPY,
};
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

use crate::capture::{Capturer, ScreenFrame};
use crate::error::AppError;

/// Enables Per-Monitor DPI Awareness V2 so Windows reports physical pixels instead of scaled values.
pub fn enable_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Real Windows screen capturer using Win32 GDI BitBlt + pure-Rust JPEG encoding.
pub struct WindowsGdiCapturer {
    jpeg_quality: u8,
    bgra_buf: Vec<u8>,
    rgb_buf: Vec<u8>,
}

impl WindowsGdiCapturer {
    pub fn new(jpeg_quality: u8) -> Self {
        Self {
            jpeg_quality: jpeg_quality.clamp(20, 95),
            bgra_buf: Vec::new(),
            rgb_buf: Vec::new(),
        }
    }
}

impl Capturer for WindowsGdiCapturer {
    fn capture_frame(&mut self) -> Result<ScreenFrame, AppError> {
        let width = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let height = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        if width <= 0 || height <= 0 {
            return Err(AppError::Capture(format!(
                "invalid screen dimensions: {width}x{height}"
            )));
        }

        let w = width as u32;
        let h = height as u32;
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

            let bitmap = CreateCompatibleBitmap(screen_dc, width, height);
            if bitmap.is_null() {
                DeleteDC(mem_dc);
                ReleaseDC(ptr::null_mut(), screen_dc);
                return Err(AppError::Capture("CreateCompatibleBitmap failed".into()));
            }

            let old_obj = SelectObject(mem_dc, bitmap);
            let mut blt_ok = BitBlt(
                mem_dc,
                0,
                0,
                width,
                height,
                screen_dc,
                0,
                0,
                SRCCOPY | CAPTUREBLT,
            );
            if blt_ok == 0 {
                blt_ok = BitBlt(mem_dc, 0, 0, width, height, screen_dc, 0, 0, SRCCOPY);
            }

            // Win32 requirement: bitmap must be deselected from mem_dc before calling GetDIBits.
            SelectObject(mem_dc, old_obj);

            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height, // negative height = top-down DIB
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

            let blt_err = if blt_ok == 0 {
                Some(std::io::Error::last_os_error())
            } else {
                None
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
                return Err(AppError::Capture(format!("BitBlt failed: {:?}", blt_err)));
            }
            if scanlines == 0 {
                return Err(AppError::Capture(format!("GetDIBits failed: {:?}", dib_err)));
            }
        }

        let jpeg_data = encode_bgra_to_jpeg(&self.bgra_buf, &mut self.rgb_buf, w, h, self.jpeg_quality)?;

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
        assert_eq!(&jpeg[0..2], &[0xFF, 0xD8]); // JPEG SOI
        assert_eq!(&jpeg[jpeg.len() - 2..], &[0xFF, 0xD9]); // JPEG EOI
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop session"]
    fn captures_real_windows_desktop_as_jpeg() {
        let mut cap = WindowsGdiCapturer::new(65);
        let frame = cap.capture_frame().expect("desktop capture should succeed");
        assert!(frame.width > 0 && frame.height > 0);
        assert_eq!(&frame.jpeg_data[0..2], &[0xFF, 0xD8]);
    }
}
