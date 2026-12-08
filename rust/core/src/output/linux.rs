//! Linux input output: `uinput` virtual devices.
//!
//! A kernel-level keyboard and mouse, created once and kept open. Nothing here
//! touches the display server, so it works in games, under Wayland, and with no
//! session at all — which is the whole reason it is `uinput` and not `xdotool`.
//!
//! `/dev/uinput` is normally root-only; the installer's udev rule makes it
//! writable by the `input` group, and the page says so when the open fails
//! instead of silently doing nothing.

use crate::proto::remap::{linux_key_code, Action, MediaKey, MouseButton};

const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const EV_REL: u16 = 0x02;
const SYN_REPORT: u16 = 0;

const BTN_LEFT: u16 = 0x110;
const BTN_RIGHT: u16 = 0x111;
const BTN_MIDDLE: u16 = 0x112;
const BTN_SIDE: u16 = 0x113;
const BTN_EXTRA: u16 = 0x114;

const REL_X: u16 = 0x00;
const REL_Y: u16 = 0x01;
const REL_WHEEL: u16 = 0x08;

// ioctl request numbers, from linux/uinput.h. `_IOW(base, n, struct)` on a
// 64-bit target is 0x40000000 | (size << 16) | (type << 8) | n.
const UINPUT_IOCTL_BASE: u64 = b'U' as u64;
const fn iow(n: u64, size: u64) -> u64 {
    0x4000_0000 | (size << 16) | (UINPUT_IOCTL_BASE << 8) | n
}
const UI_DEV_SETUP: u64 = iow(3, 92);
const UI_DEV_CREATE: u64 = (UINPUT_IOCTL_BASE << 8) | 1;
const UI_SET_EVBIT: u64 = iow(100, 4);
const UI_SET_KEYBIT: u64 = iow(101, 4);
const UI_SET_RELBIT: u64 = iow(102, 4);

/// `struct uinput_setup`: `input_id` (8), `name[80]`, `ff_effects_max` (4).
#[repr(C)]
struct UinputSetup {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
    name: [u8; 80],
    ff_effects_max: u32,
}

impl UinputSetup {
    fn new(name: &str) -> Self {
        let mut out = Self {
            // BUS_USB, and a vendor/product pair nothing else uses, so the
            // devices are recognisable in `libinput debug-events`.
            bustype: 0x03,
            vendor: 0xf1d7,
            product: 0x0001,
            version: 1,
            name: [0; 80],
            ff_effects_max: 0,
        };
        for (slot, byte) in out.name.iter_mut().zip(name.as_bytes()) {
            *slot = *byte;
        }
        out
    }
}

pub struct Output {
    kbd: std::fs::File,
    mouse: std::fs::File,
}

impl Output {
    /// Two devices rather than one: a game that grabs the keyboard should not
    /// also lose the mouse.
    pub fn open() -> Result<Self, String> {
        let kbd = create_device("FlyHub virtual keyboard", false)?;
        let mouse = create_device("FlyHub virtual mouse", true)?;
        Ok(Self { kbd, mouse })
    }

    pub fn fire(&mut self, action: &Action) -> Result<(), String> {
        match action {
            Action::Disabled => Ok(()),
            Action::Key { key } => {
                let code = linux_key_code(key).ok_or_else(|| format!("unknown key {key:?}"))?;
                self.key(code, true)?;
                self.key(code, false)
            }
            Action::Combo { keys } => {
                let codes: Vec<u16> = keys
                    .iter()
                    .map(|k| linux_key_code(k).ok_or_else(|| format!("unknown key {k:?}")))
                    .collect::<Result<_, _>>()?;
                for code in &codes {
                    self.key(*code, true)?;
                }
                for code in codes.iter().rev() {
                    self.key(*code, false)?;
                }
                Ok(())
            }
            Action::Media { key } => {
                let code = match key {
                    MediaKey::PlayPause => 164,
                    MediaKey::Next => 163,
                    MediaKey::Previous => 165,
                    MediaKey::Stop => 166,
                    MediaKey::VolumeUp => 115,
                    MediaKey::VolumeDown => 114,
                    MediaKey::Mute => 113,
                };
                self.key(code, true)?;
                self.key(code, false)
            }
            Action::Mouse { button } => match button {
                MouseButton::Left => self.click(BTN_LEFT),
                MouseButton::Right => self.click(BTN_RIGHT),
                MouseButton::Middle => self.click(BTN_MIDDLE),
                MouseButton::Back => self.click(BTN_SIDE),
                MouseButton::Forward => self.click(BTN_EXTRA),
                MouseButton::WheelUp => self.wheel(1),
                MouseButton::WheelDown => self.wheel(-1),
            },
        }
    }

    fn key(&mut self, code: u16, down: bool) -> Result<(), String> {
        emit(&mut self.kbd, EV_KEY, code, down as i32)
    }

    fn click(&mut self, code: u16) -> Result<(), String> {
        emit(&mut self.mouse, EV_KEY, code, 1)?;
        emit(&mut self.mouse, EV_KEY, code, 0)
    }

    fn wheel(&mut self, ticks: i32) -> Result<(), String> {
        emit(&mut self.mouse, EV_REL, REL_WHEEL, ticks)
    }

    /// Release everything, so a key cannot stay stuck if the app closes while it
    /// is held.
    pub fn release_all(&mut self) {
        for code in 1u16..128 {
            let _ = self.key(code, false);
        }
        for code in [163u16, 164, 165, 166] {
            let _ = self.key(code, false);
        }
        for code in [BTN_LEFT, BTN_RIGHT, BTN_MIDDLE, BTN_SIDE, BTN_EXTRA] {
            let _ = emit(&mut self.mouse, EV_KEY, code, 0);
        }
    }
}

fn emit(file: &mut std::fs::File, kind: u16, code: u16, value: i32) -> Result<(), String> {
    use std::io::Write;
    let mut ev = [0u8; 24];
    ev[16..18].copy_from_slice(&kind.to_ne_bytes());
    ev[18..20].copy_from_slice(&code.to_ne_bytes());
    ev[20..24].copy_from_slice(&value.to_ne_bytes());
    file.write_all(&ev)
        .map_err(|e| format!("uinput write: {e}"))?;
    let mut syn = [0u8; 24];
    syn[16..18].copy_from_slice(&EV_SYN.to_ne_bytes());
    syn[18..20].copy_from_slice(&SYN_REPORT.to_ne_bytes());
    file.write_all(&syn).map_err(|e| format!("uinput syn: {e}"))
}

fn create_device(name: &str, mouse: bool) -> Result<std::fs::File, String> {
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/uinput")
        .map_err(|e| {
            format!(
                "/dev/uinput: {e} — add your user to the input group \
                 (sudo usermod -aG input $USER) or run the installer's udev rule"
            )
        })?;
    let fd = std::os::unix::io::AsRawFd::as_raw_fd(&file);

    unsafe {
        check(ioctl(fd, UI_SET_EVBIT, EV_KEY as u64), "enable key events")?;
        // Everything a keyboard can send. The kernel ignores codes it does not
        // know, and asking for them all is one call per code, so the range is
        // the practical one rather than the whole 0..0x2ff space.
        for code in 0..0x2ffu64 {
            ioctl(fd, UI_SET_KEYBIT, code);
        }
        if mouse {
            check(ioctl(fd, UI_SET_EVBIT, EV_REL as u64), "enable relative events")?;
            for axis in [REL_X, REL_Y, REL_WHEEL] {
                check(ioctl(fd, UI_SET_RELBIT, axis as u64), "enable relative axis")?;
            }
        }
        let setup = UinputSetup::new(name);
        check(
            ioctl(fd, UI_DEV_SETUP, &setup as *const UinputSetup as u64),
            "UI_DEV_SETUP",
        )?;
        check(ioctl(fd, UI_DEV_CREATE, 0), "UI_DEV_CREATE")?;
    }

    // The node needs a moment before it accepts events; without this the first
    // press after startup is dropped.
    std::thread::sleep(std::time::Duration::from_millis(150));
    Ok(file)
}

fn check(rc: i32, what: &str) -> Result<(), String> {
    if rc < 0 {
        Err(format!("uinput {what} failed: {}", std::io::Error::last_os_error()))
    } else {
        Ok(())
    }
}

extern "C" {
    fn ioctl(fd: i32, request: u64, ...) -> i32;
}

impl Output {
    /// The keyboard node's path, for a live check to point evtest at.
    pub fn keyboard_node() -> Option<String> {
        let content = std::fs::read_to_string("/proc/bus/input/devices").ok()?;
        for block in content.split("\n\n") {
            if !block.contains("FlyHub virtual keyboard") {
                continue;
            }
            for line in block.lines() {
                if let Some(handlers) = line.strip_prefix("H: Handlers=") {
                    for token in handlers.split_whitespace() {
                        if token.starts_with("event") {
                            return Some(format!("/dev/input/{token}"));
                        }
                    }
                }
            }
        }
        None
    }
}

impl crate::output::Sink for Output {
    fn fire(&mut self, action: &Action) -> Result<(), String> {
        Output::fire(self, action)
    }
    fn release_all(&mut self) {
        Output::release_all(self)
    }
}
