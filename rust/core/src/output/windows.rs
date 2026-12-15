//! Windows input output: `SendInput`.
//!
//! `SendInput` puts events into the system's input queue exactly as a real
//! keyboard would, so games using either `GetAsyncKeyState` or raw input see
//! them. Media keys need `KEYEVENTF_EXTENDEDKEY` and the extended scan codes,
//! which is the one fiddly part.

use crate::proto::remap::{windows_key_code, Action, MediaKey, MouseButton};

pub struct Output;

impl Output {
    pub fn open() -> Result<Self, String> {
        Ok(Self)
    }

    pub fn fire(&mut self, action: &Action) -> Result<(), String> {
        match action {
            Action::Disabled => Ok(()),
            Action::Key { key } => {
                let code = windows_key_code(key)
                    .ok_or_else(|| format!("unknown key {key:?}"))?;
                tap(code, false)
            }
            Action::Combo { keys } => {
                let codes: Vec<u16> = keys
                    .iter()
                    .map(|k| windows_key_code(k).ok_or_else(|| format!("unknown key {k:?}")))
                    .collect::<Result<_, _>>()?;
                for code in &codes {
                    key_event(*code, true, false)?;
                }
                for code in codes.iter().rev() {
                    key_event(*code, false, false)?;
                }
                Ok(())
            }
            Action::Media { key } => {
                let vk = match key {
                    MediaKey::PlayPause => 0xB3,
                    MediaKey::Next => 0xB0,
                    MediaKey::Previous => 0xB1,
                    MediaKey::Stop => 0xB2,
                    MediaKey::VolumeUp => 0xAF,
                    MediaKey::VolumeDown => 0xAE,
                    MediaKey::Mute => 0xAD,
                };
                tap(vk, true)
            }
            Action::Mouse { button } => match button {
                MouseButton::Left => mouse_event(MOUSE_LEFT, 0),
                MouseButton::Right => mouse_event(MOUSE_RIGHT, 0),
                MouseButton::Middle => mouse_event(MOUSE_MIDDLE, 0),
                MouseButton::Back => mouse_event(MOUSE_XDOWN, 1),
                MouseButton::Forward => mouse_event(MOUSE_XDOWN, 2),
                MouseButton::WheelUp => mouse_event(MOUSE_WHEEL, 120),
                MouseButton::WheelDown => mouse_event(MOUSE_WHEEL, -120),
            },
        }
    }

    pub fn release_all(&mut self) {
        // A stuck key after an app crash is the one thing worse than a missed
        // press; the common modifiers are cheap to release.
        for vk in [0x10, 0x11, 0x12, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C] {
            let _ = key_event(vk, false, false);
        }
    }
}

const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
const KEYEVENTF_KEYUP: u32 = 0x0002;

const MOUSE_LEFT: u32 = 0x0002;
const MOUSE_RIGHT: u32 = 0x0008;
const MOUSE_MIDDLE: u32 = 0x0020;
const MOUSE_XDOWN: u32 = 0x0080;
const MOUSE_WHEEL: u32 = 0x0800;

fn tap(vk: u16, extended: bool) -> Result<(), String> {
    key_event(vk, true, extended)?;
    key_event(vk, false, extended)
}

fn key_event(vk: u16, down: bool, extended: bool) -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    };
    let mut flags = 0u32;
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let sent = unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) };
    if sent == 0 {
        return Err("SendInput was refused (is the app running as the desktop user?)".into());
    }
    Ok(())
}

/// Relative pointer movement for native gyro aiming.
pub fn mouse_move(dx: i32, dy: i32) -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT,
    };
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let sent = unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) };
    if sent == 0 {
        return Err("SendInput mouse move was refused".into());
    }
    Ok(())
}

fn mouse_event(flag: u32, data: i32) -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
        MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
        MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEEVENTF_WHEEL, MOUSEINPUT,
    };
    let (down_flag, up_flag) = match flag {
        MOUSE_LEFT => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        MOUSE_RIGHT => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        MOUSE_MIDDLE => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        MOUSE_XDOWN => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP),
        _ => (MOUSEEVENTF_WHEEL, MOUSEEVENTF_WHEEL),
    };
    let send = |flags: u32, data: i32| -> Result<(), String> {
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: data as u32,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let sent = unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) };
        if sent == 0 {
            return Err("SendInput was refused".into());
        }
        Ok(())
    };
    if flag == MOUSE_WHEEL {
        return send(MOUSEEVENTF_WHEEL, data);
    }
    send(down_flag, data)?;
    send(up_flag, data)
}


impl crate::output::Sink for Output {
    fn fire(&mut self, action: &Action) -> Result<(), String> {
        Output::fire(self, action)
    }
    fn release_all(&mut self) {
        Output::release_all(self)
    }
}
