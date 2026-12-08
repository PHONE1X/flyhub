//! Reading the pad's buttons on Linux — from evdev, never from the vendor channel.
//!
//! Why not the vendor channel: reaching the extended button word (M1–M4, C, Z,
//! LM, RM, O) and the IMU requires enabling the pad's raw-data transport, and on
//! Vader 5 firmware that stops the XInput node dead. Measured on this unit —
//! `evtest` gets no key events at all while raw data is on, and Steam drops the
//! pad until it is unplugged. The notes that suggest otherwise were taken on an
//! Apex 5, where the two coexist.
//!
//! So the buttons come from where games get them: the kernel's `xpad` node. That
//! covers everything a game can see, which is everything the remapper should fire
//! on. The extended buttons keep working exactly as the pad's own firmware
//! defines them (its hardware remap), and the app does not interfere.

use crate::proto::remap::Button;
use std::collections::HashSet;
use std::io;
use std::os::unix::io::RawFd;

/// `struct input_event` on 64-bit Linux: timeval (16) + type + code + value.
const EVENT_SIZE: usize = 24;
const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;

pub const BTN_SOUTH: u16 = 0x130;
pub const BTN_EAST: u16 = 0x131;
pub const BTN_NORTH: u16 = 0x133;
pub const BTN_WEST: u16 = 0x134;
pub const BTN_TL: u16 = 0x136;
pub const BTN_TR: u16 = 0x137;
pub const BTN_SELECT: u16 = 0x13a;
pub const BTN_START: u16 = 0x13b;
pub const BTN_MODE: u16 = 0x13c;
pub const BTN_THUMBL: u16 = 0x13d;
pub const BTN_THUMBR: u16 = 0x13e;

pub const ABS_HAT0X: u16 = 0x10;
pub const ABS_HAT0Y: u16 = 0x11;
pub const ABS_Z: u16 = 0x02;
pub const ABS_RZ: u16 = 0x05;

/// What one polling step produced.
#[derive(Debug, Default, Clone)]
pub struct Edges {
    /// Buttons that went down since the last call.
    pub pressed: Vec<Button>,
    /// Buttons that came up since the last call.
    pub released: Vec<Button>,
    /// Everything currently down, for layer keys.
    pub held: Vec<Button>,
}

pub struct EvdevPad {
    fd: RawFd,
    down: HashSet<Button>,
    hat: (i32, i32),
    triggers: (i32, i32),
    threshold: i32,
}

/// The gamepad node is the one with ABS_Z and ABS_RZ (the triggers).
fn is_gamepad_node(node: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(format!("/sys/class/input/{node}/device/capabilities/abs")) else {
        return false;
    };
    let low = text.split_whitespace().last().and_then(|w| u64::from_str_radix(w, 16).ok()).unwrap_or(0);
    low & (1 << 2) != 0 && low & (1 << 5) != 0
}

impl EvdevPad {
    /// Find the pad's event node and open it read-only. No grab: Steam may hold
    /// it too, and both readers get the same events.
    /// Try every candidate and say why each failed, for the CLI to print.
    pub fn open_verbose() -> (Option<Self>, Vec<String>) {
        let mut notes = Vec::new();
        let dir = match std::fs::read_dir("/dev/input") {
            Ok(d) => d,
            Err(e) => return (None, vec![format!("read /dev/input: {e}")]),
        };
        for entry in dir.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("event") {
                continue;
            }
            let ids = usb_ids(&name);
            match &ids {
                Some((v, p)) if v == "37d7" && p == "2401" => {}
                _ => continue,
            }
            if !is_gamepad_node(&name) {
                continue;
            }
            let path = format!("/dev/input/{name}");
            match open_rdonly(&path) {
                Ok(fd) => return (Some(Self { fd, down: HashSet::new(), hat: (0, 0), triggers: (0, 0), threshold: 128 }), notes),
                Err(e) => notes.push(format!("{path}: {e}")),
            }
        }
        (None, notes)
    }

    pub fn open() -> Result<Self, String> {
        let dir = std::fs::read_dir("/dev/input").map_err(|e| e.to_string())?;
        for entry in dir {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("event") {
                continue;
            }
            let Some((vendor, product)) = usb_ids(&name) else { continue };
            if vendor != "37d7" || product != "2401" {
                continue;
            }
            // The pad also exposes a mouse node; reading that one saw no
            // buttons at all, so every keyboard bind was dead.
            if !is_gamepad_node(&name) {
                continue;
            }
            let path = format!("/dev/input/{name}");
            if let Ok(fd) = open_rdonly(&path) {
                return Ok(Self {
                    fd,
                    down: HashSet::new(),
                    hat: (0, 0),
                    // xpad reports triggers on a 0..255 axis.
                    triggers: (0, 0),
                    threshold: 128,
                });
            }
        }
        Err("pad evdev node not found (is the controller plugged in?)".into())
    }

    pub fn set_trigger_threshold(&mut self, value: i32) {
        self.threshold = value.clamp(1, 255);
    }

    /// Drain pending events and report the edges.
    pub fn poll(&mut self) -> Edges {
        let mut edges = Edges::default();
        let mut buf = [0u8; EVENT_SIZE * 32];
        loop {
            let n = unsafe { read(self.fd, buf.as_mut_ptr() as *mut _, buf.len()) };
            if n <= 0 {
                break;
            }
            let count = n as usize / EVENT_SIZE;
            for i in 0..count {
                let ev = &buf[i * EVENT_SIZE..(i + 1) * EVENT_SIZE];
                let kind = u16::from_ne_bytes([ev[16], ev[17]]);
                let code = u16::from_ne_bytes([ev[18], ev[19]]);
                let value = i32::from_ne_bytes([ev[20], ev[21], ev[22], ev[23]]);
                match kind {
                    EV_KEY => {
                        if let Some(button) = key_to_button(code) {
                            if value == 1 {
                                if self.down.insert(button) {
                                    edges.pressed.push(button);
                                }
                            } else if value == 0 && self.down.remove(&button) {
                                edges.released.push(button);
                            }
                        }
                    }
                    EV_ABS => self.axis(code, value, &mut edges),
                    _ => {}
                }
            }
        }
        edges.held = self.down.iter().copied().collect();
        edges
    }

    fn axis(&mut self, code: u16, value: i32, edges: &mut Edges) {
        match code {
            ABS_HAT0X => {
                self.set_dir(edges, Button::DpadLeft, value < 0);
                self.set_dir(edges, Button::DpadRight, value > 0);
                self.hat.0 = value;
            }
            ABS_HAT0Y => {
                self.set_dir(edges, Button::DpadUp, value < 0);
                self.set_dir(edges, Button::DpadDown, value > 0);
                self.hat.1 = value;
            }
            // Triggers past halfway behave as buttons, so an L3-style binding on
            // a trigger works.
            ABS_Z => {
                self.triggers.0 = value;
                self.set_dir(edges, Button::Lt, value >= self.threshold);
            }
            ABS_RZ => {
                self.triggers.1 = value;
                self.set_dir(edges, Button::Rt, value >= self.threshold);
            }
            _ => {}
        }
    }

    fn set_dir(&mut self, edges: &mut Edges, button: Button, on: bool) {
        if on {
            if self.down.insert(button) {
                edges.pressed.push(button);
            }
        } else if self.down.remove(&button) {
            edges.released.push(button);
        }
    }

    pub fn triggers(&self) -> (i32, i32) {
        self.triggers
    }
}

impl Drop for EvdevPad {
    fn drop(&mut self) {
        unsafe { close(self.fd) };
    }
}

fn key_to_button(code: u16) -> Option<Button> {
    Some(match code {
        BTN_SOUTH => Button::A,
        BTN_EAST => Button::B,
        BTN_WEST => Button::X,
        BTN_NORTH => Button::Y,
        BTN_TL => Button::Lb,
        BTN_TR => Button::Rb,
        BTN_SELECT => Button::Select,
        BTN_START => Button::Start,
        BTN_MODE => Button::Guide,
        BTN_THUMBL => Button::Ls,
        BTN_THUMBR => Button::Rs,
        _ => return None,
    })
}

fn usb_ids(node: &str) -> Option<(String, String)> {
    let mut dir = std::fs::canonicalize(format!("/sys/class/input/{node}/device")).ok()?;
    for _ in 0..6 {
        if let (Ok(v), Ok(p)) = (
            std::fs::read_to_string(dir.join("idVendor")),
            std::fs::read_to_string(dir.join("idProduct")),
        ) {
            return Some((v.trim().to_lowercase(), p.trim().to_lowercase()));
        }
        dir = dir.parent()?.to_path_buf();
    }
    None
}

const O_RDONLY: i32 = 0;
const O_NONBLOCK: i32 = 0o4000;

fn open_rdonly(path: &str) -> io::Result<RawFd> {
    let c = std::ffi::CString::new(path).map_err(|_| io::Error::other("bad path"))?;
    let fd = unsafe { open(c.as_ptr(), O_RDONLY | O_NONBLOCK) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(fd)
}

extern "C" {
    fn open(path: *const std::ffi::c_char, flags: i32, ...) -> i32;
    fn read(fd: i32, buf: *mut std::ffi::c_void, count: usize) -> isize;
    fn close(fd: i32) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn face_buttons_map_to_the_public_names() {
        assert_eq!(key_to_button(BTN_SOUTH), Some(Button::A));
        assert_eq!(key_to_button(BTN_EAST), Some(Button::B));
        assert_eq!(key_to_button(BTN_WEST), Some(Button::X));
        assert_eq!(key_to_button(BTN_NORTH), Some(Button::Y));
        assert_eq!(key_to_button(BTN_MODE), Some(Button::Guide));
        // A code the pad never sends must not be invented into a binding.
        assert_eq!(key_to_button(0x2ff), None);
    }
}
