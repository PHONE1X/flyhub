//! Reading the pad's buttons on Windows — through XInput.
//!
//! The same reason as Linux: XInput is where a game sees the pad, and it never
//! needs the vendor channel's destructive raw-data mode. XInput also gives
//! trigger values, so a trigger can be bound like a button.
//!
//! One pad is polled (`dwUserIndex` 0..3, whichever reports `ERROR_SUCCESS`).

use crate::proto::remap::Button;
use std::collections::HashSet;

const MAX_PADS: u32 = 4;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct XInputState {
    packet_number: u32,
    gamepad: XInputGamepad,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct XInputGamepad {
    buttons: u16,
    left_trigger: u8,
    right_trigger: u8,
    thumb_lx: i16,
    thumb_ly: i16,
    thumb_rx: i16,
    thumb_ry: i16,
}

const DPAD_UP: u16 = 0x0001;
const DPAD_DOWN: u16 = 0x0002;
const DPAD_LEFT: u16 = 0x0004;
const DPAD_RIGHT: u16 = 0x0008;
const START: u16 = 0x0010;
const BACK: u16 = 0x0020;
const LEFT_THUMB: u16 = 0x0040;
const RIGHT_THUMB: u16 = 0x0080;
const LB: u16 = 0x0100;
const RB: u16 = 0x0200;
const A: u16 = 0x1000;
const B: u16 = 0x2000;
const X: u16 = 0x4000;
const Y: u16 = 0x8000;

#[derive(Debug, Default, Clone)]
pub struct Edges {
    pub pressed: Vec<Button>,
    pub released: Vec<Button>,
    pub held: Vec<Button>,
}

pub struct EvdevPad {
    index: u32,
    down: HashSet<Button>,
    threshold: u8,
}

impl EvdevPad {
    pub fn open() -> Result<Self, String> {
        for index in 0..MAX_PADS {
            if probe(index).is_ok() {
                return Ok(Self { index, down: HashSet::new(), threshold: 128 });
            }
        }
        Err("no XInput controller found".into())
    }

    pub fn set_trigger_threshold(&mut self, value: i32) {
        self.threshold = value.clamp(1, 255) as u8;
    }

    pub fn poll(&mut self) -> Edges {
        let mut edges = Edges::default();
        let Ok(state) = state(self.index).and_then(|s| if is_virtual(self.index) { Err("virtual".into()) } else { Ok(s) }) else {
            edges.released.extend(self.down.drain());
            if let Ok(next) = Self::open() { self.index = next.index; }
            return edges;
        };
        let g = state.gamepad;
        let mut seen: Vec<Button> = Vec::new();
        let bits = [
            (A, A), (B, B), (X, X), (Y, Y), (LB, LB), (RB, RB),
            (START, START), (BACK, BACK), // mapped below
            (LEFT_THUMB, LEFT_THUMB), (RIGHT_THUMB, RIGHT_THUMB),
            (DPAD_UP, DPAD_UP), (DPAD_DOWN, DPAD_DOWN),
            (DPAD_LEFT, DPAD_LEFT), (DPAD_RIGHT, DPAD_RIGHT),
        ];
        for (mask, key) in bits {
            if g.buttons & mask == 0 {
                continue;
            }
            let button = match key {
                A => Button::A,
                B => Button::B,
                X => Button::X,
                Y => Button::Y,
                LB => Button::Lb,
                RB => Button::Rb,
                START => Button::Start,
                LEFT_THUMB => Button::Ls,
                RIGHT_THUMB => Button::Rs,
                DPAD_UP => Button::DpadUp,
                DPAD_DOWN => Button::DpadDown,
                DPAD_LEFT => Button::DpadLeft,
                DPAD_RIGHT => Button::DpadRight,
                _ => Button::Select,
            };
            seen.push(button);
        }
        if g.left_trigger >= self.threshold {
            seen.push(Button::Lt);
        }
        if g.right_trigger >= self.threshold {
            seen.push(Button::Rt);
        }
        for button in &seen {
            if self.down.insert(*button) {
                edges.pressed.push(*button);
            }
        }
        let gone: Vec<Button> = self.down.difference(&seen.iter().copied().collect()).copied().collect();
        for button in gone {
            self.down.remove(&button);
            edges.released.push(button);
        }
        edges.held = self.down.iter().copied().collect();
        edges
    }
}

/// XInput slot of FlyHub's own virtual pad (ViGEm), so readers of the *real*
/// pad skip it. u32::MAX while there is none.
pub static VIRTUAL_INDEX: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

fn is_virtual(index: u32) -> bool {
    VIRTUAL_INDEX.load(std::sync::atomic::Ordering::Relaxed) == index
}

/// The physical pad as XInput sees it (HidHide whitelists FlyHub, so it still
/// sees the pad games do not).
#[derive(Debug, Clone, Copy, Default)]
pub struct RawPad {
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
}

pub fn read_real_pad() -> Option<RawPad> {
    for index in 0..MAX_PADS {
        if is_virtual(index) {
            continue;
        }
        if let Ok(s) = state(index) {
            let g = s.gamepad;
            return Some(RawPad {
                buttons: g.buttons,
                left_trigger: g.left_trigger,
                right_trigger: g.right_trigger,
                lx: g.thumb_lx,
                ly: g.thumb_ly,
                rx: g.thumb_rx,
                ry: g.thumb_ry,
            });
        }
    }
    None
}

fn probe(index: u32) -> Result<(), String> {
    if is_virtual(index) {
        return Err("virtual pad".into());
    }
    state(index).map(|_| ())
}

fn state(index: u32) -> Result<XInputState, String> {
    let get_state = xinput().ok_or("XInput is not available on this system")?;
    let mut state = XInputState::default();
    let rc = unsafe { get_state(index, &mut state) };
    if rc == 0 {
        Ok(state)
    } else {
        Err(format!("XInputGetState({index}) = {rc}"))
    }
}

// XInput is loaded at runtime rather than linked: `xinput1_4.lib` is not in the
// import libraries a cross-build has, and loading by name also works on systems
// where only the older `xinput1_3` is present.
use std::sync::OnceLock;
type GetState = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

fn xinput() -> Option<GetState> {
    static FN: OnceLock<Option<GetState>> = OnceLock::new();
    *FN.get_or_init(|| unsafe {
        for name in ["xinput1_4.dll", "xinput1_3.dll", "xinput9_1_0.dll"] {
            let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            let handle = LoadLibraryW(wide.as_ptr());
            if !handle.is_null() {
                let proc = GetProcAddress(handle, b"XInputGetState\0".as_ptr());
                if !proc.is_null() {
                    return Some(std::mem::transmute(proc));
                }
            }
        }
        None
    })
}

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
    fn GetProcAddress(module: *mut std::ffi::c_void, name: *const u8) -> *mut std::ffi::c_void;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xinput_masks_are_the_documented_values() {
        assert_eq!(A, 0x1000);
        assert_eq!(DPAD_UP, 1);
        assert_eq!(LB, 0x100);
        assert_eq!(START, 0x10);
    }
}
