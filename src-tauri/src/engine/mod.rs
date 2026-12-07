//! The engine: how a game's rumble becomes four motors.
//!
//! The same writer loop runs on both platforms. What differs is where the two
//! grip levels and the two trigger depths come from:
//!
//! * Linux — a kprobe on `xpad_play_effect` (root daemon) and the pad's evdev
//!   node for the depths.
//! * Windows — a virtual X360 pad through ViGEmBus, whose rumble callback is the
//!   game's request; the physical pad is hidden with HidHide.
//!
//! The shaping itself — [`TriggerSettings`] — is identical, so a preset that
//! feels right on one OS means the same on the other.

pub mod daemon;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(windows)]
pub mod windows;

#[cfg(all(windows, feature = "vigem"))]
pub mod windows_vigem;

use crate::proto::pad::rumble_frame;
use crate::proto::triggers::{Detent, Frame, TriggerSettings};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Minimum gap between frames: about 60 a second, which is what the eye reads
/// as continuous.
pub const MIN_GAP: Duration = Duration::from_millis(16);
/// Re-send a non-zero frame this often, because the pad stops a motor that has
/// not been refreshed.
pub const REFRESH: Duration = Duration::from_millis(250);
/// After this long without a game event everything goes quiet.
pub const SILENCE: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Default)]
pub struct Levels {
    pub grip_l: u8,
    pub grip_r: u8,
    pub at: Option<Instant>,
}

impl Levels {
    /// `strong` is the heavy motor (left grip), `weak` the light one (right),
    /// exactly as `ff_effect` and XInput name them.
    pub fn set(&mut self, strong: u8, weak: u8) {
        self.grip_l = strong;
        self.grip_r = weak;
        self.at = Some(Instant::now());
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Stats {
    pub frames: u64,
    pub events: u64,
    pub source: String,
    pub source_ok: bool,
    pub last_error: Option<String>,
}

/// State shared by the source (probe or virtual pad), the writer and the GUI.
pub struct Shared {
    pub levels: Mutex<Levels>,
    pub pos: Mutex<[u8; 2]>,
    pub triggers_ok: AtomicBool,
    pub settings: Mutex<TriggerSettings>,
    pub enabled: AtomicBool,
    pub stats: Mutex<Stats>,
}

impl Shared {
    pub fn new(settings: TriggerSettings) -> Arc<Self> {
        Arc::new(Self {
            levels: Mutex::new(Levels::default()),
            pos: Mutex::new([0, 0]),
            triggers_ok: AtomicBool::new(false),
            settings: Mutex::new(settings),
            enabled: AtomicBool::new(true),
            stats: Mutex::new(Stats::default()),
        })
    }
}

/// Builds frames from the shared state; keeps the per-side timers so the detent
/// and the accent survive between iterations.
pub struct Composer {
    detent: Detent,
    accent_until: Option<Instant>,
    click_until: [Option<Instant>; 2],
    last_level: u8,
    last_level_at: Instant,
}

impl Composer {
    pub fn new() -> Self {
        Self {
            detent: Detent::new(),
            accent_until: None,
            click_until: [None, None],
            last_level: 0,
            last_level_at: Instant::now(),
        }
    }

    pub fn compose(&mut self, shared: &Shared, now: Instant) -> Frame {
        let settings = shared.settings.lock().unwrap().clone();
        let (gl, gr, at) = {
            let l = shared.levels.lock().unwrap();
            (l.grip_l, l.grip_r, l.at)
        };
        let pos = *shared.pos.lock().unwrap();
        let Some(at) = at else {
            return Frame::default();
        };
        if now.duration_since(at) > SILENCE {
            return Frame::default();
        }

        // A rise of `accent_jump` within 50 ms is an impact: punch both triggers
        // to full for a moment, which is what makes gunshots feel like guns.
        let level = gl.max(gr);
        if level.saturating_sub(self.last_level) >= settings.accent_jump
            && now.duration_since(self.last_level_at) < Duration::from_millis(70)
        {
            self.accent_until = Some(now + Duration::from_millis(settings.accent_ms as u64));
        }
        if level >= self.last_level || now.duration_since(self.last_level_at) > Duration::from_millis(70) {
            self.last_level = level;
            self.last_level_at = now;
        }

        let accent = self.accent_until.map(|t| now < t).unwrap_or(false);
        let mut clicks = [false, false];
        for side in 0..2 {
            if self.detent.update(side, pos[side], settings.click_at, true) {
                self.click_until[side] = Some(now + Duration::from_millis(settings.click_ms as u64));
            }
            clicks[side] = self.click_until[side].map(|t| now < t).unwrap_or(false);
        }

        if shared.enabled.load(Ordering::Relaxed) {
            settings.frame(gl, gr, pos, accent, clicks)
        } else {
            Frame { grip_l: gl, grip_r: gr, trig_l: 0, trig_r: 0 }
        }
    }
}

impl Default for Composer {
    fn default() -> Self {
        Self::new()
    }
}

/// Writes frames through `send` until `stop` is set. Platform-free on purpose,
/// so this loop is what the tests exercise and what both daemons use.
pub fn writer_loop<F>(shared: Arc<Shared>, stop: Arc<AtomicBool>, mut send: F)
where
    F: FnMut(&[u8]) -> Result<(), String>,
{
    let mut composer = Composer::new();
    let mut last: Option<Frame> = None;
    let mut last_sent = Instant::now() - REFRESH;
    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        let frame = composer.compose(&shared, now);
        let changed = last.map(|l| l != frame).unwrap_or(true);
        let refresh_due =
            (frame.trig_l != 0 || frame.trig_r != 0) && now.duration_since(last_sent) > REFRESH;
        if (changed || refresh_due) && now.duration_since(last_sent) >= MIN_GAP {
            match send(&rumble_frame(frame.grip_l, frame.grip_r, frame.trig_l, frame.trig_r)) {
                Ok(()) => {
                    last = Some(frame);
                    last_sent = now;
                    shared.stats.lock().unwrap().frames += 1;
                }
                Err(e) => {
                    shared.stats.lock().unwrap().last_error = Some(e);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared_with(gl: u8, gr: u8, pos: [u8; 2]) -> Arc<Shared> {
        let s = Shared::new(TriggerSettings::default());
        s.levels.lock().unwrap().set(gl, gr);
        *s.pos.lock().unwrap() = pos;
        s
    }

    #[test]
    fn released_triggers_get_nothing() {
        let s = shared_with(200, 180, [0, 0]);
        let mut c = Composer::new();
        let now = Instant::now();
        {
            s.levels.lock().unwrap().at = Some(now);
        }
        let f = c.compose(&s, now);
        assert_eq!(f.grip_l, 200);
        assert_eq!(f.trig_l, 0);
        assert_eq!(f.trig_r, 0);
    }

    #[test]
    fn pulled_triggers_get_the_level() {
        let s = shared_with(220, 220, [200, 200]);
        let mut c = Composer::new();
        let now = Instant::now();
        {
            s.levels.lock().unwrap().at = Some(now);
        }
        let f = c.compose(&s, now);
        assert!(f.trig_l > 150, "left trigger {}", f.trig_l);
        assert!(f.trig_r > 150, "right trigger {}", f.trig_r);
    }

    #[test]
    fn silence_stops_the_motors() {
        let s = Shared::new(TriggerSettings::default());
        s.levels.lock().unwrap().set(255, 255);
        s.levels.lock().unwrap().at =
            Some(Instant::now() - Duration::from_secs(5));
        let mut c = Composer::new();
        let f = c.compose(&s, Instant::now());
        assert_eq!((f.grip_l, f.trig_l), (0, 0));
    }

    #[test]
    fn frame_bytes_are_the_documented_packet() {
        let f = rumble_frame(0xC0, 0x80, 0x20, 0x10);
        // report id, magic, command, length, four levels, checksum
        // The vendor node takes a leading zero, not the Apex 5's 0x03; with 0x03 the
        // pad accepts the write and does nothing, which is the bug this pins.
        assert_eq!(&f[..5], &[0x00, 0x5A, 0xA5, 0x12, 0x06]);
        assert_eq!(&f[5..9], &[0xC0, 0x80, 0x20, 0x10]);
        let sum: u8 = f[3..9].iter().fold(0u8, |a, b| a.wrapping_add(*b));
        assert_eq!(f[9], sum);
        assert_eq!(f.len(), 33, "the pad takes a 33-byte report on hidraw");
        assert!(f[10..].iter().all(|b| *b == 0), "padding must stay zero");
    }
}
