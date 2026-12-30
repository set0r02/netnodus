#[cfg(windows)]
pub mod windows_input;

use serde::{Deserialize, Serialize};

use crate::error::AppError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Remote input events serialized over the network and injected into the host OS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InputEvent {
    MouseMoveAbsolute { x_norm: f32, y_norm: f32 },
    MouseMoveRelative { dx: i32, dy: i32 },
    MouseDown { button: MouseButton },
    MouseUp { button: MouseButton },
    MouseClick { button: MouseButton },
    MouseDoubleClick { button: MouseButton },
    MouseScroll { dx: i32, dy: i32 },
    KeyDown { key_code: u16 },
    KeyUp { key_code: u16 },
    TextInput { text: String },
}

/// OS-agnostic input emulation contract.
pub trait Injector: Send + Sync {
    fn inject(&mut self, event: InputEvent) -> Result<(), AppError>;
}

/// Creates the default platform input injector (WinAPI SendInput on Windows).
pub fn default_injector() -> Box<dyn Injector> {
    #[cfg(windows)]
    {
        Box::new(windows_input::WindowsInputInjector)
    }
    #[cfg(not(windows))]
    {
        Box::new(UnsupportedInjector)
    }
}

#[cfg(not(windows))]
struct UnsupportedInjector;

#[cfg(not(windows))]
impl Injector for UnsupportedInjector {
    fn inject(&mut self, _event: InputEvent) -> Result<(), AppError> {
        Err(AppError::Input(
            "input injection is currently implemented for Windows".into(),
        ))
    }
}
