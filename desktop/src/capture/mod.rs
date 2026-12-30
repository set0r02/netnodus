#[cfg(windows)]
pub mod windows_gdi;

use crate::error::AppError;

/// A single captured monitor frame encoded as JPEG.
#[derive(Debug, Clone)]
pub struct ScreenFrame {
    pub width: u32,
    pub height: u32,
    pub jpeg_data: Vec<u8>,
    pub timestamp_ms: u64,
}

/// OS-agnostic screen capture contract.
pub trait Capturer: Send + Sync {
    fn capture_frame(&mut self) -> Result<ScreenFrame, AppError>;
}

/// Enables Per-Monitor DPI Awareness V2 on Windows so screen capture and mouse
/// coordinates always match the true native display resolution (1080p/2K/4K).
pub fn enable_dpi_awareness() {
    #[cfg(windows)]
    windows_gdi::enable_dpi_awareness();
}

/// Creates the default platform screen capturer.
/// `max_width` limits stream width (e.g., 1280 for fast 25-30 FPS 720p, or 0 for native).
pub fn default_capturer(jpeg_quality: u8, max_width: u32) -> Box<dyn Capturer> {
    #[cfg(windows)]
    {
        Box::new(windows_gdi::WindowsGdiCapturer::new(jpeg_quality, max_width))
    }
    #[cfg(not(windows))]
    {
        let _ = (jpeg_quality, max_width);
        Box::new(UnsupportedCapturer)
    }
}

#[cfg(not(windows))]
struct UnsupportedCapturer;

#[cfg(not(windows))]
impl Capturer for UnsupportedCapturer {
    fn capture_frame(&mut self) -> Result<ScreenFrame, AppError> {
        Err(AppError::Capture(
            "screen capture is currently implemented for Windows".into(),
        ))
    }
}
