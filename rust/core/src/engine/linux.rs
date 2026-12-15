//! Linux sources for the rumble levels and the trigger depths.
//!
//! * Levels: a kprobe on `xpad_play_effect`, read out of a private tracefs
//!   instance. `xpad` only carries the two grip motors, so this is the only
//!   place the game's real intent is visible. Needs root (or CAP_SYS_ADMIN).
//! * Depths: the pad's evdev node, `ABS_Z` / `ABS_RZ`, read without a grab.
//!
//! Nothing here grabs the device, so Steam Input keeps working — which is what
//! lets the triggers rumble in games Steam has taken the pad for.

use super::Shared;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

pub const TRACE_ROOT: &str = "/sys/kernel/tracing";
pub const INSTANCE: &str = "flyhub";
pub const PROBE: &str =
    "p:flyhub/rumble xpad_play_effect type=+0(%dx):u16 strong=+16(%dx):u16 weak=+18(%dx):u16";

pub fn start(shared: Arc<Shared>) {
    let s1 = shared.clone();
    std::thread::spawn(move || probe_thread(s1));
    let s2 = shared.clone();
    std::thread::spawn(move || evdev_thread(s2));
}

fn set_error(shared: &Shared, msg: impl Into<String>) {
    let mut st = shared.stats.lock().unwrap();
    st.last_error = Some(msg.into());
    st.source_ok = false;
}

fn probe_thread(shared: Arc<Shared>) {
    let root = PathBuf::from(TRACE_ROOT);
    let kprobe_events = root.join("kprobe_events");
    let inst = root.join("instances").join(INSTANCE);
    loop {
        if let Err(e) = setup_probe(&kprobe_events, &inst) {
            set_error(&shared, e);
            std::thread::sleep(Duration::from_secs(3));
            continue;
        }
        {
            let mut st = shared.stats.lock().unwrap();
            st.source = "kprobe xpad_play_effect".into();
            st.source_ok = true;
            st.last_error = None;
        }
        match std::fs::File::open(inst.join("trace_pipe")) {
            Ok(f) => {
                for line in BufReader::new(f).lines() {
                    let Ok(line) = line else { break };
                    if let Some((kind, strong, weak)) = parse_line(&line) {
                        if kind != 0x50 {
                            continue;
                        }
                        let mut l = shared.levels.lock().unwrap();
                        l.set((strong >> 8) as u8, (weak >> 8) as u8);
                        l.kernel_u16 = Some([strong, weak]);
                        drop(l);
                        shared.stats.lock().unwrap().events += 1;
                        shared.event_seq.fetch_add(1, Ordering::Relaxed);
                    }
                }
                set_error(&shared, "trace_pipe EOF/read failure");
                std::thread::sleep(Duration::from_secs(1));
            }
            Err(e) => {
                set_error(&shared, format!("trace_pipe: {e}"));
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
}

fn setup_probe(kprobe_events: &Path, inst: &Path) -> Result<(), String> {
    let mut have = String::new();
    if let Ok(mut f) = std::fs::File::open(kprobe_events) {
        let _ = f.read_to_string(&mut have);
    }
    if !have.contains("flyhub/rumble") {
        // `open` with O_APPEND and no lseek: tracefs answers EINVAL to a seek,
        // which is exactly what the old Python helper tripped on after reboot.
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .custom_flags(0o2000)
            .write(true)
            .open(kprobe_events)
            .map_err(|e| format!("kprobe_events: {e} (the engine needs root)"))?;
        f.write_all(format!("{PROBE}\n").as_bytes())
            .map_err(|e| format!("kprobe write: {e}"))?;
    }
    std::fs::create_dir_all(inst).map_err(|e| format!("trace instance: {e}"))?;
    std::fs::write(inst.join("events/flyhub/rumble/enable"), "1")
        .map_err(|e| format!("enable: {e}"))?;
    Ok(())
}

fn parse_line(line: &str) -> Option<(u16, u16, u16)> {
    let mut kind = None;
    let mut strong = None;
    let mut weak = None;
    for part in line.split_whitespace() {
        if let Some(v) = part.strip_prefix("type=") {
            kind = v.parse().ok();
        } else if let Some(v) = part.strip_prefix("strong=") {
            strong = v.parse().ok();
        } else if let Some(v) = part.strip_prefix("weak=") {
            weak = v.parse().ok();
        }
    }
    Some((kind?, strong?, weak?))
}

fn evdev_thread(shared: Arc<Shared>) {
    loop {
        match EvdevPad::find() {
            Ok(mut pad) => {
                // Ask the kernel for the current trigger values every 4 ms.
                // Reading the event stream on a non-blocking fd treated "no
                // data yet" as a failure, reopened the node and slept 2 s, so
                // almost every pull was missed.
                loop {
                    match pad.try_positions() {
                        Some(p) => {
                            *shared.pos.lock().unwrap() = p;
                            shared.triggers_ok.store(true, Ordering::Relaxed);
                            let mut st = shared.stats.lock().unwrap();
                            if st.last_error.as_deref().map(|e| e.contains("evdev") || e.contains("controller not found")).unwrap_or(false) {
                                st.last_error = None;
                            }
                        }
                        None => {
                            shared.triggers_ok.store(false, Ordering::Relaxed);
                            *shared.pos.lock().unwrap() = [0, 0];
                            std::thread::sleep(Duration::from_secs(1));
                            break;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(4));
                }
            }
            Err(e) => {
                shared.triggers_ok.store(false, Ordering::Relaxed);
                *shared.pos.lock().unwrap() = [0,0];
                shared.stats.lock().unwrap().last_error = Some(e);
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
}

fn parse_event(buf: &[u8]) -> Option<(u16, i32)> {
    if buf.len() < 24 {
        return None;
    }
    let etype = u16::from_ne_bytes([buf[16], buf[17]]);
    let code = u16::from_ne_bytes([buf[18], buf[19]]);
    let value = i32::from_ne_bytes([buf[20], buf[21], buf[22], buf[23]]);
    if etype == 0x03 {
        Some((code, value))
    } else {
        None
    }
}

struct EvdevPad {
    fd: i32,
    /// Canonical sysfs path of the input device this fd belongs to. After the
    /// pad sleeps or re-enumerates, ioctl on the old fd can keep returning the
    /// last value forever; checking that the device still exists forces a
    /// reopen of the new event node (otherwise only_pressed stays at pos 0).
    sysfs: PathBuf,
    last_check: std::time::Instant,
}

impl EvdevPad {
    fn find() -> Result<Self, String> {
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
            // The pad has several input nodes (the gamepad, a mouse, ...). Only
            // the gamepad has ABS_Z and ABS_RZ — the triggers. Picking the mouse
            // node left the pull depth stuck at 0, so no click ever fired.
            if !has_trigger_axes(&name) {
                continue;
            }
            if let Ok(fd) = open_evdev(&format!("/dev/input/{name}")) {
                let sysfs = std::fs::canonicalize(format!("/sys/class/input/{name}/device"))
                    .unwrap_or_else(|_| PathBuf::from(format!("/sys/class/input/{name}")));
                return Ok(Self { fd, sysfs, last_check: std::time::Instant::now() });
            }
        }
        Err("pad evdev node not found (is the controller plugged in?)".into())
    }

    /// None once the node is gone (pad slept or was unplugged).
    fn try_positions(&mut self) -> Option<[u8; 2]> {
        if self.last_check.elapsed() >= Duration::from_millis(200) {
            self.last_check = std::time::Instant::now();
            if std::fs::canonicalize(&self.sysfs).is_err() {
                return None;
            }
        }
        let mut out = [0u8; 2];
        for (i, code) in [0x02u16, 0x05u16].iter().enumerate() {
            let mut abs = AbsInfo::default();
            let req = 0x8018_4540u64 + *code as u64; // EVIOCGABS(code): size 24 is already in 0x18
            let rc = unsafe { ioctl(self.fd, req, &mut abs as *mut AbsInfo as *mut std::ffi::c_void) };
            if rc != 0 {
                return None;
            }
            let span = i64::from(abs.maximum) - i64::from(abs.minimum);
            if span <= 0 { return None; }
            out[i] = ((i64::from(abs.value) - i64::from(abs.minimum)) * 255 / span).clamp(0, 255) as u8;
        }
        Some(out)
    }

    #[allow(dead_code)]
    fn positions(&self) -> [u8; 2] {
        let mut out = [0u8; 2];
        for (i, code) in [0x02u16, 0x05u16].iter().enumerate() {
            let mut abs = AbsInfo::default();
            let req = 0x8018_4540u64 + *code as u64; // EVIOCGABS(code): size 24 is already in 0x18
            let rc = unsafe { ioctl(self.fd, req, &mut abs as *mut AbsInfo as *mut std::ffi::c_void) };
            if rc == 0 {
                let span = (abs.maximum - abs.minimum).max(1);
                out[i] = (((abs.value - abs.minimum) * 255 / span).clamp(0, 255)) as u8;
            }
        }
        out
    }

    fn read_event(&self, buf: &mut [u8]) -> Result<bool, String> {
        let n = unsafe { read(self.fd, buf.as_mut_ptr() as *mut std::ffi::c_void, buf.len()) };
        if n < 0 {
            return Err("evdev read failed".into());
        }
        Ok(n > 0)
    }
}

impl Drop for EvdevPad {
    fn drop(&mut self) {
        unsafe { close(self.fd) };
    }
}

/// Does this event node report ABS_Z (2) and ABS_RZ (5)? The sysfs bitmap is
/// hex words, most significant first; the low bits are in the last word.
fn has_trigger_axes(node: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(format!("/sys/class/input/{node}/device/capabilities/abs")) else {
        return false;
    };
    let low = text.split_whitespace().last().and_then(|w| u64::from_str_radix(w, 16).ok()).unwrap_or(0);
    low & (1 << 2) != 0 && low & (1 << 5) != 0
}

/// The USB ids for an input node, from sysfs. The pad's evdev node sits a few
/// levels below the device that carries them, so walk up.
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

#[repr(C)]
#[derive(Default)]
struct AbsInfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

const O_RDONLY: i32 = 0;
const O_NONBLOCK: i32 = 0o4000;
const O_NOCTTY: i32 = 0o400;

fn open_evdev(path: &str) -> Result<i32, String> {
    let c = std::ffi::CString::new(path).map_err(|e| e.to_string())?;
    let fd = unsafe { open(c.as_ptr(), O_RDONLY | O_NONBLOCK | O_NOCTTY) };
    if fd < 0 {
        return Err(format!("open {path}: {}", std::io::Error::last_os_error()));
    }
    Ok(fd)
}

extern "C" {
    fn open(path: *const std::ffi::c_char, flags: i32, ...) -> i32;
    fn read(fd: i32, buf: *mut std::ffi::c_void, count: usize) -> isize;
    fn close(fd: i32) -> i32;
    fn ioctl(fd: i32, request: u64, ...) -> i32;
}

#[cfg(test)]
#[test]
fn kprobe_fields_and_quantization() {
    assert_eq!(parse_line("... type=80 strong=2048 weak=65535"),Some((0x50, 2048, 65535)));
    assert_eq!(parse_line("type=80 strong=1"),None);
    assert_eq!(parse_line("type=80 weak=9 strong=65536"),None);
    assert_eq!([0u16,255,256,512,2048,13056,65535].map(|x|(x>>8) as u8),[0,0,1,2,8,51,255]);
}
