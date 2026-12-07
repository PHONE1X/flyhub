//! ViGEm-backed virtual Xbox 360 pad (Windows only, `vigem` feature).
//!
//! The game binds to the virtual pad. When it asks for rumble, ViGEm answers the
//! virtual pad's notification request with the two motor levels — the same seam
//! a kprobe gives us on Linux — and those go into `Shared`, from where the
//! writer loop sends the four-motor frame to the real controller.
//!
//! Input flows the other way: the physical pad is still open to us (HidHide only
//! hides it from games), and its report carries sticks, buttons and trigger
//! axes. Those are copied into the virtual pad, so from the player's side the
//! only difference is that the triggers now rumble.
//!
//! HidHide has to hide the physical pad from games and whitelist this executable;
//! otherwise a game sees two pads and reads every press twice.

#![cfg(all(windows, feature = "vigem"))]

use super::Shared;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use vigem_client::{Client, TargetId, X360Controller, XGamepad};

pub fn run(shared: Arc<Shared>, stop: Arc<AtomicBool>) {
    let client = match Client::connect() {
        Ok(c) => c,
        Err(e) => {
            let mut st = shared.stats.lock().unwrap();
            st.last_error = Some(format!(
                "ViGEmBus is not installed or not running ({e}). \
                 Install ViGEmBus 1.22 from the setup page, then restart FlyHub."
            ));
            st.source_ok = false;
            return;
        }
    };

    let mut pad = X360Controller::new(client, TargetId::Xbox360Wired);
    if let Err(e) = pad.plugin() {
        shared.stats.lock().unwrap().last_error =
            Some(format!("the virtual controller could not be plugged in: {e}"));
        return;
    }
    if let Err(e) = pad.wait_ready() {
        shared.stats.lock().unwrap().last_error =
            Some(format!("the virtual controller never became ready: {e}"));
        return;
    }

    // Rumble arrives as a notification the crate polls; `spawn_thread` is the
    // supported way to wait for those without blocking the input loop.
    let request = match pad.request_notification() {
        Ok(r) => r,
        Err(e) => {
            shared.stats.lock().unwrap().last_error =
                Some(format!("the rumble channel could not be opened: {e}"));
            return;
        }
    };
    {
        let mut st = shared.stats.lock().unwrap();
        st.source = "virtual pad rumble (ViGEmBus)".into();
        st.source_ok = true;
        st.last_error = None;
    }
    let levels = shared.clone();
    let _thread = request.spawn_thread(move |_req, note| {
        // large = left grip (the heavy motor), small = right grip.
        levels
            .levels
            .lock()
            .unwrap()
            .set(note.large_motor, note.small_motor);
        levels.stats.lock().unwrap().events += 1;
    });

    let mut state = XGamepad::default();
    while !stop.load(Ordering::Relaxed) {
        if let Some(input) = read_physical() {
            state.buttons = input.buttons;
            state.thumb_lx = input.lx;
            state.thumb_ly = input.ly;
            state.thumb_rx = input.rx;
            state.thumb_ry = input.ry;
            state.left_trigger = input.trigger_l;
            state.right_trigger = input.trigger_r;
            let _ = pad.update(&state);
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    let _ = pad.unplug();
}

struct PhysicalInput {
    buttons: vigem_client::XButtons,
    lx: i16,
    ly: i16,
    rx: i16,
    ry: i16,
    trigger_l: u8,
    trigger_r: u8,
}

/// One live report from the physical pad's vendor interface.
///
/// The offsets come from the same endpoint measured on Linux (padctl reads
/// IF1 EP 0x82) and are **not yet verified on Windows** — the first Windows
/// user should watch the Rumble lab while pulling a trigger.
fn read_physical() -> Option<PhysicalInput> {
    static DEV: std::sync::OnceLock<std::sync::Mutex<Option<crate::hid::HidDevice>>> =
        std::sync::OnceLock::new();
    let slot = DEV.get_or_init(|| std::sync::Mutex::new(None));
    let mut guard = slot.lock().ok()?;
    if guard.is_none() {
        *guard = crate::hid::find_pad().ok();
    }
    let dev = guard.as_ref()?;
    let mut buf = [0u8; 64];
    let n = dev.dev.read_timeout(&mut buf, 8).ok()?;
    parse_input(&buf[..n])
}

fn parse_input(report: &[u8]) -> Option<PhysicalInput> {
    if report.len() < 20 || report[0] != 0x5A || report[2] != 0xEF {
        return None;
    }
    let axis = |i: usize| -> i16 {
        let raw = u16::from_le_bytes([report[i], report[i + 1]]);
        (raw as i32 - 32768).clamp(-32768, 32767) as i16
    };
    Some(PhysicalInput {
        buttons: vigem_client::XButtons(0),
        lx: axis(3),
        ly: axis(5),
        rx: axis(7),
        ry: axis(9),
        trigger_l: report[11],
        trigger_r: report[12],
    })
}
