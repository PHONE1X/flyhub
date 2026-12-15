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
use vigem_client::{Client, TargetId, XButtons, XGamepad, Xbox360Wired};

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

    let mut pad = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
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

    let Ok(i) = pad.get_user_index() else {
        shared.stats.lock().unwrap().last_error = Some("unknown virtual XInput index".into());
        let _ = pad.unplug();
        return;
    };
    crate::input::windows::VIRTUAL_INDEX.store(i, Ordering::Relaxed);

    // Rumble arrives as a notification the crate polls; `spawn_thread` is the
    // supported way to wait for those without blocking the input loop.
    let request = match pad.request_notification() {
        Ok(r) => r,
        Err(e) => {
            crate::input::windows::VIRTUAL_INDEX.store(u32::MAX, Ordering::Relaxed);
            let _ = pad.unplug();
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
        levels.event_seq.fetch_add(1, Ordering::Relaxed);
        levels.stats.lock().unwrap().events += 1;
    });

    let mut state = XGamepad::default();
    while !stop.load(Ordering::Relaxed) {
        // Mirror the real pad into the virtual one, and feed the trigger
        // depths to the engine for the pseudo-adaptive modes.
        if let Some(p) = crate::input::windows::read_real_pad() {
            state.buttons = XButtons { raw: p.buttons };
            state.thumb_lx = p.lx;
            state.thumb_ly = p.ly;
            state.thumb_rx = p.rx;
            state.thumb_ry = p.ry;
            state.left_trigger = p.left_trigger;
            state.right_trigger = p.right_trigger;
            *shared.pos.lock().unwrap() = [p.left_trigger, p.right_trigger];
            shared.triggers_ok.store(true, Ordering::Relaxed);
        } else {
            *shared.pos.lock().unwrap() = [0, 0];
            shared.triggers_ok.store(false, Ordering::Relaxed);
            state = XGamepad::default();
        }
        if let Err(e) = pad.update(&state) {
            shared.stats.lock().unwrap().last_error = Some(format!("ViGEm update: {e}"));
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    let _ = pad.unplug();
    crate::input::windows::VIRTUAL_INDEX.store(u32::MAX, Ordering::Relaxed);
}
