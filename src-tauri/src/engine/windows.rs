//! Windows source for the rumble levels and trigger depths.
//!
//! Games talk to XInput. There is no `xpad_play_effect` to watch and no kernel
//! hook to install without a driver, so the approach is the one every Windows
//! controller tool uses: present a *virtual* Xbox 360 pad through ViGEmBus, keep
//! the physical pad hidden from games with HidHide, and use the virtual pad's
//! rumble callback as the event source. The callback is where the game's levels
//! arrive — exactly what the Linux kprobe sees — and the physical pad is driven
//! over the vendor HID interface as usual.
//!
//! ViGEmBus is archived (Nefarius retired it on 2 November 2023) but its final
//! release 1.22.0 is WHQL-signed and still loads on Windows 10 and 11, and it is
//! what DS4Windows and x360ce ship. HidHide is the same vendor's filter driver,
//! still maintained, and it is what hides the physical pad so the game sees only
//! the virtual one.
//!
//! Both are user-installed prerequisites, checked at startup so the app can say
//! what is missing instead of silently doing nothing.

use super::Shared;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub const VIGEM_DLL: &str = "ViGEmClient.dll";

#[derive(Debug, Clone, serde::Serialize)]
pub struct WindowsDeps {
    pub vigem_dll: bool,
    pub hidhide: bool,
    pub note: String,
}

/// Probe what the Windows trigger path needs. Cheap and safe to call from the
/// settings page.
pub fn check_deps() -> WindowsDeps {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let vigem_dll = std::path::Path::new(VIGEM_DLL).exists()
        || exe_dir
            .map(|d| d.join(VIGEM_DLL).exists())
            .unwrap_or(false);
    let hidhide = device_exists("HidHide");
    WindowsDeps {
        vigem_dll,
        hidhide,
        note: "Install ViGEmBus 1.22 (virtual pad) and HidHide (hide the real pad). \
               Both are Nefarius drivers; see docs/WINDOWS.md."
            .into(),
    }
}

#[cfg(windows)]
fn device_exists(name: &str) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = std::ffi::OsStr::new(&format!(r"\\.\{name}"))
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let handle = CreateFileW(
            path.as_ptr(),
            0,
            0x3,
            std::ptr::null_mut(),
            3,
            0,
            std::ptr::null_mut(),
        );
        handle != usize::MAX as isize && handle != -1
    }
}

#[cfg(not(windows))]
fn device_exists(_name: &str) -> bool {
    false
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        security: *mut std::ffi::c_void,
        creation: u32,
        flags: u32,
        template: *mut std::ffi::c_void,
    ) -> isize;
}

/// Start the Windows source. The rumble callback is registered by the ViGEm
/// client when it creates the virtual pad; the callback pushes levels into
/// `Shared`, and the shared writer loop turns them into pad frames.
///
/// The virtual pad lives in `windows_vigem` behind the `vigem` cargo feature,
/// because the API is a DLL loaded at runtime and the callback has to be a C
/// function pointer. Without the feature the depth half still runs and the
/// settings page reports what is missing.
pub fn start(shared: Arc<Shared>) -> Vec<std::thread::JoinHandle<()>> {
    let stop = Arc::new(AtomicBool::new(false));
    let mut handles = Vec::new();

    let s = shared.clone();
    let st = stop.clone();
    handles.push(std::thread::spawn(move || depth_reader(s, st)));

    #[cfg(feature = "vigem")]
    {
        let s = shared.clone();
        let st = stop.clone();
        shared.stats.lock().unwrap().source = "virtual X360 pad (ViGEmBus)".into();
        handles.push(std::thread::spawn(move || crate::engine::windows_vigem::run(s, st)));
    }
    #[cfg(not(feature = "vigem"))]
    {
        shared.stats.lock().unwrap().source = "depth only (ViGEm feature off)".into();
        shared.stats.lock().unwrap().last_error = Some(
            "Windows rumble levels need ViGEmBus plus a build with --features vigem; \
             see docs/WINDOWS.md"
                .into(),
        );
    }
    handles
}

/// Trigger depths on Windows: the physical pad is hidden from games but still
/// enumerable by us, so its HID input reports carry the two trigger axes.
fn depth_reader(shared: Arc<Shared>, stop: Arc<AtomicBool>) {
    loop {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let dev = match crate::hid::find_pad() {
            Ok(d) => d,
            Err(_) => {
                shared.triggers_ok.store(false, Ordering::Relaxed);
                std::thread::sleep(Duration::from_secs(3));
                continue;
            }
        };
        shared.triggers_ok.store(true, Ordering::Relaxed);
        let mut buf = [0u8; 64];
        loop {
            match dev.dev.read_timeout(&mut buf, 100) {
                Ok(n) if n > 0 => {
                    if let Some((l, r)) = parse_pad_report(&buf[..n]) {
                        *shared.pos.lock().unwrap() = [l, r];
                    }
                }
                Ok(_) => {}
                Err(_) => {
                    shared.triggers_ok.store(false, Ordering::Relaxed);
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// The vendor interface's live report (`0xEF`) carries the sticks and both
/// trigger axes; the layout below is the one `padctl` read off the same endpoint
/// on Linux (IF1 EP 0x82). A report shorter than 20 bytes is something else.
///
/// **Unverified on Windows:** the offsets come from the vendor stream measured
/// on Linux, and Windows has not been in front of the hardware yet. The first
/// Windows user should check them with the app's trigger monitor.
pub fn parse_pad_report(report: &[u8]) -> Option<(u8, u8)> {
    if report.len() < 20 || report[0] != 0x5A {
        return None;
    }
    Some((report[9], report[10]))
}
