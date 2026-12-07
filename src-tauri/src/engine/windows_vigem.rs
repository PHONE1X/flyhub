//! ViGEm-backed virtual Xbox 360 pad (Windows only, `vigem` feature).
//!
//! The game binds to the virtual pad; when it asks for rumble, ViGEm calls the
//! notification callback with the two motor levels. Those go into `Shared` and
//! the writer loop forwards them to the physical pad. The virtual pad's input is
//! fed from the physical pad's own HID reports, so the user feels no difference
//! except that the triggers now rumble.
//!
//! HidHide must hide the physical pad from games and whitelist this executable;
//! otherwise a game sees two pads and reads input twice. The setup page offers
//! both operations through the HidHide CLI.

#![cfg(all(windows, feature = "vigem"))]

use super::Shared;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use vigem_client::{Client, TargetId, X360Controller, X360Report};

pub fn run(shared: Arc<Shared>, stop: Arc<AtomicBool>) {
    let client = match Client::connect() {
        Ok(c) => c,
        Err(e) => {
            shared.stats.lock().unwrap().last_error =
                Some(format!("ViGEmBus is not available: {e}"));
            return;
        }
    };
    let mut pad = X360Controller::new(client);
    if let Err(e) = pad.connect() {
        shared.stats.lock().unwrap().last_error =
            Some(format!("the virtual pad could not be plugged in: {e}"));
        return;
    }
    let _ = TargetId::Xbox360Wired;

    // Rumble arrives through the notification slot. `vigem-client` exposes it
    // under `unstable_xtarget_notification`; with the feature off the callback
    // is not registered and the settings page says so.
    #[cfg(feature = "vigem-notification")]
    {
        let levels = shared.clone();
        pad.register_notification(move |large, small| {
            levels.levels.lock().unwrap().set(large, small);
            levels.stats.lock().unwrap().events += 1;
        });
    }

    // Feed the virtual pad from the physical one so the user keeps playing on
    // the real sticks while the game reads the virtual device.
    let mut report = X360Report::default();
    while !stop.load(Ordering::Relaxed) {
        if let Some((state, _triggers)) = crate::engine::windows::virtual_state(&shared) {
            report.set_buttons(state.buttons);
            report.set_thumb_lx(state.lx);
            report.set_thumb_ly(state.ly);
            report.set_thumb_rx(state.rx);
            report.set_thumb_ry(state.ry);
            report.set_trigger_l(state.trigger_l);
            report.set_trigger_r(state.trigger_r);
            let _ = pad.update(&report);
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    let _ = pad.disconnect();
}
