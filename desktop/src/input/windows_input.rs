use std::mem::size_of;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL,
    MOUSEINPUT,
};

use crate::error::AppError;
use crate::input::{Injector, InputEvent, MouseButton};

/// Real Windows mouse and keyboard injector backed by WinAPI SendInput.
pub struct WindowsInputInjector;

impl Injector for WindowsInputInjector {
    fn inject(&mut self, event: InputEvent) -> Result<(), AppError> {
        let mut inputs: Vec<INPUT> = Vec::new();

        match event {
            InputEvent::MouseMoveAbsolute { x_norm, y_norm } => {
                // Map 0.0..1.0 strictly onto the primary monitor (0..65535 without VIRTUALDESK),
                // matching SM_CXSCREEN x SM_CYSCREEN captured by WindowsGdiCapturer on any display setup.
                let x = (x_norm.clamp(0.0, 1.0) * 65535.0).round() as i32;
                let y = (y_norm.clamp(0.0, 1.0) * 65535.0).round() as i32;
                inputs.push(mouse_input(x, y, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE));
            }
            InputEvent::MouseMoveRelative { dx, dy } => {
                inputs.push(mouse_input(dx, dy, 0, MOUSEEVENTF_MOVE));
            }
            InputEvent::MouseDown { button } => {
                inputs.push(mouse_input(0, 0, 0, button_down_flag(button)));
            }
            InputEvent::MouseUp { button } => {
                inputs.push(mouse_input(0, 0, 0, button_up_flag(button)));
            }
            InputEvent::MouseClick { button } => {
                inputs.push(mouse_input(0, 0, 0, button_down_flag(button)));
                inputs.push(mouse_input(0, 0, 0, button_up_flag(button)));
            }
            InputEvent::MouseDoubleClick { button } => {
                let down = button_down_flag(button);
                let up = button_up_flag(button);
                inputs.push(mouse_input(0, 0, 0, down));
                inputs.push(mouse_input(0, 0, 0, up));
                inputs.push(mouse_input(0, 0, 0, down));
                inputs.push(mouse_input(0, 0, 0, up));
            }
            InputEvent::MouseScroll { dx, dy } => {
                if dy != 0 {
                    inputs.push(mouse_input(0, 0, (dy * 120) as u32, MOUSEEVENTF_WHEEL));
                }
                if dx != 0 {
                    inputs.push(mouse_input(0, 0, (dx * 120) as u32, MOUSEEVENTF_HWHEEL));
                }
            }
            InputEvent::KeyDown { key_code } => {
                inputs.push(key_input(key_code, 0, 0));
            }
            InputEvent::KeyUp { key_code } => {
                inputs.push(key_input(key_code, 0, KEYEVENTF_KEYUP));
            }
            InputEvent::TextInput { text } => {
                // Supports full Unicode (including Russian/Cyrillic & symbols from mobile keyboards).
                for unit in text.encode_utf16() {
                    inputs.push(key_input(0, unit, KEYEVENTF_UNICODE));
                    inputs.push(key_input(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
                }
            }
        }

        if inputs.is_empty() {
            return Ok(());
        }

        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            )
        };
        if sent as usize != inputs.len() {
            return Err(AppError::Input(format!(
                "SendInput sent {sent}/{} events (may require elevated privileges for UAC windows)",
                inputs.len()
            )));
        }
        Ok(())
    }
}

fn button_down_flag(button: MouseButton) -> u32 {
    match button {
        MouseButton::Left => MOUSEEVENTF_LEFTDOWN,
        MouseButton::Right => MOUSEEVENTF_RIGHTDOWN,
        MouseButton::Middle => MOUSEEVENTF_MIDDLEDOWN,
    }
}

fn button_up_flag(button: MouseButton) -> u32 {
    match button {
        MouseButton::Left => MOUSEEVENTF_LEFTUP,
        MouseButton::Right => MOUSEEVENTF_RIGHTUP,
        MouseButton::Middle => MOUSEEVENTF_MIDDLEUP,
    }
}

fn mouse_input(dx: i32, dy: i32, mouse_data: u32, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: mouse_data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn key_input(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}
